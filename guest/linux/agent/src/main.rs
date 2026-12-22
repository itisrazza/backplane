//! Backplane's reference guest agent for Linux. It links to `backplaned` over
//! vsock or a serial port, answers heartbeats, and asks Backplane to switch
//! VMs or open Settings. It is for trying the host side, and the model for
//! the Windows agents.

use std::{
    convert::Infallible,
    io,
    os::fd::OwnedFd,
    path::{Path, PathBuf},
    process::ExitCode,
    thread,
    time::{Duration, Instant},
};

use backplane_protocol::{
    guest::{self, Decoder, FromGuest, PROTOCOL, SILENCE_TIMEOUT, ToGuest},
    vsock::{self, GUEST_PORT, HOST_CID},
};
use backplane_service::display_chain;
use clap::{Parser, Subcommand};
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    fs::{Mode, OFlags, open},
    io::{Errno, read, write},
    termios::{OptionalActions, QueueSelector, tcflush, tcgetattr, tcsetattr},
};
use tracing::{debug, info, warn};

/// How long to wait before linking again after the link is lost.
const RETRY: Duration = Duration::from_secs(2);

/// Links the guest to Backplane.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Use this serial port instead of vsock, such as /dev/ttyS1 (COM2).
    #[arg(long, global = true)]
    serial: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Stay linked and answer heartbeats, linking again whenever the link is
    /// lost. The default.
    Run,
    /// Ask Backplane to make another VM foreground.
    SwitchTo { vm: String },
    /// Ask Backplane to show the management VM.
    Settings,
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("failed to connect to backplaned over vsock (CID {HOST_CID}, port {GUEST_PORT})")]
    Vsock(#[source] io::Error),
    #[error("failed to open serial port {path}")]
    OpenSerial {
        path: PathBuf,
        #[source]
        source: Errno,
    },
    #[error("failed to set up serial port {path}")]
    Termios {
        path: PathBuf,
        #[source]
        source: Errno,
    },
    #[error("failed to read from backplaned")]
    Read(#[source] Errno),
    #[error("failed to write to backplaned")]
    Write(#[source] Errno),
    #[error("failed to wait for backplaned")]
    Poll(#[source] Errno),
    #[error("backplaned closed the link")]
    Closed,
    #[error("backplaned sent a bad frame")]
    Frame(#[from] guest::Error),
    #[error("backplaned did not answer hello within {SILENCE_TIMEOUT:?}")]
    NoWelcome,
}

fn main() -> ExitCode {
    backplane_service::init_logging();
    let args = Args::parse();
    let serial = args.serial.as_deref();
    let result = match args.command.unwrap_or(Command::Run) {
        Command::Run => run(serial).map(|never| match never {}),
        Command::SwitchTo { vm } => ask(serial, &FromGuest::SwitchTo { vm }),
        Command::Settings => ask(serial, &FromGuest::OpenSettings),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(error = %display_chain(&error), "backplane-agent failed");
            ExitCode::FAILURE
        }
    }
}

fn run(serial: Option<&Path>) -> Result<Infallible, Error> {
    loop {
        let Err(error) = serve(serial);
        warn!(error = %display_chain(&error), "link lost; linking again");
        thread::sleep(RETRY);
    }
}

fn serve(serial: Option<&Path>) -> Result<Infallible, Error> {
    let mut link = Link::open(serial)?;
    link.hello()?;
    loop {
        link.step()?;
    }
}

/// Links, sends one request, and leaves. A running agent on the same serial
/// port would read the answers meant for this one, so stop it first.
fn ask(serial: Option<&Path>, request: &FromGuest) -> Result<(), Error> {
    let mut link = Link::open(serial)?;
    link.hello()?;
    info!(?request, "asking backplaned");
    link.send(request)
}

/// The guest's agent name and OS, for `Hello`.
fn hello_message() -> FromGuest {
    let uname = rustix::system::uname();
    FromGuest::Hello {
        protocol: PROTOCOL,
        agent: format!("Backplane Agent {}", env!("CARGO_PKG_VERSION")),
        os: format!(
            "{} {}",
            uname.sysname().to_string_lossy(),
            uname.release().to_string_lossy()
        ),
    }
}

/// The link to `backplaned`.
struct Link {
    stream: OwnedFd,
    decoder: Decoder,
    /// A serial port is a plain byte stream that never closes, so the agent
    /// resynchronises it rather than linking again.
    serial: bool,
}

impl Link {
    fn open(serial: Option<&Path>) -> Result<Self, Error> {
        let Some(path) = serial else {
            let stream = vsock::connect_to(HOST_CID, GUEST_PORT).map_err(Error::Vsock)?;
            return Ok(Self::new(stream, false));
        };
        let stream = open_serial(path)?;
        Ok(Self::new(stream, true))
    }

    fn new(stream: OwnedFd, serial: bool) -> Self {
        Self {
            stream,
            decoder: Decoder::default(),
            serial,
        }
    }

    /// Says hello and waits for the welcome, answering anything else that
    /// arrives meanwhile.
    fn hello(&mut self) -> Result<String, Error> {
        self.resync()?;
        self.send(&hello_message())?;
        let deadline = Instant::now() + SILENCE_TIMEOUT;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.receive(left)? {
                Some(ToGuest::Welcome { protocol, vm }) => {
                    info!(vm, protocol, "welcomed by backplaned");
                    return Ok(vm);
                }
                Some(message) => self.answer(message)?,
                None => return Err(Error::NoWelcome),
            }
        }
    }

    /// Handles the next message. Silence, or garbage on a serial port, means
    /// the host may have lost track of the link, so the agent says hello
    /// again.
    fn step(&mut self) -> Result<(), Error> {
        match self.receive(SILENCE_TIMEOUT) {
            Ok(Some(message)) => self.answer(message),
            Ok(None) => {
                warn!("heard nothing from backplaned; saying hello again");
                self.hello().map(drop)
            }
            Err(Error::Frame(error)) if self.serial => {
                warn!(error = %display_chain(&error), "garbled serial link; saying hello again");
                self.hello().map(drop)
            }
            Err(error) => Err(error),
        }
    }

    fn answer(&mut self, message: ToGuest) -> Result<(), Error> {
        match message {
            ToGuest::Heartbeat { seq } => {
                debug!(seq, "heartbeat");
                self.send(&FromGuest::Alive { seq })
            }
            ToGuest::Welcome { protocol, vm } => {
                info!(vm, protocol, "welcomed by backplaned");
                Ok(())
            }
            ToGuest::PowerButton => {
                info!("power button pressed");
                Ok(())
            }
            ToGuest::Displays(displays) => {
                info!(?displays, "displays");
                Ok(())
            }
        }
    }

    /// Forgets any partial message, and on a serial port anything still
    /// waiting to be read.
    fn resync(&mut self) -> Result<(), Error> {
        self.decoder.clear();
        if self.serial {
            tcflush(&self.stream, QueueSelector::IFlush).map_err(Error::Read)?;
        }
        Ok(())
    }

    fn send(&self, message: &FromGuest) -> Result<(), Error> {
        let frame = guest::encode(message)?;
        let mut left = frame.as_slice();
        while !left.is_empty() {
            match write(&self.stream, left) {
                Ok(written) => left = &left[written..],
                Err(Errno::INTR) => {}
                Err(errno) => return Err(Error::Write(errno)),
            }
        }
        Ok(())
    }

    /// The next message, or `None` if none arrives within `timeout`.
    fn receive(&mut self, timeout: Duration) -> Result<Option<ToGuest>, Error> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(message) = self.decoder.pop()? {
                return Ok(Some(message));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() || !self.wait(left)? {
                return Ok(None);
            }
            let mut buffer = [0; 1024];
            match read(&self.stream, &mut buffer) {
                Ok(0) => return Err(Error::Closed),
                Ok(count) => self.decoder.push(&buffer[..count]),
                Err(Errno::INTR | Errno::AGAIN) => {}
                Err(errno) => return Err(Error::Read(errno)),
            }
        }
    }

    /// Waits up to `timeout` for something to read. Returns whether there is.
    fn wait(&self, timeout: Duration) -> Result<bool, Error> {
        let mut fds = [PollFd::new(&self.stream, PollFlags::IN)];
        let timeout = Timespec {
            tv_sec: timeout.as_secs().try_into().unwrap_or(i64::MAX),
            tv_nsec: timeout.subsec_nanos().into(),
        };
        match poll(&mut fds, Some(&timeout)) {
            Ok(ready) => Ok(ready > 0),
            Err(Errno::INTR) => Ok(false),
            Err(errno) => Err(Error::Poll(errno)),
        }
    }
}

/// Opens a serial port in raw mode, so every byte passes through untouched.
fn open_serial(path: &Path) -> Result<OwnedFd, Error> {
    let stream = open(
        path,
        OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(|source| Error::OpenSerial {
        path: path.to_owned(),
        source,
    })?;
    let termios_error = |source| Error::Termios {
        path: path.to_owned(),
        source,
    };
    let mut termios = tcgetattr(&stream).map_err(termios_error)?;
    termios.make_raw();
    tcsetattr(&stream, OptionalActions::Now, &termios).map_err(termios_error)?;
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
        thread,
        time::Duration,
    };

    use backplane_protocol::guest::{self, Decoder, FromGuest, PROTOCOL, ToGuest};

    use super::{Error, Link};

    /// `backplaned`'s end of the link.
    struct FakeHost {
        stream: UnixStream,
        decoder: Decoder,
    }

    impl FakeHost {
        fn send(&mut self, message: &ToGuest) {
            let frame = guest::encode(message).expect("encode");
            self.stream.write_all(&frame).expect("write");
        }

        fn receive(&mut self) -> FromGuest {
            loop {
                if let Some(message) = self.decoder.pop().expect("decode") {
                    return message;
                }
                let mut buffer = [0; 256];
                let count = self.stream.read(&mut buffer).expect("read");
                assert_ne!(count, 0, "the agent closed the link");
                self.decoder.push(&buffer[..count]);
            }
        }
    }

    fn linked() -> (Link, FakeHost) {
        let (agent, host) = UnixStream::pair().expect("a socket pair");
        host.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("a read timeout");
        let host = FakeHost {
            stream: host,
            decoder: Decoder::default(),
        };
        (Link::new(agent.into(), false), host)
    }

    #[test]
    fn the_agent_says_hello_and_answers_heartbeats() {
        let (mut link, mut host) = linked();
        let agent = thread::spawn(move || {
            let vm = link.hello()?;
            link.step()?;
            link.step()?;
            link.send(&FromGuest::OpenSettings)?;
            Ok::<_, Error>(vm)
        });

        let FromGuest::Hello {
            protocol,
            agent: name,
            os,
        } = host.receive()
        else {
            panic!("the agent did not say hello first");
        };
        assert_eq!(protocol, PROTOCOL);
        assert!(name.starts_with("Backplane Agent "), "{name}");
        assert_ne!(os, "");

        host.send(&ToGuest::Welcome {
            protocol: PROTOCOL,
            vm: "linux".to_owned(),
        });
        host.send(&ToGuest::Heartbeat { seq: 1 });
        assert_eq!(host.receive(), FromGuest::Alive { seq: 1 });
        host.send(&ToGuest::PowerButton);
        assert_eq!(host.receive(), FromGuest::OpenSettings);
        assert_eq!(agent.join().expect("the agent").expect("no error"), "linux");
    }

    #[test]
    fn a_closed_host_ends_the_link() {
        let (mut link, host) = linked();
        drop(host);
        assert!(matches!(
            link.receive(Duration::from_secs(1)),
            Err(Error::Closed)
        ));
    }
}
