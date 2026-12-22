//! The link to `backplaned`'s control API over vsock: live environments in,
//! the Environments page's commands out.

use std::{
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

use backplane_protocol::{
    self as protocol, Connection,
    control::{Class, Message, Reply, Request, Update, VmStatus},
    vsock::{CONTROL_PORT, HOST_CID},
};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use tracing::{debug, info, warn};

use crate::{Data, Environment, Manager, Navigation, PowerCommand};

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

/// The sending half of the connection, while there is one.
type Link = Arc<Mutex<Option<Connection>>>;

/// Shows `backplaned`'s environments in `manager` and sends it the commands
/// given there, connecting again whenever the connection is lost.
pub fn connect(manager: &Manager) {
    let link = Link::default();

    let weak = manager.as_weak();
    let sender = Arc::clone(&link);
    manager.on_switch_to(move |index| {
        let Some(environment) = weak
            .upgrade()
            .and_then(|manager| environment(&manager, index))
        else {
            return;
        };
        let vm = environment.id.to_string();
        let request = if environment.running {
            Request::SwitchTo { vm }
        } else {
            Request::Start { vm }
        };
        send(&sender, &request);
    });

    let weak = manager.as_weak();
    let sender = Arc::clone(&link);
    manager.on_power(move |index, command| {
        let Some(environment) = weak
            .upgrade()
            .and_then(|manager| environment(&manager, index))
        else {
            return;
        };
        let vm = environment.id.to_string();
        let request = match command {
            PowerCommand::ShutDown => Request::ShutDown { vm },
            PowerCommand::Reset => Request::Reset { vm },
            PowerCommand::PowerOff => Request::PowerOff { vm },
        };
        send(&sender, &request);
    });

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
            *link.lock().unwrap_or_else(PoisonError::into_inner) = None;
            thread::sleep(RETRY);
        }
    });
}

fn environment(manager: &Manager, index: i32) -> Option<Environment> {
    let index = usize::try_from(index).ok()?;
    manager.global::<Data>().get_environments().row_data(index)
}

fn send(link: &Mutex<Option<Connection>>, request: &Request) {
    let mut link = link.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(connection) = link.as_mut() else {
        warn!(
            ?request,
            "not connected to backplaned; dropping the request"
        );
        return;
    };
    info!(?request, "sending to backplaned");
    if let Err(error) = connection.send(request, &[]) {
        warn!(?request, error = %crate::display_chain(&error), "failed to send to backplaned");
        *link = None;
    }
}

/// Subscribes and applies updates until the connection fails.
fn serve(weak: &slint::Weak<Manager>, link: &Mutex<Option<Connection>>) -> Result<(), Error> {
    let stream = protocol::vsock::connect_to(HOST_CID, CONTROL_PORT).map_err(Error::Connect)?;
    let mut connection = Connection::new(stream);
    connection.send(&Request::Subscribe, &[])?;
    *link.lock().unwrap_or_else(PoisonError::into_inner) = Some(connection.try_clone()?);
    info!("connected to backplaned");

    loop {
        match connection.receive::<Message>()?.message {
            Message::Update(Update::Vms { vms }) => show_vms(weak, vms),
            // The Devices page is not live yet.
            Message::Update(Update::Usb { .. }) | Message::Reply(Reply::Done) => {}
            Message::Reply(Reply::Failed { reason }) => {
                warn!(reason, "backplaned refused a request");
            }
            Message::Reply(reply) => warn!(?reply, "unexpected reply from backplaned"),
        }
    }
}

fn show_vms(weak: &slint::Weak<Manager>, vms: Vec<VmStatus>) {
    let shown = weak.upgrade_in_event_loop(move |manager| {
        let environments = environments(&vms);
        let data = manager.global::<Data>();
        data.set_has_primary(environments.iter().any(|environment| !environment.portable));
        data.set_has_portable(environments.iter().any(|environment| environment.portable));
        data.set_running_primary(
            environments
                .iter()
                .find(|environment| environment.running && !environment.portable)
                .map(|environment| environment.name.clone())
                .unwrap_or_default(),
        );
        let navigation = manager.global::<Navigation>();
        let last = i32::try_from(environments.len()).unwrap_or(i32::MAX) - 1;
        navigation.set_environment(navigation.get_environment().min(last).max(0));
        data.set_environments(ModelRc::new(VecModel::from(environments)));
    });
    if let Err(error) = shown {
        warn!(%error, "failed to show the environments");
    }
}

/// The environments the UI lists: every VM but the management VM itself.
fn environments(vms: &[VmStatus]) -> Vec<Environment> {
    vms.iter()
        .filter(|vm| vm.class != Class::Management)
        .map(|vm| Environment {
            id: vm.id.as_str().into(),
            name: vm.name.as_str().into(),
            status: status(vm).into(),
            portable: vm.class == Class::Portable,
            running: vm.running,
            icon: Image::default(),
            ..Environment::default()
        })
        .collect()
}

fn status(vm: &VmStatus) -> &'static str {
    match (vm.running, vm.default) {
        (true, true) => "Running, Default",
        (true, false) => "Running",
        (false, true) => "Stopped, Default",
        (false, false) => "Stopped",
    }
}

#[cfg(test)]
mod tests {
    use backplane_protocol::control::{Class, VmStatus};

    use super::environments;

    fn vm(id: &str, class: Class, running: bool, default: bool) -> VmStatus {
        VmStatus {
            id: id.to_owned(),
            name: id.to_uppercase(),
            class,
            running,
            default,
        }
    }

    #[test]
    fn environments_leave_out_the_management_vm_and_describe_state() {
        let vms = [
            vm("xp", Class::Primary, true, true),
            vm("manager", Class::Management, true, false),
            vm("w2k", Class::Primary, false, false),
            vm("proxy", Class::Portable, true, false),
            vm("ubuntu", Class::Portable, false, true),
        ];
        let listed: Vec<(String, String, bool)> = environments(&vms)
            .into_iter()
            .map(|environment| {
                (
                    environment.id.to_string(),
                    environment.status.to_string(),
                    environment.portable,
                )
            })
            .collect();
        let expected = [
            ("xp", "Running, Default", false),
            ("w2k", "Stopped", false),
            ("proxy", "Running", true),
            ("ubuntu", "Stopped, Default", true),
        ]
        .map(|(id, status, portable)| (id.to_owned(), status.to_owned(), portable));
        assert_eq!(listed, expected);
    }
}
