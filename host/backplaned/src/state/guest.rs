//! Guest services: links to the agents inside primary VMs, over vsock or over
//! an emulated serial port whose other end is a socket QEMU serves. A link
//! is handled the same whatever carries it.

use std::{
    collections::HashMap,
    io, mem,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
    time::{Duration, Instant},
};

use backplane_config::{Class, GuestServices, Vm};
use backplane_protocol::{
    self as protocol,
    control::GuestStatus,
    guest::{self, Decoder, FromGuest, HEARTBEAT_INTERVAL, ToGuest},
    vsock::{self, guest_cid},
};
use backplane_service::display_chain;
use rustix::{
    io::{Errno, ioctl_fionbio, read},
    net::{SendFlags, send},
};
use tracing::{debug, error, info, warn};

use super::State;
use crate::Error;

/// How long to wait before connecting to a serial port's socket again.
const SERIAL_RETRY: Duration = Duration::from_secs(2);

/// The most bytes read from one link each time it is readable, so a guest
/// that floods its link cannot hold up the rest.
const READ_BUDGET: usize = 64 * 1024;

/// The agent's name and OS are shown in the management UI; longer ones are
/// cut short.
const MAX_TEXT_CHARS: usize = 128;

#[derive(Debug, thiserror::Error)]
pub(super) enum LinkError {
    #[error("the guest closed the link")]
    Closed,
    #[error("failed to read from the guest")]
    Read(#[source] Errno),
    #[error("failed to write to the guest")]
    Write(#[source] Errno),
    #[error("the guest is not reading what it is sent")]
    Stalled,
    #[error("the guest sent a bad frame")]
    Frame(#[from] guest::Error),
    #[error("the guest sent {message:?} before saying hello")]
    NoHello { message: FromGuest },
}

/// Two VMs whose guests would have the same vsock address.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error(
    "VM {id} would have vsock address {cid}, which {other} already has; rename one of their directories"
)]
pub(crate) struct CidClash {
    id: String,
    other: String,
    cid: u32,
}

/// The guest services links, and when to try each serial port that has
/// none.
#[derive(Default)]
pub(super) struct Guests {
    links: Vec<Link>,
    retry: HashMap<String, Instant>,
}

/// What a guest asks Backplane to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Request {
    SwitchTo(String),
    OpenSettings,
}

/// What reading a link brought.
#[derive(Debug, Default)]
struct Received {
    /// Whether the guest's status changed.
    changed: bool,
    requests: Vec<Request>,
    /// Why the link ended, if it did. Whatever arrived before still counts.
    end: Option<LinkError>,
}

/// A link to the agent inside one VM.
pub(super) struct Link {
    vm: String,
    transport: GuestServices,
    stream: OwnedFd,
    decoder: Decoder,
    session: Option<Session>,
}

/// What the agent said about itself, and whether it keeps answering.
struct Session {
    agent: String,
    os: String,
    heartbeat: Heartbeat,
}

impl Link {
    /// Takes over a connected stream, which this makes non-blocking.
    fn new(vm: String, transport: GuestServices, stream: OwnedFd) -> io::Result<Self> {
        ioctl_fionbio(&stream, true)?;
        Ok(Self {
            vm,
            transport,
            stream,
            decoder: Decoder::default(),
            session: None,
        })
    }

    fn status(&self) -> Option<GuestStatus> {
        self.session.as_ref().map(|session| GuestStatus {
            agent: session.agent.clone(),
            os: session.os.clone(),
            responsive: session.heartbeat.responsive,
        })
    }

    /// When the next heartbeat is due, once the agent has said hello.
    fn due(&self) -> Option<Instant> {
        self.session.as_ref().map(|session| session.heartbeat.due)
    }

    /// Reads what has arrived and acts on each whole message.
    fn receive(&mut self, now: Instant) -> Received {
        let mut received = Received {
            end: self.read_available().err(),
            ..Received::default()
        };
        loop {
            match self.decoder.pop::<FromGuest>() {
                Ok(Some(message)) => {
                    if let Err(error) = self.handle(message, now, &mut received) {
                        received.end = Some(error);
                        return received;
                    }
                }
                Ok(None) => return received,
                Err(error) => {
                    received.end = Some(error.into());
                    return received;
                }
            }
        }
    }

    fn read_available(&mut self) -> Result<(), LinkError> {
        let mut buffer = [0; 4096];
        let mut total = 0;
        while total < READ_BUDGET {
            match read(&self.stream, &mut buffer) {
                Ok(0) => return Err(LinkError::Closed),
                Ok(count) => {
                    self.decoder.push(&buffer[..count]);
                    total += count;
                }
                Err(Errno::AGAIN) => return Ok(()),
                Err(Errno::INTR) => {}
                Err(errno) => return Err(LinkError::Read(errno)),
            }
        }
        Ok(())
    }

    fn handle(
        &mut self,
        message: FromGuest,
        now: Instant,
        received: &mut Received,
    ) -> Result<(), LinkError> {
        if let FromGuest::Hello {
            protocol,
            agent,
            os,
        } = message
        {
            info!(vm = self.vm, protocol, agent, os, "guest agent said hello");
            self.send(&ToGuest::Welcome {
                protocol: guest::PROTOCOL,
                vm: self.vm.clone(),
            })?;
            self.session = Some(Session {
                agent: clip(agent),
                os: clip(os),
                heartbeat: Heartbeat::new(now),
            });
            received.changed = true;
            return Ok(());
        }
        let Some(session) = self.session.as_mut() else {
            return Err(LinkError::NoHello { message });
        };
        match message {
            FromGuest::Hello { .. } => {}
            FromGuest::Alive { seq } => received.changed |= session.heartbeat.alive(seq),
            FromGuest::SwitchTo { vm } => received.requests.push(Request::SwitchTo(vm)),
            FromGuest::OpenSettings => received.requests.push(Request::OpenSettings),
        }
        Ok(())
    }

    /// Sends a heartbeat if one is due. Returns whether the guest's status
    /// changed.
    fn tick(&mut self, now: Instant) -> Result<bool, LinkError> {
        let Some(session) = self.session.as_mut() else {
            return Ok(false);
        };
        let was_responsive = session.heartbeat.responsive;
        let Some(seq) = session.heartbeat.beat(now) else {
            return Ok(false);
        };
        let changed = was_responsive != session.heartbeat.responsive;
        self.send(&ToGuest::Heartbeat { seq })?;
        Ok(changed)
    }

    /// Sends `message` whole without waiting. A guest that leaves the link
    /// too full to take it is not reading.
    fn send(&self, message: &ToGuest) -> Result<(), LinkError> {
        let frame = guest::encode(message)?;
        loop {
            match send(&self.stream, &frame, SendFlags::NOSIGNAL) {
                Ok(sent) if sent == frame.len() => return Ok(()),
                Ok(_) | Err(Errno::AGAIN) => return Err(LinkError::Stalled),
                Err(Errno::INTR) => {}
                Err(errno) => return Err(LinkError::Write(errno)),
            }
        }
    }
}

impl AsFd for Link {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.stream.as_fd()
    }
}

fn clip(text: String) -> String {
    match text.char_indices().nth(MAX_TEXT_CHARS) {
        Some((end, _)) => text[..end].to_owned(),
        None => text,
    }
}

/// Whether the guest answers its heartbeats: each must be answered before
/// the next is due.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Heartbeat {
    seq: u32,
    awaiting: bool,
    due: Instant,
    responsive: bool,
}

impl Heartbeat {
    /// A guest that has just said hello is responsive, and gets its first
    /// heartbeat straight away.
    fn new(now: Instant) -> Self {
        Self {
            seq: 0,
            awaiting: false,
            due: now,
            responsive: true,
        }
    }

    /// The sequence number of the heartbeat to send, if one is due.
    fn beat(&mut self, now: Instant) -> Option<u32> {
        if now < self.due {
            return None;
        }
        if self.awaiting {
            self.responsive = false;
        }
        self.seq = self.seq.wrapping_add(1);
        self.awaiting = true;
        self.due = now + HEARTBEAT_INTERVAL;
        Some(self.seq)
    }

    /// Takes the guest's answer. Only the latest heartbeat counts. Returns
    /// whether the guest became responsive again.
    fn alive(&mut self, seq: u32) -> bool {
        if !self.awaiting || seq != self.seq {
            return false;
        }
        self.awaiting = false;
        !mem::replace(&mut self.responsive, true)
    }
}

/// Leaves out each VM whose guest would have the same vsock address as one
/// loaded before it, as the second could not start.
pub(crate) fn leave_out_cid_clashes(vms: Vec<Vm>) -> Vec<Vm> {
    let vsock_ids = vms
        .iter()
        .filter(|vm| vm.definition.guest_link() == GuestServices::Vsock)
        .map(|vm| vm.id.as_str());
    let clashes = cid_clashes(vsock_ids);
    for clash in &clashes {
        error!(error = %clash, "leaving out a VM that failed to load");
    }
    vms.into_iter()
        .filter(|vm| !clashes.iter().any(|clash| clash.id == vm.id))
        .collect()
}

/// The VMs, of `ids` in order, whose address one before them already has.
fn cid_clashes<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<CidClash> {
    let mut owners: HashMap<u32, &str> = HashMap::new();
    ids.filter_map(|id| {
        let cid = guest_cid(id);
        let Some(other) = owners.get(&cid) else {
            owners.insert(cid, id);
            return None;
        };
        Some(CidClash {
            id: id.to_owned(),
            other: (*other).to_owned(),
            cid,
        })
    })
    .collect()
}

impl State {
    pub(super) fn guest_fds(&self) -> impl Iterator<Item = BorrowedFd<'_>> {
        self.guests.links.iter().map(AsFd::as_fd)
    }

    pub(super) fn guest_status(&self, id: &str) -> Option<GuestStatus> {
        self.guests
            .links
            .iter()
            .find(|link| link.vm == id)
            .and_then(Link::status)
    }

    /// How guest services reach the running VM `id`, if at all.
    fn running_guest_link(&self, id: &str) -> GuestServices {
        self.find(id)
            .filter(|_| self.is_running(id))
            .map_or(GuestServices::None, |vm| vm.definition.guest_link())
    }

    /// Accepts links from the running VMs set to vsock, each known by its
    /// address. A new link from a VM replaces the one it had.
    pub(super) fn accept_guests(&mut self, listener: &OwnedFd) -> Result<(), Error> {
        let accepted = vsock::accept_all(listener).map_err(Error::Accept)?;
        for (stream, peer) in accepted {
            let vm = peer.and_then(|peer| {
                self.running
                    .iter()
                    .map(|running| running.id.as_str())
                    .find(|&id| {
                        guest_cid(id) == peer.cid
                            && self.running_guest_link(id) == GuestServices::Vsock
                    })
                    .map(str::to_owned)
            });
            let Some(vm) = vm else {
                warn!(
                    ?peer,
                    "refusing a guest services link from no running VM set to vsock"
                );
                continue;
            };
            info!(vm, "guest services linked over vsock");
            match Link::new(vm.clone(), GuestServices::Vsock, stream) {
                Ok(link) => self.add_guest_link(link),
                Err(error) => warn!(vm, %error, "failed to set up a guest services link"),
            }
        }
        Ok(())
    }

    fn add_guest_link(&mut self, link: Link) {
        let replaced = self
            .guests
            .links
            .iter()
            .position(|existing| existing.vm == link.vm)
            .map(|index| self.guests.links.swap_remove(index));
        self.guests.links.push(link);
        if replaced.is_some_and(|replaced| replaced.session.is_some()) {
            self.publish_vms();
        }
    }

    /// Reads from the links that are readable, dropping those that ended,
    /// and returns what the guests asked for, by VM.
    pub(super) fn receive_guests(&mut self, readable: &[bool]) -> Vec<(String, Request)> {
        let now = Instant::now();
        let mut links = mem::take(&mut self.guests.links);
        let mut requests = Vec::new();
        let mut changed = false;
        let mut ended: Vec<(String, GuestServices, LinkError)> = Vec::new();
        let mut index = 0;
        links.retain_mut(|link| {
            let is_readable = readable.get(index).copied().unwrap_or(false);
            index += 1;
            if !is_readable {
                return true;
            }
            let received = link.receive(now);
            changed |= received.changed;
            requests.extend(
                received
                    .requests
                    .into_iter()
                    .map(|request| (link.vm.clone(), request)),
            );
            let Some(error) = received.end else {
                return true;
            };
            changed |= link.session.is_some();
            ended.push((link.vm.clone(), link.transport, error));
            false
        });
        self.guests.links = links;
        for (vm, transport, error) in ended {
            self.guest_link_ended(&vm, transport, &error, now);
        }
        if changed {
            self.publish_vms();
        }
        requests
    }

    fn guest_link_ended(
        &mut self,
        vm: &str,
        transport: GuestServices,
        error: &LinkError,
        now: Instant,
    ) {
        match error {
            LinkError::Closed => info!(vm, "guest services link closed"),
            error => warn!(vm, error = %display_chain(error), "dropping guest services link"),
        }
        if transport == GuestServices::Serial {
            self.guests.retry.insert(vm.to_owned(), now + SERIAL_RETRY);
        }
    }

    /// Acts on what the foreground guest asked for. A guest in the
    /// background is not the one in front of the user, so it is ignored.
    pub(super) fn perform_guest_request(&mut self, vm: &str, request: Request) {
        if self.foreground.as_deref() != Some(vm) {
            warn!(
                vm,
                ?request,
                "ignoring a request from a guest in the background"
            );
            return;
        }
        info!(vm, ?request, "guest request");
        match request {
            Request::SwitchTo(target) => self.switch_to(&target),
            Request::OpenSettings => {
                let management = self
                    .vms
                    .iter()
                    .find(|vm| vm.definition.class == Class::Management)
                    .map(|vm| vm.id.clone());
                let Some(id) = management else {
                    warn!("there is no management VM to open Settings in");
                    return;
                };
                self.switch_to(&id);
            }
        }
    }

    /// The running VMs set to serial that have no link, and when each is
    /// next tried.
    fn unlinked_serial_ports(&self, now: Instant) -> Vec<(String, Instant)> {
        self.running
            .iter()
            .map(|running| running.id.as_str())
            .filter(|&id| self.running_guest_link(id) == GuestServices::Serial)
            .filter(|&id| !self.guests.links.iter().any(|link| link.vm == id))
            .map(|id| {
                let at = self.guests.retry.get(id).copied().unwrap_or(now);
                (id.to_owned(), at)
            })
            .collect()
    }

    pub(super) fn guests_next_tick(&self) -> Option<Instant> {
        let serial = self
            .unlinked_serial_ports(Instant::now())
            .into_iter()
            .map(|(_, at)| at);
        self.guests
            .links
            .iter()
            .filter_map(Link::due)
            .chain(serial)
            .min()
    }

    /// Connects to the serial ports that are due a try, and sends the
    /// heartbeats that are due.
    pub(super) fn guests_tick(&mut self, now: Instant) {
        let due: Vec<String> = self
            .unlinked_serial_ports(now)
            .into_iter()
            .filter(|(_, at)| *at <= now)
            .map(|(id, _)| id)
            .collect();
        for id in due {
            self.connect_serial(&id, now);
        }

        let mut links = mem::take(&mut self.guests.links);
        let mut changed = false;
        let mut ended: Vec<(String, GuestServices, LinkError)> = Vec::new();
        links.retain_mut(|link| match link.tick(now) {
            Ok(status_changed) => {
                changed |= status_changed;
                true
            }
            Err(error) => {
                changed |= link.session.is_some();
                ended.push((link.vm.clone(), link.transport, error));
                false
            }
        });
        self.guests.links.append(&mut links);
        for (vm, transport, error) in ended {
            self.guest_link_ended(&vm, transport, &error, now);
        }
        if changed {
            self.publish_vms();
        }
    }

    fn connect_serial(&mut self, id: &str, now: Instant) {
        let path = protocol::guest_socket(&self.runtime, id);
        let linked = UnixStream::connect(&path)
            .and_then(|stream| Link::new(id.to_owned(), GuestServices::Serial, stream.into()));
        match linked {
            Ok(link) => {
                info!(vm = id, socket = %path.display(), "guest services linked over serial");
                self.guests.retry.remove(id);
                self.add_guest_link(link);
            }
            Err(error) => {
                debug!(vm = id, socket = %path.display(), %error, "serial port not ready");
                self.guests.retry.insert(id.to_owned(), now + SERIAL_RETRY);
            }
        }
    }

    /// Forgets the links of VMs that have shut down.
    pub(super) fn guests_stopped(&mut self, stopped: &[String]) {
        self.guests.links.retain(|link| !stopped.contains(&link.vm));
        self.guests.retry.retain(|id, _| !stopped.contains(id));
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        os::unix::net::{UnixListener, UnixStream},
        time::{Duration, Instant},
    };

    use backplane_config::GuestServices;
    use backplane_protocol::guest::{
        self, Decoder, FromGuest, HEARTBEAT_INTERVAL, PROTOCOL, ToGuest,
    };

    use super::{CidClash, Heartbeat, Link, LinkError, Request, cid_clashes, clip};

    #[derive(Debug, Clone, Copy)]
    enum Event {
        Beat,
        Answer,
        AnswerStale,
        Wait,
    }

    /// The heartbeat's sequence and responsiveness after each event, one
    /// interval apart.
    #[test]
    fn heartbeats() {
        use Event::{Answer, AnswerStale, Beat, Wait};
        type Case = (&'static [Event], &'static [(Option<u32>, bool)]);
        let cases: [Case; 5] = [
            (&[Beat], &[(Some(1), true)]),
            (
                &[Beat, Answer, Beat],
                &[(Some(1), true), (None, true), (Some(2), true)],
            ),
            (
                &[Beat, Wait, Beat],
                &[(Some(1), true), (None, true), (Some(2), false)],
            ),
            (
                &[Beat, Beat, Answer],
                &[(Some(1), true), (Some(2), false), (None, true)],
            ),
            (
                &[Beat, Beat, AnswerStale, Beat],
                &[
                    (Some(1), true),
                    (Some(2), false),
                    (None, false),
                    (Some(3), false),
                ],
            ),
        ];
        for (events, expected) in cases {
            let start = Instant::now();
            let mut heartbeat = Heartbeat::new(start);
            let mut beats = 0;
            let mut sent = None;
            let observed: Vec<(Option<u32>, bool)> = events
                .iter()
                .map(|event| {
                    let now = start + HEARTBEAT_INTERVAL * beats;
                    let seq = match event {
                        Beat => {
                            beats += 1;
                            sent = heartbeat.beat(now);
                            sent
                        }
                        Answer => {
                            heartbeat.alive(sent.unwrap_or_default());
                            None
                        }
                        AnswerStale => {
                            heartbeat.alive(sent.unwrap_or_default().wrapping_sub(1));
                            None
                        }
                        Wait => heartbeat
                            .beat(now.checked_sub(Duration::from_millis(1)).expect("a time")),
                    };
                    (seq, heartbeat.responsive)
                })
                .collect();
            assert_eq!(observed, expected, "{events:?}");
        }
    }

    #[test]
    fn a_heartbeat_is_not_sent_early() {
        let start = Instant::now();
        let mut heartbeat = Heartbeat::new(start);
        assert_eq!(heartbeat.beat(start), Some(1));
        assert_eq!(heartbeat.beat(start + HEARTBEAT_INTERVAL / 2), None);
        assert!(!heartbeat.alive(1));
        assert!(heartbeat.responsive);
        assert_eq!(heartbeat.beat(start + HEARTBEAT_INTERVAL), Some(2));
    }

    #[test]
    fn cid_clashes_name_the_later_vm() {
        let clash = |id: &str, other: &str| CidClash {
            id: id.to_owned(),
            other: other.to_owned(),
            cid: super::guest_cid(id),
        };
        let cases: [(&[&str], Vec<CidClash>); 3] = [
            (&["xp", "linux", "win2k"], vec![]),
            (
                &["vm8408", "xp", "vm10342"],
                vec![clash("vm10342", "vm8408")],
            ),
            (&["vm10342", "vm8408"], vec![clash("vm8408", "vm10342")]),
        ];
        for (ids, expected) in cases {
            assert_eq!(cid_clashes(ids.iter().copied()), expected, "{ids:?}");
        }
    }

    #[test]
    fn long_texts_are_cut_short() {
        let cases = [
            ("Linux".to_owned(), "Linux".to_owned()),
            ("é".repeat(200), "é".repeat(128)),
            ("x".repeat(128), "x".repeat(128)),
        ];
        for (text, expected) in cases {
            assert_eq!(clip(text.clone()), expected, "{text}");
        }
    }

    /// The guest's end of a serial port: QEMU's chardev socket stands in for
    /// the port, and the test speaks the protocol through it.
    struct FakeGuest {
        stream: UnixStream,
        decoder: Decoder,
    }

    impl FakeGuest {
        fn send(&mut self, message: &FromGuest) {
            let frame = guest::encode(message).expect("encode");
            self.stream.write_all(&frame).expect("write");
        }

        fn send_bytes(&mut self, bytes: &[u8]) {
            self.stream.write_all(bytes).expect("write");
        }

        fn receive(&mut self) -> ToGuest {
            loop {
                if let Some(message) = self.decoder.pop().expect("decode") {
                    return message;
                }
                let mut buffer = [0; 256];
                let count = self.stream.read(&mut buffer).expect("read");
                assert_ne!(count, 0, "the host closed the link");
                self.decoder.push(&buffer[..count]);
            }
        }
    }

    /// Links to a socket served where QEMU would serve the serial port's.
    fn serial_link() -> (Link, FakeGuest) {
        let dir = std::env::temp_dir().join(format!("backplaned-guest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let path = dir.join(format!("{:?}.guest", std::thread::current().id()));
        if path.exists() {
            std::fs::remove_file(&path).expect("remove a stale socket");
        }
        let qemu = UnixListener::bind(&path).expect("bind");
        let host = UnixStream::connect(&path).expect("connect");
        let (guest, _) = qemu.accept().expect("accept");
        std::fs::remove_file(&path).expect("remove the socket");
        guest
            .set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");
        let link = Link::new("linux".to_owned(), GuestServices::Serial, host.into()).expect("link");
        let guest = FakeGuest {
            stream: guest,
            decoder: Decoder::default(),
        };
        (link, guest)
    }

    /// Waits for the link to have something to read, as the poll loop does.
    fn receive_when_readable(link: &mut Link, now: Instant) -> super::Received {
        use rustix::event::{PollFd, PollFlags, Timespec, poll};
        let mut fds = [PollFd::new(link, PollFlags::IN)];
        let timeout = Timespec {
            tv_sec: 5,
            tv_nsec: 0,
        };
        poll(&mut fds, Some(&timeout)).expect("poll");
        link.receive(now)
    }

    fn hello() -> FromGuest {
        FromGuest::Hello {
            protocol: PROTOCOL,
            agent: "Test Agent 1.0".to_owned(),
            os: "Linux 6.18.1".to_owned(),
        }
    }

    #[test]
    fn a_serial_guest_says_hello_answers_heartbeats_and_asks_for_things() {
        let (mut link, mut guest) = serial_link();
        let start = Instant::now();
        assert!(link.status().is_none());

        guest.send(&hello());
        let received = receive_when_readable(&mut link, start);
        assert!(received.changed && received.end.is_none());
        assert_eq!(
            guest.receive(),
            ToGuest::Welcome {
                protocol: PROTOCOL,
                vm: "linux".to_owned()
            }
        );
        let status = link.status().expect("a session");
        assert_eq!(
            (status.agent.as_str(), status.os.as_str(), status.responsive),
            ("Test Agent 1.0", "Linux 6.18.1", true)
        );

        assert!(!link.tick(start).expect("tick"));
        assert_eq!(guest.receive(), ToGuest::Heartbeat { seq: 1 });
        assert_eq!(link.due(), Some(start + HEARTBEAT_INTERVAL));

        // Unanswered by the next one: no longer responsive.
        let later = start + HEARTBEAT_INTERVAL;
        assert!(link.tick(later).expect("tick"));
        assert_eq!(guest.receive(), ToGuest::Heartbeat { seq: 2 });
        assert_eq!(link.status().map(|status| status.responsive), Some(false));

        guest.send(&FromGuest::Alive { seq: 2 });
        guest.send(&FromGuest::SwitchTo {
            vm: "xp".to_owned(),
        });
        guest.send(&FromGuest::OpenSettings);
        let mut requests = Vec::new();
        let mut changed = false;
        while requests.len() < 2 {
            let received = receive_when_readable(&mut link, later);
            assert!(received.end.is_none(), "{:?}", received.end);
            changed |= received.changed;
            requests.extend(received.requests);
        }
        assert!(changed);
        assert_eq!(link.status().map(|status| status.responsive), Some(true));
        assert_eq!(
            requests,
            [Request::SwitchTo("xp".to_owned()), Request::OpenSettings]
        );
    }

    #[test]
    fn what_arrives_before_the_guest_closes_still_counts() {
        let (mut link, mut guest) = serial_link();
        guest.send(&hello());
        receive_when_readable(&mut link, Instant::now());
        assert!(matches!(guest.receive(), ToGuest::Welcome { .. }));
        guest.send(&FromGuest::OpenSettings);
        drop(guest);
        let received = receive_when_readable(&mut link, Instant::now());
        assert_eq!(received.requests, [Request::OpenSettings]);
        assert!(matches!(received.end, Some(LinkError::Closed)));
    }

    #[test]
    fn bad_guests_end_the_link() {
        type IsExpected = fn(&LinkError) -> bool;
        let cases: [(Vec<u8>, IsExpected); 3] = [
            (
                guest::encode(&FromGuest::OpenSettings).expect("encode"),
                |error| matches!(error, LinkError::NoHello { .. }),
            ),
            (vec![0xff; 8], |error| matches!(error, LinkError::Frame(_))),
            (
                [
                    guest::encode(&hello()).expect("encode"),
                    vec![1, 0, 0, 0, 99],
                ]
                .concat(),
                |error| matches!(error, LinkError::Frame(_)),
            ),
        ];
        for (bytes, expected) in cases {
            let (mut link, mut guest) = serial_link();
            guest.send_bytes(&bytes);
            let mut end = None;
            while end.is_none() {
                end = receive_when_readable(&mut link, Instant::now()).end;
            }
            let end = end.expect("an end");
            assert!(expected(&end), "{bytes:?}: {end:?}");
        }
    }
}
