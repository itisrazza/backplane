//! The Environments page: the VMs and their state, and the commands to start,
//! show and power them.

use backplane_protocol::control::{Class, Request, VmStatus, environments};
use slint::{ComponentHandle, Image, Model, ModelRc, VecModel};
use tracing::warn;

use super::Link;
use crate::{Data, Environment, Manager, Navigation, PowerCommand};

pub(super) fn connect(manager: &Manager, link: &Link) {
    let weak = manager.as_weak();
    let sender = link.clone();
    manager.on_switch_to(move |index| {
        let Some(environment) = weak
            .upgrade()
            .and_then(|manager| environment(&manager, index))
        else {
            return;
        };
        let vm = environment.id.to_string();
        sender.send(if environment.running {
            Request::SwitchTo { vm }
        } else {
            Request::Start { vm }
        });
    });

    let weak = manager.as_weak();
    let sender = link.clone();
    manager.on_power(move |index, command| {
        let Some(environment) = weak
            .upgrade()
            .and_then(|manager| environment(&manager, index))
        else {
            return;
        };
        let vm = environment.id.to_string();
        sender.send(match command {
            PowerCommand::ShutDown => Request::ShutDown { vm },
            PowerCommand::Reset => Request::Reset { vm },
            PowerCommand::PowerOff => Request::PowerOff { vm },
        });
    });
}

/// Removes every environment, as on a new machine.
pub(super) fn clear(manager: &Manager) {
    let data = manager.global::<Data>();
    data.set_environments(ModelRc::new(VecModel::from(Vec::new())));
    data.set_has_primary(false);
    data.set_has_portable(false);
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "a stub until the page has updates of its own"
)]
pub(super) fn show(_weak: &slint::Weak<Manager>, update: environments::Update) {
    match update {}
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "a stub until the page has requests of its own"
)]
pub(super) fn replied(
    _weak: &slint::Weak<Manager>,
    _request: environments::Request,
    reply: environments::Reply,
) {
    match reply {}
}

/// What `request` asked for, after "Could not".
pub(super) fn describe(request: &environments::Request) -> String {
    match *request {}
}

fn environment(manager: &Manager, index: i32) -> Option<Environment> {
    let index = usize::try_from(index).ok()?;
    manager.global::<Data>().get_environments().row_data(index)
}

pub(super) fn show_vms(weak: &slint::Weak<Manager>, vms: Vec<VmStatus>) {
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
    use backplane_protocol::control::{Class, VmStatus, environments::Details};

    use super::environments;

    fn vm(id: &str, class: Class, running: bool, default: bool) -> VmStatus {
        VmStatus {
            id: id.to_owned(),
            name: id.to_uppercase(),
            class,
            running,
            default,
            details: Details::default(),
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
