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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use backplane_config::Definition;

    use super::*;

    fn vm(id: &str, class: Class, autostart: bool) -> Vm {
        Vm {
            id: id.to_owned(),
            dir: PathBuf::from("/vm").join(id),
            definition: Definition {
                name: id.to_owned(),
                class,
                autostart,
                memory: 64,
                machine: backplane_config::Machine::default(),
                display: backplane_config::Display::default(),
                rtc: backplane_config::Rtc::default(),
                disks: Vec::new(),
                kernel: None,
                network: None,
                audio: None,
                guest_services: backplane_config::GuestServices::default(),
                extra_args: Vec::new(),
            },
        }
    }

    fn running<'a>(vms: &[(&'a str, Class)]) -> Vec<Running<'a>> {
        vms.iter()
            .map(|&(id, class)| Running { id, class })
            .collect()
    }

    #[test]
    fn switching() {
        let cases = [
            (
                "a running VM is shown",
                vm("blank", Class::Portable, false),
                vec![("xp", Class::Primary), ("blank", Class::Portable)],
                Switch::Show,
            ),
            (
                "a running primary VM is shown",
                vm("xp", Class::Primary, false),
                vec![("xp", Class::Primary)],
                Switch::Show,
            ),
            (
                "a stopped portable VM starts beside the primary",
                vm("blank", Class::Portable, false),
                vec![("xp", Class::Primary)],
                Switch::Start,
            ),
            (
                "a stopped management VM starts beside the primary",
                vm("manager", Class::Management, false),
                vec![("xp", Class::Primary)],
                Switch::Start,
            ),
            (
                "a primary VM starts when no primary runs",
                vm("xp", Class::Primary, false),
                vec![("blank", Class::Portable)],
                Switch::Start,
            ),
            (
                "a primary VM starts when nothing runs",
                vm("xp", Class::Primary, false),
                vec![],
                Switch::Start,
            ),
            (
                "another primary VM replaces the running one",
                vm("win7", Class::Primary, false),
                vec![("blank", Class::Portable), ("xp", Class::Primary)],
                Switch::Replace { running: "xp" },
            ),
        ];
        for (name, target, vms, expected) in cases {
            assert_eq!(switch(&target, &running(&vms)), expected, "{name}");
        }
    }

    #[test]
    fn boot() {
        let cases = [
            (
                "the default VM alone",
                vec![
                    vm("blank", Class::Portable, false),
                    vm("xp", Class::Primary, false),
                ],
                "xp",
                vec!["xp"],
            ),
            (
                "the default VM first, then autostart portable VMs in order",
                vec![
                    vm("a", Class::Portable, true),
                    vm("b", Class::Portable, false),
                    vm("c", Class::Portable, true),
                    vm("xp", Class::Primary, false),
                ],
                "xp",
                vec!["xp", "a", "c"],
            ),
            (
                "autostart on a primary or management VM is ignored",
                vec![
                    vm("manager", Class::Management, true),
                    vm("win7", Class::Primary, true),
                    vm("xp", Class::Primary, false),
                ],
                "xp",
                vec!["xp"],
            ),
            (
                "a default VM marked autostart starts once",
                vec![vm("blank", Class::Portable, true)],
                "blank",
                vec!["blank"],
            ),
            (
                "an unknown default VM starts nothing in its place",
                vec![vm("blank", Class::Portable, true)],
                "xp",
                vec!["blank"],
            ),
        ];
        for (name, vms, default, expected) in cases {
            let ids: Vec<&str> = boot_vms(&vms, default)
                .iter()
                .map(|vm| vm.id.as_str())
                .collect();
            assert_eq!(ids, expected, "{name}");
        }
    }

    #[test]
    fn fallback() {
        let cases = [
            ("nothing running shows nothing", vec![], None),
            (
                "the primary VM comes first",
                vec![("blank", Class::Portable), ("xp", Class::Primary)],
                Some("xp"),
            ),
            (
                "without a primary VM, the first running VM",
                vec![("a", Class::Portable), ("b", Class::Portable)],
                Some("a"),
            ),
        ];
        for (name, vms, expected) in cases {
            assert_eq!(fallback_foreground(&running(&vms)), expected, "{name}");
        }
    }
}
