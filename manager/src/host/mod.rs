//! The link to `backplaned`'s control API over vsock: live state in, the
//! pages' commands out. Each page has its own module, which wires its
//! callbacks, shows its updates and handles the replies to its requests.

mod devices;
mod environments;
mod network;
mod system;

pub use environments::load_editor;

use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

use backplane_protocol::{
    self as protocol, Connection,
    control::{Message, Reply, Request, Update},
    vsock::{CONTROL_PORT, HOST_CID},
};
use slint::ComponentHandle;
use tracing::{debug, info, warn};

use crate::{Data, Manager, Navigation, Overlay};

/// How long to wait before connecting again, after failing to or after
/// `backplaned` has gone.
const RETRY: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("failed to connect to backplaned on vsock port {CONTROL_PORT}")]
    Connect(#[source] std::io::Error),
    #[error(transparent)]
    Protocol(#[from] protocol::Error),
}

/// The sending half of the connection, while there is one, and the requests
/// sent on it that await their replies, oldest first.
struct Linked {
    connection: Connection,
    pending: VecDeque<Request>,
}

/// Shared between the pages' callbacks, which send, and the thread that
/// reads replies and updates.
#[derive(Clone, Default)]
struct Link(Arc<Mutex<Option<Linked>>>);

impl Link {
    /// Sends `request` to `backplaned`. Its reply reaches the module of the
    /// page it belongs to, or the error dialogue if it was refused.
    fn send(&self, request: Request) {
        let mut link = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(linked) = link.as_mut() else {
            warn!(
                ?request,
                "not connected to backplaned; dropping the request"
            );
            return;
        };
        info!(?request, "sending to backplaned");
        match linked.connection.send(&request, &[]) {
            Ok(()) => linked.pending.push_back(request),
            Err(error) => {
                warn!(?request, error = %crate::display_chain(&error), "failed to send to backplaned");
                *link = None;
            }
        }
    }

    fn set(&self, linked: Option<Linked>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = linked;
    }

    /// The request a reply that just arrived answers.
    fn answered(&self) -> Option<Request> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .and_then(|linked| linked.pending.pop_front())
    }
}

/// Empties what the live pages show, so the sample data never passes for
/// the host's until `backplaned` sends the real state.
pub fn clear_live(manager: &Manager) {
    environments::clear(manager);
    devices::clear(manager);
    system::clear(manager);
    network::clear(manager);
    manager.global::<Data>().set_previews(false);
}

/// Shows `backplaned`'s state in `manager` and sends it the commands given
/// there, connecting again whenever the connection is lost.
pub fn connect(manager: &Manager) {
    let link = Link::default();
    environments::connect(manager, &link);
    devices::connect(manager, &link);
    system::connect(manager, &link);
    network::connect(manager, &link);

    let weak = manager.as_weak();
    thread::spawn(move || {
        let mut reported = false;
        loop {
            if let Err(error) = serve(&weak, &link) {
                // A missing backplaned is reported once, not every retry.
                if reported {
                    debug!(error = %crate::display_chain(&error), "still no connection to backplaned");
                } else {
                    warn!(error = %crate::display_chain(&error), "lost the connection to backplaned");
                }
                reported = true;
            }
            link.set(None);
            thread::sleep(RETRY);
        }
    });
}

/// Subscribes and applies updates until the connection fails.
fn serve(weak: &slint::Weak<Manager>, link: &Link) -> Result<(), Error> {
    let stream = protocol::vsock::connect_to(HOST_CID, CONTROL_PORT).map_err(Error::Connect)?;
    let mut connection = Connection::new(stream);
    connection.send(&Request::Subscribe, &[])?;
    link.set(Some(Linked {
        connection: connection.try_clone()?,
        pending: VecDeque::from([Request::Subscribe]),
    }));
    info!("connected to backplaned");

    loop {
        match connection.receive::<Message>()?.message {
            Message::Update(update) => show(weak, update),
            Message::Reply(reply) => replied(weak, link.answered(), reply),
        }
    }
}

fn show(weak: &slint::Weak<Manager>, update: Update) {
    match update {
        Update::Vms { vms } => environments::show_vms(weak, vms),
        Update::Usb { devices } => devices::show_usb(weak, devices),
        Update::Environments(update) => environments::show(weak, update),
        Update::Devices(update) => devices::show(weak, update),
        Update::System(update) => system::show(weak, update),
        Update::Network(update) => network::show(weak, update),
    }
}

fn replied(weak: &slint::Weak<Manager>, request: Option<Request>, reply: Reply) {
    let Some(request) = request else {
        warn!(?reply, "a reply from backplaned to no request");
        return;
    };
    match (request, reply) {
        (_, Reply::Done) => {}
        (request, Reply::Failed { reason }) => refused(weak, &request, reason),
        (Request::Environments(request), Reply::Environments(reply)) => {
            environments::replied(weak, request, reply);
        }
        (Request::Devices(request), Reply::Devices(reply)) => {
            devices::replied(weak, request, reply);
        }
        (Request::System(request), Reply::System(reply)) => system::replied(weak, request, reply),
        (Request::Network(request), Reply::Network(reply)) => {
            network::replied(weak, request, reply);
        }
        (request, reply) => warn!(?request, ?reply, "unexpected reply from backplaned"),
    }
}

/// Shows why `backplaned` refused `request` in the error dialogue.
fn refused(weak: &slint::Weak<Manager>, request: &Request, reason: String) {
    warn!(?request, reason, "backplaned refused a request");
    let title = format!("Could not {}", describe(request));
    let shown = weak.upgrade_in_event_loop(move |manager| {
        show_error(
            &manager,
            &title,
            "Backplane refused the request",
            "It gave this reason:",
            &reason,
        );
    });
    if let Err(error) = shown {
        warn!(%error, "failed to show the error");
    }
}

fn show_error(manager: &Manager, title: &str, heading: &str, text: &str, details: &str) {
    let data = manager.global::<Data>();
    data.set_error_title(title.into());
    data.set_error_heading(heading.into());
    data.set_error_text(text.into());
    data.set_error_details(details.into());
    manager
        .global::<Navigation>()
        .set_overlay(Overlay::ErrorDetails);
}

/// What `request` asked for, after "Could not".
fn describe(request: &Request) -> String {
    match request {
        Request::Subscribe => "follow Backplane's state".to_owned(),
        Request::ListVms => "list the environments".to_owned(),
        Request::Start { vm } => format!("start {vm}"),
        Request::SwitchTo { vm } => format!("switch to {vm}"),
        Request::ShutDown { vm } => format!("shut down {vm}"),
        Request::PowerOff { vm } => format!("power off {vm}"),
        Request::Reset { vm } => format!("reset {vm}"),
        Request::ListUsb => "list the USB devices".to_owned(),
        Request::Redirect { device, vm } => format!("redirect USB device {device} to {vm}"),
        Request::Return { device } => format!("return USB device {device}"),
        Request::Environments(request) => environments::describe(request),
        Request::Devices(request) => devices::describe(request),
        Request::System(request) => system::describe(request),
        Request::Network(request) => network::describe(request),
    }
}
