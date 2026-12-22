//! The System page and the top bar: the host's information, activity, storage and events.

mod activity;
mod clock;
mod format;

use std::{
    cell::Cell,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use backplane_protocol::{
    control::{
        Request,
        system::{
            self, Activity, Battery, BatteryStatus, Firmware, Information, Power, Storage,
            Virtualization,
        },
    },
    display::{Output, Volume},
};
use slint::{Color, ComponentHandle, Image, Model, ModelRc, VecModel};
use tracing::warn;

use super::Link;
use crate::{ActivityColors, Data, HostCommands, ListRow, Manager, Series};

thread_local! {
    /// The host's UTC offset, once it has sent it. Only the UI thread
    /// touches it.
    static UTC_OFFSET: Cell<Option<i32>> = const { Cell::new(None) };
}

/// A list row before it becomes a [`ListRow`]: its depth in the tree and
/// its cells.
type Row = (i32, Vec<String>);

pub(super) fn connect(manager: &Manager, link: &Link) {
    let commands = manager.global::<HostCommands>();
    let sender = |link: &Link| {
        let link = link.clone();
        move |request| link.send(Request::System(request))
    };
    let send = sender(link);
    commands.on_set_volume(move |volume| {
        send(system::Request::SetVolume {
            level: volume_level(volume),
        });
    });
    let send = sender(link);
    commands.on_set_muted(move |muted| send(system::Request::SetMute { muted }));
    let send = sender(link);
    commands.on_restart(move || send(system::Request::RestartHost));
    let send = sender(link);
    commands.on_shut_down(move || send(system::Request::ShutDownHost));
}

/// A volume from 0 to 1 in percent.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0..=100 first"
)]
fn volume_level(volume: f32) -> u8 {
    (volume * 100.0).round().clamp(0.0, 100.0) as u8
}

/// Empties what the page shows live, until `backplaned` sends it.
pub(super) fn clear(manager: &Manager) {
    let data = manager.global::<Data>();
    data.set_machine_model("".into());
    data.set_machine_info(model(Vec::new()));
    data.set_backplane_info(model(Vec::new()));
    data.set_display_summary("".into());
    data.set_screens(model(Vec::new()));
    data.set_cpu_meters(model(Vec::new()));
    data.set_memory_meters(model(Vec::new()));
    data.set_processes(model(Vec::new()));
    data.set_cpu_history(model(Vec::new()));
    data.set_memory_history(model(Vec::new()));
    data.set_history_legend(model(Vec::new()));
    data.set_memory_total("".into());
    data.set_memory_half("".into());
    data.set_storage_use(model(Vec::new()));
    data.set_storage_summary("".into());
    data.set_storage_free("".into());
    data.set_storage_items(model(Vec::new()));
    // backplaned keeps no event log yet.
    data.set_events(model(Vec::new()));
    data.set_event_log("".into());
    show_volume(manager, None);
    data.set_has_battery(false);
    data.set_battery(0.0);
    data.set_battery_status("".into());
    data.set_has_brightness(false);
    data.set_brightness(0.0);
    data.set_clock("".into());
    data.set_date_long("".into());
    data.set_month("".into());
    data.set_month_start(0);
    data.set_month_days(0);
    data.set_today(0);
}

pub(super) fn show(weak: &slint::Weak<Manager>, update: system::Update) {
    let shown = weak.upgrade_in_event_loop(move |manager| match update {
        system::Update::Information(information) => show_information(&manager, &information),
        system::Update::Activity(activity) => show_activity(&manager, &activity),
        system::Update::Storage(storage) => show_storage(&manager, &storage),
        system::Update::Power(power) => show_power(&manager, &power),
        system::Update::Clock(clock) => show_clock(&manager, clock.utc_offset),
        system::Update::Displays(outputs) => show_displays(&manager, &outputs),
        system::Update::Volume(volume) => show_volume(&manager, volume),
    });
    if let Err(error) = shown {
        warn!(%error, "failed to show the system's state");
    }
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "a stub until a request has a reply of its own"
)]
pub(super) fn replied(
    _weak: &slint::Weak<Manager>,
    _request: system::Request,
    reply: system::Reply,
) {
    match reply {}
}

/// What `request` asked for, after "Could not".
pub(super) fn describe(request: &system::Request) -> String {
    match request {
        system::Request::SetVolume { .. } => "change the volume",
        system::Request::SetMute { muted: true } => "mute the sound",
        system::Request::SetMute { muted: false } => "unmute the sound",
        system::Request::ShutDownHost => "shut down the computer",
        system::Request::RestartHost => "restart the computer",
    }
    .to_owned()
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn list_rows(rows: Vec<Row>) -> ModelRc<ListRow> {
    model(
        rows.into_iter()
            .map(|(depth, cells)| ListRow {
                icon: Image::default(),
                cells: model(cells.into_iter().map(Into::into).collect()),
                depth,
            })
            .collect(),
    )
}

fn show_information(manager: &Manager, information: &Information) {
    let data = manager.global::<Data>();
    data.set_machine_model(machine_model(information).into());
    data.set_machine_info(list_rows(machine_rows(information)));
    data.set_backplane_info(list_rows(backplane_rows(information)));
}

fn show_volume(manager: &Manager, volume: Option<Volume>) {
    let data = manager.global::<Data>();
    data.set_has_sound(volume.is_some());
    data.set_sound_note("".into());
    data.set_sound_output(sound_summary(volume).into());
    // The slider stops at 100%, though the host may amplify beyond it.
    let level = volume.map_or(0, |volume| volume.level.min(100));
    data.set_volume(f32::from(level) / 100.0);
    data.set_muted(volume.is_some_and(|volume| volume.muted));
}

fn sound_summary(volume: Option<Volume>) -> String {
    match volume {
        None => "No sound output".to_owned(),
        Some(Volume { muted: true, .. }) => "Muted".to_owned(),
        Some(Volume { level, .. }) => format!("Volume {level}%"),
    }
}

fn show_displays(manager: &Manager, outputs: &[Output]) {
    let data = manager.global::<Data>();
    data.set_display_summary(display_summary(outputs).into());
    data.set_screens(list_rows(screen_rows(outputs)));
}

/// The screen Backplane draws on, as the Display page's subtitle.
fn display_summary(outputs: &[Output]) -> String {
    outputs.iter().find(|output| output.in_use).map_or_else(
        || "No screen".to_owned(),
        |output| match output.current {
            Some(mode) => format!("{} · {}×{}", kind(output), mode.width, mode.height),
            None => kind(output).to_owned(),
        },
    )
}

fn kind(output: &Output) -> &'static str {
    if output.internal {
        "Built-in panel"
    } else {
        "External screen"
    }
}

/// A row per connector: its name, then what is on it.
fn screen_rows(outputs: &[Output]) -> Vec<Row> {
    outputs
        .iter()
        .map(|output| (0, vec![output.name.clone(), screen_description(output)]))
        .collect()
}

fn screen_description(output: &Output) -> String {
    if !output.connected {
        return "Nothing connected".to_owned();
    }
    let mode = output
        .current
        .or_else(|| output.modes.iter().find(|mode| mode.preferred).copied())
        .map(|mode| format!("{}×{} at {} Hz", mode.width, mode.height, mode.refresh));
    let size = output
        .size_mm
        .map(|(width, height)| format!("{width}×{height} mm"));
    let use_ = if output.in_use { "in use" } else { "not used" };
    [
        Some(kind(output).to_owned()),
        mode,
        size,
        Some(use_.to_owned()),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ")
}

fn machine_model(information: &Information) -> String {
    let machine = &information.machine;
    let name = [machine.vendor.as_str(), machine.model.as_str()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if name.is_empty() {
        "Unknown machine".to_owned()
    } else {
        name
    }
}

fn machine_rows(information: &Information) -> Vec<Row> {
    let machine = &information.machine;
    let firmware = match machine.firmware {
        Firmware::Uefi => "UEFI",
        Firmware::Bios => "BIOS",
    };
    let firmware = if machine.firmware_version.is_empty() {
        firmware.to_owned()
    } else {
        format!("{firmware}, {}", machine.firmware_version)
    };
    let kvm = match (machine.kvm, machine.virtualization) {
        (false, _) => "Not available".to_owned(),
        (true, None) => "Available".to_owned(),
        (true, Some(Virtualization::IntelVtx)) => "Available, Intel VT-x".to_owned(),
        (true, Some(Virtualization::AmdV)) => "Available, AMD-V".to_owned(),
    };
    let plural = |count: u32, unit: &str| {
        if count == 1 {
            format!("1 {unit}")
        } else {
            format!("{count} {unit}s")
        }
    };
    let processor = format!(
        "{}, {}, {}",
        machine.processor,
        plural(machine.cores, "core"),
        plural(machine.threads, "thread")
    );
    [
        ("Processor", processor),
        ("Memory", format::size(machine.memory)),
        ("Firmware", firmware),
        ("Host", format!("{}, Linux {}", machine.os, machine.kernel)),
        ("KVM", kvm),
        ("Up", format::duration(machine.uptime)),
    ]
    .into_iter()
    .map(|(label, value)| (0, vec![label.to_owned(), value]))
    .collect()
}

fn backplane_rows(information: &Information) -> Vec<Row> {
    let backplane = &information.backplane;
    [
        ("Version", backplane.version.clone()),
        ("Running for", format::duration(backplane.uptime)),
        (
            "Environments",
            format!(
                "{} defined, {} running",
                backplane.defined, backplane.running
            ),
        ),
    ]
    .into_iter()
    .map(|(label, value)| (0, vec![label.to_owned(), value]))
    .collect()
}

fn show_activity(manager: &Manager, activity: &Activity) {
    let colors: Vec<Color> = manager
        .global::<ActivityColors>()
        .get_lines()
        .iter()
        .collect();
    let data = manager.global::<Data>();
    data.set_cpu_meters(model(activity::cpu_meters(activity)));
    data.set_memory_meters(model(activity::memory_meters(activity)));
    data.set_processes(model(activity::processes(&activity.groups)));
    data.set_cpu_history(model(activity::cpu_lines(
        &activity.groups,
        activity.processors.len(),
        &colors,
    )));
    data.set_memory_history(model(activity::memory_lines(
        &activity.groups,
        activity.memory_total,
        &colors,
    )));
    data.set_history_legend(model(activity::legend(&activity.groups, &colors)));
    data.set_memory_total(format::short_size(activity.memory_total).into());
    data.set_memory_half(format::short_size(activity.memory_total / 2).into());
}

fn show_storage(manager: &Manager, storage: &Storage) {
    let colors: Vec<Color> = manager
        .global::<ActivityColors>()
        .get_lines()
        .iter()
        .collect();
    let data = manager.global::<Data>();
    let environments = environments_size(storage);
    #[allow(clippy::cast_precision_loss, reason = "a share")]
    let share = |bytes: u64| bytes as f32 / storage.total.max(1) as f32;
    let color = |index: usize| colors.get(index).copied().unwrap_or_default();
    data.set_storage_use(model(vec![
        Series {
            label: "Environments".into(),
            color: color(0),
            share: share(environments),
        },
        Series {
            label: "Everything else".into(),
            color: color(3),
            share: share(storage.used.saturating_sub(environments)),
        },
    ]));
    data.set_storage_summary(format!("System volume · {}", format::size(storage.total)).into());
    data.set_storage_free(format!("{} free", format::size(storage.available)).into());
    data.set_storage_items(list_rows(storage_rows(storage)));
}

fn environments_size(storage: &Storage) -> u64 {
    storage
        .vms
        .iter()
        .flat_map(|vm| &vm.disks)
        .filter_map(|disk| disk.size)
        .sum()
}

/// Each environment with its total, then its disks beneath.
fn storage_rows(storage: &Storage) -> Vec<Row> {
    storage
        .vms
        .iter()
        .flat_map(|vm| {
            let total: u64 = vm.disks.iter().filter_map(|disk| disk.size).sum();
            let note = match vm.disks.len() {
                0 => "No disks".to_owned(),
                1 => "1 disk".to_owned(),
                count => format!("{count} disks"),
            };
            let disks = vm.disks.iter().map(|disk| {
                let size = disk.size.map_or_else(|| "Missing".to_owned(), format::size);
                (1, vec![disk.name.clone(), size, String::new()])
            });
            std::iter::once((0, vec![vm.name.clone(), format::size(total), note])).chain(disks)
        })
        .collect()
}

fn show_power(manager: &Manager, power: &Power) {
    let data = manager.global::<Data>();
    data.set_has_battery(power.battery.is_some());
    data.set_battery(power.battery.as_ref().map_or(0.0, |battery| battery.charge));
    data.set_battery_status(
        power
            .battery
            .as_ref()
            .map(battery_status)
            .unwrap_or_default()
            .into(),
    );
    data.set_has_brightness(power.brightness.is_some());
    data.set_brightness(power.brightness.unwrap_or(0.0));
}

fn battery_status(battery: &Battery) -> String {
    let remaining = battery.remaining.map(format::duration);
    match (battery.status, remaining) {
        (BatteryStatus::Charging, Some(remaining)) => format!("Charging, full in {remaining}"),
        (BatteryStatus::Charging, None) => "Charging".to_owned(),
        (BatteryStatus::Discharging, Some(remaining)) => format!("On battery, {remaining} left"),
        (BatteryStatus::Discharging, None) => "On battery".to_owned(),
        (BatteryStatus::Full, _) => "Fully charged".to_owned(),
        (BatteryStatus::NotCharging, _) => "Plugged in, not charging".to_owned(),
        (BatteryStatus::Unknown, _) => "Status unknown".to_owned(),
    }
}

/// Shows the clock in the host's time zone, and keeps it up to date from
/// the first offset on.
fn show_clock(manager: &Manager, utc_offset: i32) {
    let first = UTC_OFFSET.replace(Some(utc_offset)).is_none();
    refresh_clock(manager);
    if first {
        schedule_clock(manager.as_weak());
    }
}

fn unix_now() -> Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

fn refresh_clock(manager: &Manager) {
    let Some(utc_offset) = UTC_OFFSET.get() else {
        return;
    };
    let unix = i64::try_from(unix_now().as_secs()).unwrap_or(i64::MAX);
    let shown = clock::shown(clock::local_time(unix, utc_offset));
    let data = manager.global::<Data>();
    data.set_clock(shown.clock.into());
    data.set_date_long(shown.date_long.into());
    data.set_month(shown.month.into());
    data.set_month_start(shown.month_start);
    data.set_month_days(shown.month_days);
    data.set_today(shown.today);
}

/// Refreshes the clock at the start of each minute.
fn schedule_clock(weak: slint::Weak<Manager>) {
    let into_minute = u64::try_from(unix_now().as_millis() % 60_000).unwrap_or(0);
    let wait = Duration::from_millis(60_000 - into_minute);
    slint::Timer::single_shot(wait, move || {
        let Some(manager) = weak.upgrade() else {
            return;
        };
        refresh_clock(&manager);
        schedule_clock(weak);
    });
}

#[cfg(test)]
mod tests {
    use backplane_protocol::control::system::{
        Backplane, Battery, BatteryStatus, DiskFile, Firmware, Information, Machine, Storage,
        Virtualization, VmStorage,
    };

    use backplane_protocol::display::{Mode, Output};

    use super::{
        Row, backplane_rows, battery_status, display_summary, machine_model, machine_rows,
        screen_rows, storage_rows,
    };

    fn mode(width: u16, height: u16, preferred: bool) -> Mode {
        Mode {
            width,
            height,
            refresh: 60,
            preferred,
        }
    }

    fn panel() -> Output {
        Output {
            name: "eDP-1".to_owned(),
            internal: true,
            connected: true,
            in_use: true,
            size_mm: Some((309, 174)),
            modes: vec![mode(1366, 768, true), mode(1024, 768, false)],
            current: Some(mode(1366, 768, true)),
        }
    }

    fn port(name: &str, connected: bool) -> Output {
        Output {
            name: name.to_owned(),
            internal: false,
            connected,
            in_use: false,
            size_mm: None,
            modes: if connected {
                vec![mode(1280, 1024, false), mode(1920, 1080, true)]
            } else {
                Vec::new()
            },
            current: None,
        }
    }

    #[test]
    fn displays() {
        let outputs = [panel(), port("HDMI-A-1", true), port("DP-1", false)];
        assert_eq!(display_summary(&outputs), "Built-in panel · 1366×768");
        assert_eq!(display_summary(&outputs[1..]), "No screen");
        let rows: Vec<Row> = vec![
            (
                0,
                vec![
                    "eDP-1".into(),
                    "Built-in panel, 1366×768 at 60 Hz, 309×174 mm, in use".into(),
                ],
            ),
            (
                0,
                vec![
                    "HDMI-A-1".into(),
                    "External screen, 1920×1080 at 60 Hz, not used".into(),
                ],
            ),
            (0, vec!["DP-1".into(), "Nothing connected".into()]),
        ];
        assert_eq!(screen_rows(&outputs), rows);
    }

    fn information(vendor: &str, model: &str) -> Information {
        Information {
            machine: Machine {
                vendor: vendor.to_owned(),
                model: model.to_owned(),
                processor: "Intel Core i5-7300U".to_owned(),
                cores: 2,
                threads: 4,
                memory: 16 * 1024 * 1024 * 1024,
                firmware: Firmware::Uefi,
                firmware_version: "N24ET81W (1.56 )".to_owned(),
                os: "NixOS 26.11 (Zebra)".to_owned(),
                kernel: "7.3.9".to_owned(),
                kvm: true,
                virtualization: Some(Virtualization::IntelVtx),
                uptime: 11_520,
            },
            backplane: Backplane {
                version: "0.1.0".to_owned(),
                uptime: 60,
                defined: 2,
                running: 1,
            },
        }
    }

    fn row(depth: i32, cells: &[&str]) -> Row {
        (depth, cells.iter().map(|&cell| cell.to_owned()).collect())
    }

    #[test]
    fn names_the_machine() {
        let cases = [
            (("Lenovo", "ThinkPad T480"), "Lenovo ThinkPad T480"),
            (("", "ThinkPad T480"), "ThinkPad T480"),
            (("", ""), "Unknown machine"),
        ];
        for ((vendor, model), expected) in cases {
            assert_eq!(machine_model(&information(vendor, model)), expected);
        }
    }

    #[test]
    fn lists_the_information() {
        let information = information("Lenovo", "ThinkPad T480");
        assert_eq!(
            machine_rows(&information),
            vec![
                row(0, &["Processor", "Intel Core i5-7300U, 2 cores, 4 threads"]),
                row(0, &["Memory", "16 GiB"]),
                row(0, &["Firmware", "UEFI, N24ET81W (1.56 )"]),
                row(0, &["Host", "NixOS 26.11 (Zebra), Linux 7.3.9"]),
                row(0, &["KVM", "Available, Intel VT-x"]),
                row(0, &["Up", "3 hours 12 minutes"]),
            ]
        );
        assert_eq!(
            backplane_rows(&information),
            vec![
                row(0, &["Version", "0.1.0"]),
                row(0, &["Running for", "1 minute"]),
                row(0, &["Environments", "2 defined, 1 running"]),
            ]
        );
    }

    #[test]
    fn lists_each_environments_disks() {
        let gib = 1024 * 1024 * 1024;
        let disk = |name: &str, size| DiskFile {
            name: name.to_owned(),
            size,
        };
        let storage = Storage {
            total: 512 * gib,
            used: 100 * gib,
            available: 412 * gib,
            vms: vec![
                VmStorage {
                    name: "Windows XP".to_owned(),
                    disks: vec![disk("xp.qcow2", Some(4 * gib)), disk("data.qcow2", None)],
                },
                VmStorage {
                    name: "Blank".to_owned(),
                    disks: vec![],
                },
            ],
        };
        assert_eq!(
            storage_rows(&storage),
            vec![
                row(0, &["Windows XP", "4 GiB", "2 disks"]),
                row(1, &["xp.qcow2", "4 GiB", ""]),
                row(1, &["data.qcow2", "Missing", ""]),
                row(0, &["Blank", "0 bytes", "No disks"]),
            ]
        );
    }

    #[test]
    fn describes_the_battery() {
        let battery = |status, remaining| Battery {
            charge: 0.5,
            status,
            remaining,
        };
        let cases = [
            (
                battery(BatteryStatus::Charging, Some(2400)),
                "Charging, full in 40 minutes",
            ),
            (battery(BatteryStatus::Charging, None), "Charging"),
            (
                battery(BatteryStatus::Discharging, Some(7800)),
                "On battery, 2 hours 10 minutes left",
            ),
            (battery(BatteryStatus::Discharging, None), "On battery"),
            (battery(BatteryStatus::Full, None), "Fully charged"),
            (
                battery(BatteryStatus::NotCharging, None),
                "Plugged in, not charging",
            ),
        ];
        for (battery, expected) in cases {
            assert_eq!(battery_status(&battery), expected);
        }
    }
}
