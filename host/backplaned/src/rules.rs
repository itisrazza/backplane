//! The VM class rules: which VMs start at boot, what switching to a VM takes,
//! and what to show when the foreground VM goes away.

use backplane_config::{Class, Vm};

/// A running VM, as the rules see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Running<'a> {
    pub id: &'a str,
    pub class: Class,
}

/// What switching to a VM takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Switch<'a> {
    /// It is running: show it.
    Show,
    /// It is not running: start it, then show it.
    Start,
    /// It is a primary VM and another one is running, which must shut down
    /// before it can start.
    Replace { running: &'a str },
}

pub fn switch<'a>(target: &Vm, running: &[Running<'a>]) -> Switch<'a> {
    if running.iter().any(|vm| vm.id == target.id) {
        return Switch::Show;
    }
    if target.definition.class != Class::Primary {
        return Switch::Start;
    }
    running_primary(running).map_or(Switch::Start, |running| Switch::Replace { running })
}

/// The primary VM that is running, if there is one.
pub fn running_primary<'a>(running: &[Running<'a>]) -> Option<&'a str> {
    running
        .iter()
        .find(|vm| vm.class == Class::Primary)
        .map(|vm| vm.id)
}

/// The VMs to start when Backplane starts: the default VM, then the portable
/// VMs marked to autostart.
pub fn boot_vms<'a>(vms: &'a [Vm], default: &str) -> Vec<&'a Vm> {
    let default_vm = vms.iter().filter(|vm| vm.id == default);
    let autostart = vms.iter().filter(|vm| {
        vm.id != default && vm.definition.autostart && vm.definition.class == Class::Portable
    });
    default_vm.chain(autostart).collect()
}

/// The VM to show when there is no foreground VM: the primary VM if it is
/// running, otherwise the first running VM.
pub fn fallback_foreground<'a>(running: &[Running<'a>]) -> Option<&'a str> {
    running_primary(running).or_else(|| running.first().map(|vm| vm.id))
}
