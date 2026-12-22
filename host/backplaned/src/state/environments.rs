//! The Environments page's part of the control API: what each VM is made of.

use std::{
    cell::RefCell,
    collections::HashMap,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};

use backplane_config::{
    AudioModel, Class, Definition, Disk, DiskInterface, Display, GuestServices, Kernel, Machine,
    Network, NicModel, Rtc, Vm,
    edit::{self, Changes},
};
use backplane_protocol::control::{
    Update,
    environments::{self, Configuration},
};
use backplane_service::display_chain;
use tracing::{info, warn};

use super::{State, system};

#[derive(Debug, thiserror::Error)]
#[error("failed to read the size of disk {path}")]
struct DiskSizeError {
    path: PathBuf,
    #[source]
    source: io::Error,
}

/// The least memory a VM may be given, in MiB: enough for Windows 95.
const LEAST_MEMORY: u32 = 4;

/// Why a request was refused.
#[derive(Debug, thiserror::Error)]
pub(super) enum RequestError {
    #[error("there is no VM {vm}")]
    NoVm { vm: String },
    #[error("{vm} is the management VM, whose definition Backplane needs as it is")]
    Management { vm: String },
    #[error("{vm} is not a primary VM; only one of those can be the default")]
    NotPrimary { vm: String },
    #[error("only portable VMs start with Backplane beside the default one, and {vm} is not one")]
    NotPortable { vm: String },
    #[error("a VM needs at least {LEAST_MEMORY} MiB of memory, not {memory} MiB")]
    TooLittleMemory { memory: u32 },
    #[error("{memory} MiB is more memory than this computer's {total} MiB")]
    TooMuchMemory { memory: u32, total: u64 },
    #[error(transparent)]
    Host(#[from] system::Error),
    #[error(transparent)]
    Edit(#[from] edit::Error),
}

/// What the Environments page's requests keep between them.
#[derive(Debug, Default)]
pub(super) struct Environments {
    /// Each VM's last seen state and when it changed, by id. The VM list is
    /// made from `&State` whenever a VM starts or stops, so that is where
    /// the changes are seen.
    runs: RefCell<HashMap<String, Run>>,
}

/// A VM's state as last seen, and when backplaned saw it start and stop.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Run {
    running: bool,
    started: Option<SystemTime>,
    stopped: Option<SystemTime>,
}

impl Run {
    /// The run after seeing the VM `running` at `now`. A VM seen for the
    /// first time started or stopped at a time backplaned does not know.
    fn observe(previous: Option<Self>, running: bool, now: SystemTime) -> Self {
        match previous {
            None => Self {
                running,
                ..Self::default()
            },
            Some(previous) if previous.running == running => previous,
            Some(previous) if running => Self {
                running,
                started: Some(now),
                ..previous
            },
            Some(previous) => Self {
                running,
                stopped: Some(now),
                ..previous
            },
        }
    }
}

impl State {
    pub(super) fn environments_request(
        &mut self,
        request: &environments::Request,
    ) -> Result<(), RequestError> {
        match request {
            environments::Request::Configure { vm, configuration } => {
                self.configure(vm, configuration)
            }
            environments::Request::SetDefault { vm } => self.set_default(vm),
        }
    }

    /// Changes the definition of the VM `id`, for the next time it starts.
    fn configure(&mut self, id: &str, wanted: &Configuration) -> Result<(), RequestError> {
        let vm = self
            .vms
            .iter_mut()
            .find(|vm| vm.id == id)
            .ok_or_else(|| RequestError::NoVm { vm: id.to_owned() })?;
        let changes = changes(&vm.definition, wanted);
        if changes == Changes::default() {
            return Ok(());
        }
        check(vm, &changes, system::host_memory()?)?;
        edit::change_definition(&vm.dir, &changes)?;
        info!(id, ?changes, "changed the VM's definition");
        apply(&mut vm.definition, &changes);
        self.vms_changed();
        Ok(())
    }

    fn set_default(&mut self, id: &str) -> Result<(), RequestError> {
        let vm = self
            .find(id)
            .ok_or_else(|| RequestError::NoVm { vm: id.to_owned() })?;
        if vm.definition.class != Class::Primary {
            return Err(RequestError::NotPrimary { vm: id.to_owned() });
        }
        edit::set_default_vm(&self.home, id)?;
        info!(id, "changed the default VM");
        id.clone_into(&mut self.default_vm);
        self.vms_changed();
        Ok(())
    }

    /// The updates a client gets when it subscribes, beyond the VM list.
    #[allow(clippy::unused_self, reason = "the page has no updates of its own yet")]
    pub(super) fn environments_updates(&self) -> Vec<Update> {
        Vec::new()
    }

    /// What `vm` is made of, for its entry in the VM list.
    pub(super) fn vm_details(&self, vm: &Vm) -> environments::Details {
        let run = self.observe_run(&vm.id);
        let definition = &vm.definition;
        environments::Details {
            machine: machine(definition.machine),
            memory: definition.memory,
            display: display(definition.display),
            rtc: rtc(definition.rtc),
            disks: definition.disks.iter().map(disk).collect(),
            cdrom: cdrom(&definition.extra_args),
            network: definition
                .network
                .as_ref()
                .map(|network| nic(network.model)),
            audio: definition
                .audio
                .as_ref()
                .map(|audio| audio_model(audio.model)),
            kernel: definition.kernel.as_ref().map(kernel),
            autostart: definition.autostart,
            guest_services: guest_services(definition.guest_link()),
            extra_args: definition.extra_args.clone(),
            started: run.started,
            stopped: run.stopped,
        }
    }

    fn observe_run(&self, id: &str) -> Run {
        let mut runs = self.environments.runs.borrow_mut();
        let run = Run::observe(
            runs.get(id).copied(),
            self.is_running(id),
            SystemTime::now(),
        );
        runs.insert(id.to_owned(), run);
        run
    }
}

/// What `wanted` changes in `definition`.
fn changes(definition: &Definition, wanted: &Configuration) -> Changes {
    fn changed<T: PartialEq>(current: &T, wanted: T) -> Option<T> {
        (*current != wanted).then_some(wanted)
    }
    let network = definition.network.as_ref().map(|network| network.model);
    Changes {
        memory: changed(&definition.memory, wanted.memory),
        machine: changed(
            &definition.machine,
            match wanted.machine {
                environments::Machine::Pc => Machine::Pc,
                environments::Machine::Q35 => Machine::Q35,
            },
        ),
        display: changed(
            &definition.display,
            match wanted.display {
                environments::Display::Std => Display::Std,
                environments::Display::Cirrus => Display::Cirrus,
                environments::Display::Bochs => Display::Bochs,
                environments::Display::VirtioGpu => Display::VirtioGpu,
            },
        ),
        network: changed(
            &network,
            wanted.network.map(|model| match model {
                environments::NicModel::Rtl8139 => NicModel::Rtl8139,
                environments::NicModel::Ne2kIsa => NicModel::Ne2kIsa,
                environments::NicModel::E1000 => NicModel::E1000,
            }),
        ),
        autostart: changed(&definition.autostart, wanted.autostart),
    }
}

/// Refuses changes that `vm` cannot run with on a host with `host_memory`
/// bytes of memory.
fn check(vm: &Vm, changes: &Changes, host_memory: u64) -> Result<(), RequestError> {
    let class = vm.definition.class;
    if class == Class::Management {
        return Err(RequestError::Management { vm: vm.id.clone() });
    }
    if changes.autostart == Some(true) && class != Class::Portable {
        return Err(RequestError::NotPortable { vm: vm.id.clone() });
    }
    let total = host_memory >> 20;
    match changes.memory {
        Some(memory) if memory < LEAST_MEMORY => Err(RequestError::TooLittleMemory { memory }),
        Some(memory) if u64::from(memory) > total => {
            Err(RequestError::TooMuchMemory { memory, total })
        }
        _ => Ok(()),
    }
}

/// Makes `changes` to a definition already loaded, as they were to its file.
fn apply(definition: &mut Definition, changes: &Changes) {
    let Changes {
        memory,
        machine,
        display,
        network,
        autostart,
    } = *changes;
    definition.memory = memory.unwrap_or(definition.memory);
    definition.machine = machine.unwrap_or(definition.machine);
    definition.display = display.unwrap_or(definition.display);
    definition.autostart = autostart.unwrap_or(definition.autostart);
    if let Some(model) = network {
        definition.network = model.map(|model| Network { model });
    }
}

fn machine(machine: Machine) -> environments::Machine {
    match machine {
        Machine::Pc => environments::Machine::Pc,
        Machine::Q35 => environments::Machine::Q35,
    }
}

fn display(display: Display) -> environments::Display {
    match display {
        Display::Std => environments::Display::Std,
        Display::Cirrus => environments::Display::Cirrus,
        Display::Bochs => environments::Display::Bochs,
        Display::VirtioGpu => environments::Display::VirtioGpu,
    }
}

fn rtc(rtc: Rtc) -> environments::Rtc {
    match rtc {
        Rtc::Localtime => environments::Rtc::Localtime,
        Rtc::Utc => environments::Rtc::Utc,
    }
}

fn nic(model: NicModel) -> environments::NicModel {
    match model {
        NicModel::Rtl8139 => environments::NicModel::Rtl8139,
        NicModel::Ne2kIsa => environments::NicModel::Ne2kIsa,
        NicModel::E1000 => environments::NicModel::E1000,
    }
}

fn audio_model(model: AudioModel) -> environments::AudioModel {
    match model {
        AudioModel::Sb16 => environments::AudioModel::Sb16,
        AudioModel::Ac97 => environments::AudioModel::Ac97,
    }
}

fn guest_services(link: GuestServices) -> Option<environments::GuestServices> {
    match link {
        GuestServices::None => None,
        GuestServices::Vsock => Some(environments::GuestServices::Vsock),
        GuestServices::Serial => Some(environments::GuestServices::Serial),
    }
}

fn path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn kernel(kernel: &Kernel) -> environments::Kernel {
    environments::Kernel {
        image: path(&kernel.image),
        initrd: kernel.initrd.as_deref().map(path),
        command_line: kernel.command_line.clone(),
    }
}

fn disk(disk: &Disk) -> environments::Disk {
    let size = disk_size(&disk.path)
        .inspect_err(|error| warn!(error = %display_chain(error), "disk size unknown"))
        .ok();
    environments::Disk {
        path: path(&disk.path),
        interface: match disk.interface {
            DiskInterface::Ide => environments::DiskInterface::Ide,
        },
        size,
    }
}

/// The size of the disk at `path` as the guest sees it.
fn disk_size(path: &Path) -> Result<u64, DiskSizeError> {
    let error = |source| DiskSizeError {
        path: path.to_owned(),
        source,
    };
    let mut file = File::open(path).map_err(error)?;
    let mut header = Vec::with_capacity(QCOW2_HEADER);
    file.by_ref()
        .take(QCOW2_HEADER as u64)
        .read_to_end(&mut header)
        .map_err(error)?;
    match qcow2_virtual_size(&header) {
        Some(size) => Ok(size),
        None => file
            .metadata()
            .map(|metadata| metadata.len())
            .map_err(error),
    }
}

/// How much of a qcow2 header holds its virtual size.
const QCOW2_HEADER: usize = 32;

/// A qcow2 image's virtual size, from the start of its header: a big-endian
/// `u64` at byte 24, after the magic. None if `header` is not qcow2.
fn qcow2_virtual_size(header: &[u8]) -> Option<u64> {
    if !header.starts_with(b"QFI\xfb") {
        return None;
    }
    let size = header.get(24..QCOW2_HEADER)?.try_into().ok()?;
    Some(u64::from_be_bytes(size))
}

/// The disc image QEMU's `-cdrom` option names in `args`, if any.
fn cdrom(args: &[String]) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == "-cdrom")
        .map(|pair| pair[1].clone())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use backplane_config::{
        Class, Definition, Display, GuestServices, Machine, Network, NicModel, Rtc, Vm,
        edit::Changes,
    };
    use backplane_protocol::control::environments::{self, Configuration};

    use super::{RequestError, Run, apply, cdrom, changes, check, qcow2_virtual_size};

    fn vm(class: Class) -> Vm {
        Vm {
            id: "vm".to_owned(),
            dir: "/vm".into(),
            definition: Definition {
                name: "VM".to_owned(),
                class,
                autostart: false,
                memory: 512,
                machine: Machine::default(),
                display: Display::default(),
                rtc: Rtc::default(),
                disks: Vec::new(),
                kernel: None,
                network: Some(Network {
                    model: NicModel::Rtl8139,
                }),
                audio: None,
                guest_services: GuestServices::default(),
                extra_args: Vec::new(),
            },
        }
    }

    fn unchanged() -> Configuration {
        Configuration {
            memory: 512,
            machine: environments::Machine::Pc,
            display: environments::Display::Std,
            network: Some(environments::NicModel::Rtl8139),
            autostart: false,
        }
    }

    #[test]
    fn configuring() {
        let cases = [
            (unchanged(), true),
            (
                Configuration {
                    memory: 1024,
                    machine: environments::Machine::Q35,
                    display: environments::Display::VirtioGpu,
                    network: None,
                    autostart: true,
                },
                false,
            ),
            (
                Configuration {
                    network: Some(environments::NicModel::E1000),
                    ..unchanged()
                },
                false,
            ),
        ];
        for (wanted, same) in cases {
            let mut definition = vm(Class::Portable).definition;
            let wanted_changes = changes(&definition, &wanted);
            assert_eq!(wanted_changes == Changes::default(), same, "{wanted:?}");
            apply(&mut definition, &wanted_changes);
            assert_eq!(
                changes(&definition, &wanted),
                Changes::default(),
                "{wanted:?}"
            );
        }
    }

    type Expected = fn(&Result<(), RequestError>) -> bool;

    #[test]
    fn refusals() {
        let memory = |memory| Configuration {
            memory,
            ..unchanged()
        };
        let autostart = Configuration {
            autostart: true,
            ..unchanged()
        };
        let cases: [(Class, Configuration, Expected); 8] = [
            (Class::Primary, memory(1024), |result| result.is_ok()),
            (Class::Primary, memory(2048), |result| result.is_ok()),
            (Class::Primary, memory(2049), |result| {
                matches!(result, Err(RequestError::TooMuchMemory { .. }))
            }),
            (Class::Primary, memory(0), |result| {
                matches!(result, Err(RequestError::TooLittleMemory { .. }))
            }),
            (Class::Primary, memory(4), |result| result.is_ok()),
            (Class::Portable, autostart.clone(), |result| result.is_ok()),
            (Class::Primary, autostart, |result| {
                matches!(result, Err(RequestError::NotPortable { .. }))
            }),
            (Class::Management, memory(1024), |result| {
                matches!(result, Err(RequestError::Management { .. }))
            }),
        ];
        for (class, wanted, is_expected) in cases {
            let vm = vm(class);
            let result = check(&vm, &changes(&vm.definition, &wanted), 2 << 30);
            assert!(is_expected(&result), "{class:?} {wanted:?}: {result:?}");
        }
    }

    #[test]
    fn qcow2_virtual_sizes() {
        let header = |magic: &[u8], size: u64| [magic, &[0; 20], &size.to_be_bytes()[..]].concat();
        let cases = [
            (header(b"QFI\xfb", 20 << 30), Some(20 << 30)),
            (header(b"QFI\xfb", 0), Some(0)),
            (header(b"QFI\xfa", 20 << 30), None),
            (header(b"QFI\xfb", 20 << 30)[..31].to_vec(), None),
            (Vec::new(), None),
        ];
        for (header, expected) in cases {
            assert_eq!(qcow2_virtual_size(&header), expected, "{header:?}");
        }
    }

    #[test]
    fn cdroms() {
        let args = |args: &[&str]| args.iter().map(|&arg| arg.to_owned()).collect::<Vec<_>>();
        let cases = [
            (args(&["-cdrom", "xp.iso", "-boot", "d"]), Some("xp.iso")),
            (
                args(&["-boot", "d", "-cdrom", "/isos/xp.iso"]),
                Some("/isos/xp.iso"),
            ),
            (args(&["-cdrom"]), None),
            (args(&["-boot", "d"]), None),
            (args(&[]), None),
        ];
        for (args, expected) in cases {
            assert_eq!(cdrom(&args).as_deref(), expected, "{args:?}");
        }
    }

    #[test]
    fn runs() {
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1000);
        let now = then + Duration::from_secs(60);
        let run = |running, started, stopped| Run {
            running,
            started,
            stopped,
        };
        let cases = [
            (None, true, run(true, None, None)),
            (None, false, run(false, None, None)),
            (
                Some(run(true, Some(then), None)),
                true,
                run(true, Some(then), None),
            ),
            (
                Some(run(false, None, None)),
                true,
                run(true, Some(now), None),
            ),
            (
                Some(run(true, Some(then), None)),
                false,
                run(false, Some(then), Some(now)),
            ),
            (
                Some(run(false, Some(then), Some(then))),
                true,
                run(true, Some(now), Some(then)),
            ),
        ];
        for (previous, running, expected) in cases {
            assert_eq!(
                Run::observe(previous, running, now),
                expected,
                "{previous:?} {running}"
            );
        }
    }
}
