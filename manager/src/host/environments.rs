//! The Environments page: the VMs and their state, and the commands to start,
//! show and power them.

use std::{
    path::Path,
    time::{Duration, SystemTime},
};

use backplane_protocol::control::{
    Class, Request, VmStatus,
    environments::{
        self, AudioModel, Configuration, Details, Disk, Display, GuestServices, Machine, NicModel,
        Rtc,
    },
};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use tracing::warn;

use super::{Link, show_error};
use crate::{
    Data, Environment, EnvironmentEditor, HostCommands, Icons, ListRow, Manager, Navigation,
    PowerCommand,
};

pub(super) fn connect(manager: &Manager, link: &Link) {
    let weak = manager.as_weak();
    let sender = link.clone();
    manager.on_switch_to(move |index| {
        let Some(environment) = weak
            .upgrade()
            .and_then(|manager| listed_at(&manager, index))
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
            .and_then(|manager| listed_at(&manager, index))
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

    let weak = manager.as_weak();
    let sender = link.clone();
    manager.global::<EnvironmentEditor>().on_apply(move || {
        if let Some(manager) = weak.upgrade() {
            apply(&manager, &sender);
        }
    });

    let weak = manager.as_weak();
    let sender = link.clone();
    manager
        .global::<HostCommands>()
        .on_return_to_primary(move || {
            let primary = weak.upgrade().and_then(|manager| {
                manager
                    .global::<Data>()
                    .get_environments()
                    .iter()
                    .find(|environment| environment.running && !environment.portable)
            });
            if let Some(primary) = primary {
                sender.send(Request::SwitchTo {
                    vm: primary.id.to_string(),
                });
            }
        });
}

/// Sends the editor's changes.
fn apply(manager: &Manager, link: &Link) {
    let editor = manager.global::<EnvironmentEditor>();
    let vm = editor.get_saved().id.to_string();
    let choices = Choices {
        memory: editor.get_memory().into(),
        machine: editor.get_machine(),
        display: editor.get_display(),
        network: editor.get_network(),
        autostart: editor.get_autostart(),
    };
    let Some(configuration) = configuration(&choices) else {
        show_error(
            manager,
            &format!("Could not change {vm}"),
            "The memory is not a whole number",
            "Give it in MiB, such as 512. This was typed:",
            &choices.memory,
        );
        return;
    };
    link.send(Request::Environments(environments::Request::Configure {
        vm: vm.clone(),
        configuration,
    }));
    if editor.get_default() && !editor.get_saved().default {
        link.send(Request::Environments(environments::Request::SetDefault {
            vm,
        }));
    }
}

/// What the Hardware and Boot tabs have chosen: the memory as typed, and the
/// indices of the options.
#[derive(Debug, Clone)]
struct Choices {
    memory: String,
    machine: i32,
    display: i32,
    network: i32,
    autostart: bool,
}

/// The choices as the control API takes them, or none if the memory is not
/// a number.
fn configuration(choices: &Choices) -> Option<Configuration> {
    let at = |index: i32| usize::try_from(index).ok();
    Some(Configuration {
        memory: choices.memory.trim().parse().ok()?,
        machine: *MACHINES.get(at(choices.machine)?)?,
        display: *DISPLAYS.get(at(choices.display)?)?,
        // The option after the last adapter is no adapter.
        network: at(choices.network).and_then(|index| ADAPTERS.get(index).copied()),
        autostart: choices.autostart,
    })
}

/// Shows the selected environment's settings in the editor. Changes being
/// made to that environment are kept.
pub fn load_editor(manager: &Manager) {
    let editor = manager.global::<EnvironmentEditor>();
    let selected =
        listed_at(manager, manager.global::<Navigation>().get_environment()).unwrap_or_default();
    if editor.get_changed() && editor.get_saved().id == selected.id {
        editor.set_saved(selected);
    } else {
        editor.invoke_load(selected);
    }
}

/// Removes every environment, as on a new machine. Backplane has no
/// snapshots yet, so they stay empty.
pub(super) fn clear(manager: &Manager) {
    let data = manager.global::<Data>();
    data.set_environments(model(Vec::new()));
    data.set_environment_choices(model(Vec::new()));
    data.set_snapshots(model(Vec::new()));
    data.set_has_primary(false);
    data.set_has_portable(false);
    load_editor(manager);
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
    match request {
        environments::Request::Configure { vm, .. } => format!("change {vm}"),
        environments::Request::SetDefault { vm } => format!("make {vm} the default"),
    }
}

fn listed_at(manager: &Manager, index: i32) -> Option<Environment> {
    let index = usize::try_from(index).ok()?;
    manager.global::<Data>().get_environments().row_data(index)
}

pub(super) fn show_vms(weak: &slint::Weak<Manager>, vms: Vec<VmStatus>) {
    let shown = weak.upgrade_in_event_loop(move |manager| {
        let environments = environments(&vms);
        let data = manager.global::<Data>();
        let icon = manager.global::<Icons>().get_display();
        data.set_environment_choices(model(
            choices(&vms)
                .into_iter()
                .map(|cells| ListRow {
                    icon: icon.clone(),
                    ..row(&cells)
                })
                .collect(),
        ));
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
        data.set_environments(model(environments));
        load_editor(&manager);
    });
    if let Err(error) = shown {
        warn!(%error, "failed to show the environments");
    }
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn row(cells: &[String]) -> ListRow {
    ListRow {
        icon: Image::default(),
        cells: model(cells.iter().map(SharedString::from).collect()),
        depth: 0,
    }
}

/// The VMs the UI lists: every VM but the management VM itself.
fn listed(vms: &[VmStatus]) -> impl Iterator<Item = &VmStatus> {
    vms.iter().filter(|vm| vm.class != Class::Management)
}

fn environments(vms: &[VmStatus]) -> Vec<Environment> {
    listed(vms).map(environment).collect()
}

/// The environment picker's rows, in the same order as the environments:
/// name, then class and state.
fn choices(vms: &[VmStatus]) -> Vec<[String; 2]> {
    listed(vms)
        .map(|vm| {
            let class = if vm.class == Class::Portable {
                "Portable"
            } else {
                "Primary"
            };
            let state = if vm.running { "Running" } else { "Stopped" };
            [vm.name.clone(), format!("{class} · {state}")]
        })
        .collect()
}

fn environment(vm: &VmStatus) -> Environment {
    let details = &vm.details;
    let kernel = details.kernel.as_ref();
    let disks = disk_rows(details);
    Environment {
        id: vm.id.as_str().into(),
        name: vm.name.as_str().into(),
        status: status(vm).into(),
        machine: machine(details.machine).into(),
        icon: Image::default(),
        portable: vm.class == Class::Portable,
        running: vm.running,
        default: vm.default,
        autostart: details.autostart,
        memory: format!("{} MiB", details.memory).into(),
        disk: disk_summary(&disks).into(),
        cdrom: details.cdrom.as_deref().unwrap_or("None").into(),
        display: display(details.display).into(),
        network: details
            .network
            .map_or("None".to_owned(), |model| {
                format!("{}, QEMU user networking", nic(model))
            })
            .into(),
        audio: details
            .audio
            .map_or("None".to_owned(), |model| {
                format!("{}, no sound output yet", audio(model))
            })
            .into(),
        integration: integration(vm).into(),
        clock: rtc(details.rtc).into(),
        stopped: details.stopped.map(utc_time).unwrap_or_default().into(),
        ran_for: ran_for(details).unwrap_or_default().into(),
        memory_mib: i32::try_from(details.memory).unwrap_or(i32::MAX),
        machine_index: index_of(&MACHINES, &details.machine),
        display_index: index_of(&DISPLAYS, &details.display),
        network_index: details
            .network
            .map_or(-1, |model| index_of(&ADAPTERS, &model)),
        disks: model(disks.iter().map(|cells| row(cells)).collect()),
        kernel_image: kernel
            .map(|kernel| kernel.image.as_str())
            .unwrap_or_default()
            .into(),
        initrd: kernel
            .and_then(|kernel| kernel.initrd.as_deref())
            .unwrap_or_default()
            .into(),
        command_line: kernel
            .and_then(|kernel| kernel.command_line.as_deref())
            .unwrap_or_default()
            .into(),
        extra_args: details.extra_args.join(" ").into(),
    }
}

/// The Hardware tab's options, in the order it lists them.
const MACHINES: [Machine; 2] = [Machine::Pc, Machine::Q35];
const DISPLAYS: [Display; 4] = [
    Display::Std,
    Display::Cirrus,
    Display::Bochs,
    Display::VirtioGpu,
];
const ADAPTERS: [NicModel; 3] = [NicModel::Rtl8139, NicModel::Ne2kIsa, NicModel::E1000];

/// Where `value` is among `options`, or -1.
fn index_of<T: PartialEq>(options: &[T], value: &T) -> i32 {
    options
        .iter()
        .position(|option| option == value)
        .and_then(|index| i32::try_from(index).ok())
        .unwrap_or(-1)
}

fn machine(machine: Machine) -> &'static str {
    match machine {
        Machine::Pc => "PC, i440FX (pc), 32-bit",
        Machine::Q35 => "Q35 (q35), 64-bit",
    }
}

fn display(display: Display) -> &'static str {
    match display {
        Display::Std => "Standard VGA",
        Display::Cirrus => "Cirrus Logic GD5446",
        Display::Bochs => "Bochs display",
        Display::VirtioGpu => "virtio-gpu",
    }
}

fn nic(model: NicModel) -> &'static str {
    match model {
        NicModel::Rtl8139 => "Realtek RTL8139",
        NicModel::Ne2kIsa => "NE2000, ISA",
        NicModel::E1000 => "Intel PRO/1000",
    }
}

fn audio(model: AudioModel) -> &'static str {
    match model {
        AudioModel::Sb16 => "Sound Blaster 16",
        AudioModel::Ac97 => "Intel AC'97",
    }
}

fn rtc(rtc: Rtc) -> &'static str {
    match rtc {
        Rtc::Localtime => "Local time",
        Rtc::Utc => "UTC",
    }
}

/// Each disk's name, bus, size and path, for the Hardware tab.
fn disk_rows(details: &Details) -> Vec<[String; 4]> {
    details
        .disks
        .iter()
        .enumerate()
        .map(|(position, disk)| disk_row(details.machine, position, disk))
        .collect()
}

fn disk_row(machine: Machine, position: usize, disk: &Disk) -> [String; 4] {
    let name = Path::new(&disk.path).file_name().map_or_else(
        || disk.path.clone(),
        |name| name.to_string_lossy().into_owned(),
    );
    let size = disk.size.map(size).unwrap_or_default();
    [name, bus(machine, position, disk), size, disk.path.clone()]
}

/// Where QEMU puts the disk at `position`: IDE disks fill i440FX's two
/// channels, master then slave, and Q35's AHCI ports, one disk each.
fn bus(machine: Machine, position: usize, disk: &Disk) -> String {
    match (disk.interface, machine) {
        (environments::DiskInterface::Ide, Machine::Pc) => {
            format!("IDE {}:{}", position / 2, position % 2)
        }
        (environments::DiskInterface::Ide, Machine::Q35) => format!("SATA {position}"),
    }
}

/// Every disk's name, bus and size, for the Overview.
fn disk_summary(rows: &[[String; 4]]) -> String {
    if rows.is_empty() {
        return "None".to_owned();
    }
    rows.iter()
        .map(|[name, bus, size, _]| {
            [name, bus, size]
                .into_iter()
                .filter(|part| !part.is_empty())
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join(" · ")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// A size in bytes, in binary units, with a decimal below 10, rounded down.
fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "KiB", "MiB", "GiB", "TiB"];
    let (power, unit) = (0u32..)
        .zip(UNITS)
        .take_while(|(power, _)| *power == 0 || bytes >> (10 * power) > 0)
        .last()
        .unwrap_or((0, UNITS[0]));
    let tenths = (u128::from(bytes) * 10) >> (10 * power);
    if power == 0 || tenths >= 100 {
        format!("{} {unit}", tenths / 10)
    } else {
        format!("{}.{} {unit}", tenths / 10, tenths % 10)
    }
}

/// How long the last run lasted, if backplaned saw it start and stop. A
/// start after the last stop is of a run still going.
fn ran_for(details: &Details) -> Option<String> {
    let lasted = details.stopped?.duration_since(details.started?).ok()?;
    Some(duration(lasted))
}

fn duration(lasted: Duration) -> String {
    let minutes = lasted.as_secs() / 60;
    let (days, hours, minutes) = (minutes / 1440, minutes / 60 % 24, minutes % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => "Less than a minute".to_owned(),
        (0, 0, minutes) => format!("{minutes} min"),
        (0, hours, minutes) => format!("{hours} h {minutes} min"),
        (days, hours, _) => format!("{days} d {hours} h"),
    }
}

/// `time` as a UTC date and time. The management VM has no time zone.
fn utc_time(time: SystemTime) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let seconds = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let (year, month, day) = civil_date(seconds / 86_400);
    let minutes = seconds % 86_400 / 60;
    format!(
        "{day} {} {year}, {:02}:{:02} UTC",
        MONTHS[usize::try_from(month - 1).unwrap_or(0)],
        minutes / 60,
        minutes % 60
    )
}

/// The year, month and day `days` after 1970-01-01, by Howard Hinnant's
/// `civil_from_days`.
fn civil_date(days: u64) -> (u64, u64, u64) {
    let days = days + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// The agent inside the guest, or how one would reach Backplane.
fn integration(vm: &VmStatus) -> String {
    let link = |services| match services {
        GuestServices::Vsock => "vsock",
        GuestServices::Serial => "COM2",
    };
    match (&vm.guest, vm.details.guest_services) {
        (Some(guest), _) => {
            let state = if guest.responsive {
                "responsive"
            } else {
                "not responding"
            };
            format!("{} on {}, {state}", guest.agent, guest.os)
        }
        (None, None) => "None".to_owned(),
        (None, Some(services)) if vm.running => {
            format!("Waiting for the guest's agent, over {}", link(services))
        }
        (None, Some(services)) => format!("Guest services over {}", link(services)),
    }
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
    use std::time::{Duration, SystemTime};

    use backplane_protocol::control::{
        Class, GuestStatus, VmStatus,
        environments::{Details, Disk, DiskInterface, GuestServices, Machine},
    };

    use super::{
        Choices, choices, configuration, disk_rows, disk_summary, duration, environments,
        integration, ran_for, size, utc_time,
    };

    fn vm(id: &str, class: Class, running: bool, default: bool) -> VmStatus {
        VmStatus {
            id: id.to_owned(),
            name: id.to_uppercase(),
            class,
            running,
            default,
            details: Details::default(),
            guest: None,
        }
    }

    #[test]
    fn configurations_match_what_was_shown() {
        for machine in super::MACHINES {
            for display in super::DISPLAYS {
                for network in super::ADAPTERS.map(Some).into_iter().chain([None]) {
                    let status = VmStatus {
                        details: Details {
                            memory: 512,
                            machine,
                            display,
                            network,
                            autostart: true,
                            ..Details::default()
                        },
                        ..vm("xp", Class::Portable, false, false)
                    };
                    let shown = super::environment(&status);
                    let choices = Choices {
                        memory: shown.memory_mib.to_string(),
                        machine: shown.machine_index,
                        display: shown.display_index,
                        network: if shown.network_index < 0 {
                            3
                        } else {
                            shown.network_index
                        },
                        autostart: shown.autostart,
                    };
                    let read = configuration(&choices).expect("a configuration");
                    assert_eq!(
                        (read.memory, read.machine, read.display, read.network),
                        (512, machine, display, network)
                    );
                    assert!(read.autostart);
                }
            }
        }
    }

    #[test]
    fn typed_memory() {
        let cases = [
            ("512", Some(512)),
            (" 1024 ", Some(1024)),
            ("", None),
            ("512 MiB", None),
            ("-1", None),
            ("1.5", None),
        ];
        for (memory, expected) in cases {
            let choices = Choices {
                memory: memory.to_owned(),
                machine: 0,
                display: 0,
                network: 3,
                autostart: false,
            };
            let read = configuration(&choices).map(|read| read.memory);
            assert_eq!(read, expected, "{memory:?}");
        }
    }

    #[test]
    fn integrations() {
        let guest = |responsive| {
            Some(GuestStatus {
                agent: "Backplane Agent 0.1.0".to_owned(),
                os: "Linux 6.18.1".to_owned(),
                responsive,
            })
        };
        let cases = [
            (true, None, None, "None"),
            (false, None, None, "None"),
            (
                false,
                Some(GuestServices::Serial),
                None,
                "Guest services over COM2",
            ),
            (
                true,
                Some(GuestServices::Vsock),
                None,
                "Waiting for the guest's agent, over vsock",
            ),
            (
                true,
                Some(GuestServices::Vsock),
                guest(true),
                "Backplane Agent 0.1.0 on Linux 6.18.1, responsive",
            ),
            (
                true,
                Some(GuestServices::Serial),
                guest(false),
                "Backplane Agent 0.1.0 on Linux 6.18.1, not responding",
            ),
        ];
        for (running, guest_services, guest, expected) in cases {
            let status = VmStatus {
                details: Details {
                    guest_services,
                    ..Details::default()
                },
                guest,
                ..vm("xp", Class::Primary, running, false)
            };
            assert_eq!(integration(&status), expected, "{status:?}");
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

    #[test]
    fn choices_follow_the_environments() {
        let vms = [
            vm("xp", Class::Primary, true, true),
            vm("manager", Class::Management, true, false),
            vm("proxy", Class::Portable, false, false),
        ];
        let expected = [["XP", "Primary · Running"], ["PROXY", "Portable · Stopped"]]
            .map(|row| row.map(str::to_owned));
        assert_eq!(choices(&vms), expected);
        let names: Vec<String> = environments(&vms)
            .into_iter()
            .map(|environment| environment.name.to_string())
            .collect();
        assert_eq!(names, ["XP", "PROXY"]);
    }

    #[test]
    fn disks_by_machine() {
        let disk = |path: &str, size| Disk {
            path: path.to_owned(),
            interface: DiskInterface::Ide,
            size,
        };
        let disks = vec![
            disk("/vm/xp/disk.qcow2", Some(20 << 30)),
            disk("data.img", Some(512 << 20)),
            disk("/vm/xp/gone.qcow2", None),
        ];
        let cases = [
            (
                Machine::Pc,
                [
                    ["disk.qcow2", "IDE 0:0", "20 GiB", "/vm/xp/disk.qcow2"],
                    ["data.img", "IDE 0:1", "512 MiB", "data.img"],
                    ["gone.qcow2", "IDE 1:0", "", "/vm/xp/gone.qcow2"],
                ],
                "disk.qcow2 · IDE 0:0 · 20 GiB, data.img · IDE 0:1 · 512 MiB, gone.qcow2 · IDE 1:0",
            ),
            (
                Machine::Q35,
                [
                    ["disk.qcow2", "SATA 0", "20 GiB", "/vm/xp/disk.qcow2"],
                    ["data.img", "SATA 1", "512 MiB", "data.img"],
                    ["gone.qcow2", "SATA 2", "", "/vm/xp/gone.qcow2"],
                ],
                "disk.qcow2 · SATA 0 · 20 GiB, data.img · SATA 1 · 512 MiB, gone.qcow2 · SATA 2",
            ),
        ];
        for (machine, expected, summary) in cases {
            let details = Details {
                machine,
                disks: disks.clone(),
                ..Details::default()
            };
            let rows = disk_rows(&details);
            assert_eq!(
                rows,
                expected.map(|row| row.map(str::to_owned)),
                "{machine:?}"
            );
            assert_eq!(disk_summary(&rows), summary, "{machine:?}");
        }
        assert_eq!(disk_summary(&[]), "None");
    }

    #[test]
    fn sizes() {
        let cases = [
            (0, "0 bytes"),
            (1023, "1023 bytes"),
            (1024, "1.0 KiB"),
            (1536, "1.5 KiB"),
            (10 << 10, "10 KiB"),
            (348_454_912, "332 MiB"),
            (8_804_682_956, "8.1 GiB"),
            (20 << 30, "20 GiB"),
            (3 << 40, "3.0 TiB"),
            (u64::MAX, "16777215 TiB"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(size(bytes), expected, "{bytes}");
        }
    }

    #[test]
    fn durations() {
        let cases = [
            (0, "Less than a minute"),
            (59, "Less than a minute"),
            (60, "1 min"),
            (3599, "59 min"),
            (3600, "1 h 0 min"),
            (11_520, "3 h 12 min"),
            (90_000, "1 d 1 h"),
        ];
        for (seconds, expected) in cases {
            assert_eq!(
                duration(Duration::from_secs(seconds)),
                expected,
                "{seconds}"
            );
        }
    }

    #[test]
    fn last_runs() {
        let at = |seconds| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
        let cases = [
            (None, None, None),
            (at(1000), None, None),
            (None, at(1000), None),
            (at(1000), at(4600), Some("1 h 0 min")),
            (at(5000), at(4600), None),
        ];
        for (started, stopped, expected) in cases {
            let details = Details {
                started,
                stopped,
                ..Details::default()
            };
            assert_eq!(
                ran_for(&details).as_deref(),
                expected,
                "{started:?} {stopped:?}"
            );
        }
    }

    #[test]
    fn utc_times() {
        let cases = [
            (0, "1 Jan 1970, 00:00 UTC"),
            (951_782_400, "29 Feb 2000, 00:00 UTC"),
            (1_798_054_200, "23 Dec 2026, 19:30 UTC"),
            (4_107_542_399, "28 Feb 2100, 23:59 UTC"),
        ];
        for (seconds, expected) in cases {
            let time = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
            assert_eq!(utc_time(time), expected, "{seconds}");
        }
    }
}
