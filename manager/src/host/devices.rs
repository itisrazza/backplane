//! The Devices page: the host's devices, where each is in use, and the rules for them.

use backplane_protocol::control::{
    Assignment, Request, UsbEntry, UsbKind,
    devices::{self, BuiltIn, Disk, DiskBus, Graphics, Input, InputBus, Rules, Sound},
};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString, VecModel};
use tracing::warn;

use super::Link;
use crate::{Data, Device, DeviceCommands, Icons, ListRow, Manager, Navigation};

/// The Navigation section of the assignment rules.
const RULES_SECTION: i32 = 1;
/// The Navigation sections of the USB devices, by index.
const USB_SECTIONS: i32 = 100;

/// Wires the page's callbacks to send their requests on `link`.
pub(super) fn connect(manager: &Manager, link: &Link) {
    let commands = manager.global::<DeviceCommands>();

    let weak = manager.as_weak();
    let sender = link.clone();
    commands.on_redirect(move |row| {
        let Some(manager) = weak.upgrade() else {
            return;
        };
        let device = manager
            .global::<DeviceCommands>()
            .get_redirecting()
            .to_string();
        let environment = usize::try_from(row)
            .ok()
            .and_then(|row| manager.global::<Data>().get_environments().row_data(row));
        let Some(environment) = environment else {
            warn!(row, device, "no environment at the picked row");
            return;
        };
        sender.send(Request::Redirect {
            device,
            vm: environment.id.to_string(),
        });
    });

    let sender = link.clone();
    commands.on_set_kept(move |id, kept| match id.parse() {
        Ok(id) => sender.send(Request::Devices(devices::Request::SetKept { id, kept })),
        Err(error) => warn!(%error, "not changing whether the host keeps a device"),
    });

    let sender = link.clone();
    commands.on_return_device(move |port| {
        sender.send(Request::Return {
            device: port.to_string(),
        });
    });
}

/// Empties what the page shows live, until `backplaned` sends it. Bluetooth
/// needs `BlueZ`, which `backplaned` does not talk to yet, so it stays empty.
pub(super) fn clear(manager: &Manager) {
    let data = manager.global::<Data>();
    data.set_usb_devices(model(Vec::new()));
    data.set_bluetooth_devices(model(Vec::new()));
    data.set_nearby_bluetooth(model(Vec::new()));
    data.set_built_in_devices(model(Vec::new()));
    data.set_device_rules(model(Vec::new()));
    manager
        .global::<Navigation>()
        .set_devices_section(RULES_SECTION);
}

pub(super) fn show(weak: &slint::Weak<Manager>, update: devices::Update) {
    let shown = weak.upgrade_in_event_loop(move |manager| {
        let data = manager.global::<Data>();
        match update {
            devices::Update::BuiltIn(built_in) => {
                let icons = manager.global::<Icons>();
                let icons = BuiltInIcons {
                    disk: icons.get_device_hdd(),
                    keyboard: icons.get_keyboard(),
                    touchpad: icons.get_mouse(),
                    graphics: icons.get_gpu_card(),
                    sound: icons.get_speaker(),
                };
                data.set_built_in_devices(model(built_in_devices(&built_in, icons)));
            }
            devices::Update::Rules(rules) => data.set_device_rules(list(rule_rows(&rules))),
        }
    });
    if let Err(error) = shown {
        warn!(%error, "failed to show the devices");
    }
}

/// Shows the host's USB devices and where each one is.
pub(super) fn show_usb(weak: &slint::Weak<Manager>, devices: Vec<UsbEntry>) {
    let shown = weak.upgrade_in_event_loop(move |manager| {
        let data = manager.global::<Data>();
        let icons = manager.global::<Icons>();
        let environments = data.get_environments();
        let vm_name = |id: &str| {
            environments
                .iter()
                .find(|environment| environment.id == id)
                .map_or_else(|| id.to_owned(), |environment| environment.name.to_string())
        };
        let rows: Vec<Device> = devices
            .iter()
            .map(|entry| {
                let icon = match entry.kind {
                    UsbKind::RootHub | UsbKind::Hub => icons.get_usb_symbol(),
                    UsbKind::Input => icons.get_keyboard(),
                    UsbKind::Other => icons.get_usb_plug(),
                };
                usb_device(entry, entry.owner.as_deref().map(vm_name), icon)
            })
            .collect();
        let count = i32::try_from(rows.len()).unwrap_or(i32::MAX);
        data.set_usb_devices(model(rows));

        let navigation = manager.global::<Navigation>();
        let section = navigation.get_devices_section();
        if (USB_SECTIONS + count..USB_SECTIONS + 100).contains(&section) {
            navigation.set_devices_section(RULES_SECTION);
        }
    });
    if let Err(error) = shown {
        warn!(%error, "failed to show the USB devices");
    }
}

#[allow(
    clippy::needless_pass_by_value,
    reason = "the page has no requests of its own; USB's are the control API's"
)]
pub(super) fn replied(
    _weak: &slint::Weak<Manager>,
    _request: devices::Request,
    reply: devices::Reply,
) {
    match reply {}
}

/// What `request` asked for, after "Could not".
pub(super) fn describe(request: &devices::Request) -> String {
    let devices::Request::SetKept { id, kept } = request;
    if *kept {
        format!("keep {id} on the host")
    } else {
        format!("stop keeping {id} on the host")
    }
}

/// A USB device as the page shows it, given the name of the VM it is meant
/// to be in, if any.
fn usb_device(entry: &UsbEntry, owner: Option<String>, icon: Image) -> Device {
    let id = entry.id.to_string();
    let (status, status_note) = usb_status(entry, owner);
    let rule = match entry.assignment {
        Assignment::Redirected => format!(
            "Redirected by hand; otherwise {}",
            assignment_label(entry.rule).to_lowercase()
        ),
        assignment => assignment_label(assignment).to_owned(),
    };
    Device {
        icon,
        name: entry
            .name
            .clone()
            .unwrap_or_else(|| format!("USB device {id}"))
            .into(),
        subtitle: format!("{id} · port {}", entry.device).into(),
        status: status.into(),
        status_note: status_note.into(),
        first_title: "Device".into(),
        first: list(vec![
            vec![
                "Product".to_owned(),
                entry.name.clone().unwrap_or_else(|| "Unknown".to_owned()),
            ],
            vec!["ID".to_owned(), id],
            vec!["Port".to_owned(), entry.device.clone()],
            vec!["Rule".to_owned(), rule],
        ]),
        port: entry.device.as_str().into(),
        can_redirect: entry.kind != UsbKind::RootHub,
        id: entry.id.to_string().into(),
        kept: entry.rule == Assignment::Kept,
        can_keep: entry.kind == UsbKind::Other,
        redirected: entry.assignment == Assignment::Redirected && entry.through_hub.is_none(),
        through_hub: entry.through_hub.clone().unwrap_or_default().into(),
        home: home(entry.rule).into(),
        warning: redirect_warning(entry).into(),
        ..Device::default()
    }
}

/// Where a USB device is in use, and why.
fn usb_status(entry: &UsbEntry, owner: Option<String>) -> (String, String) {
    let kept = "Kept by the host".to_owned();
    let note = str::to_owned;
    match (entry.kind, entry.assignment, owner, entry.attached) {
        (UsbKind::RootHub, ..) => (
            kept,
            note(
                "Part of the host's USB controller. Redirect the devices plugged into it one by one.",
            ),
        ),
        (UsbKind::Hub, Assignment::Redirected, Some(vm), _) => (
            format!("Redirected to {vm}"),
            format!("Everything plugged into it goes to {vm}, including devices plugged in later."),
        ),
        (UsbKind::Hub, ..) => (
            kept,
            note(
                "Hubs stay on the host. Redirect it to send everything plugged into it to an environment.",
            ),
        ),
        (_, Assignment::Input, ..) => (
            kept,
            note(
                "Keyboards and mice stay on the host, which passes their input to the environment on screen. Redirect it to give it to one environment alone.",
            ),
        ),
        (_, Assignment::Kept, ..) => (kept, note("The host settings keep it, under [usb] keep.")),
        (_, Assignment::Hub, ..) => (kept, note("Hubs stay on the host.")),
        (_, Assignment::Primary, None, _) => (
            "Not in use".to_owned(),
            note("It goes to the primary environment when one is running."),
        ),
        (_, Assignment::Redirected, None, _) => (
            "Not in use".to_owned(),
            note("It goes to the environment it was redirected to when that is running."),
        ),
        (_, _, Some(vm), false) => (
            format!("Could not be given to {vm}"),
            note("Passing it through failed. Backplane's log says why."),
        ),
        (_, Assignment::Primary, Some(vm), true) => (
            format!("In use by {vm}"),
            note("Given to the running primary environment."),
        ),
        (_, Assignment::Redirected, Some(vm), true) => match &entry.through_hub {
            Some(hub) => (
                format!("In use by {vm}"),
                format!("It goes with the hub at port {hub}, which is redirected to {vm}."),
            ),
            None => (format!("In use by {vm}"), note("Redirected to it by hand.")),
        },
    }
}

fn assignment_label(assignment: Assignment) -> &'static str {
    match assignment {
        Assignment::Hub => "Hub, kept by the host",
        Assignment::Input => "Keyboard or mouse, kept by the host",
        Assignment::Kept => "Kept by the host settings",
        Assignment::Primary => "Primary environment",
        Assignment::Redirected => "Redirected by hand",
    }
}

/// Where a device the rules put at `rule` goes when it is returned.
fn home(rule: Assignment) -> &'static str {
    match rule {
        Assignment::Primary => "Goes to the running primary environment",
        Assignment::Hub | Assignment::Input | Assignment::Kept | Assignment::Redirected => {
            "Kept by the host"
        }
    }
}

/// What redirecting the device costs, for the environment picker and the
/// Assignment tab. Any device may lack a driver in an older guest.
fn redirect_warning(entry: &UsbEntry) -> String {
    let what = match entry.kind {
        UsbKind::RootHub => return String::new(),
        UsbKind::Hub => Some(
            "Everything plugged into it goes too, keyboards and mice included, and anything plugged in later.",
        ),
        UsbKind::Input => Some(
            "While an environment has it, the host cannot read it: it no longer works in Backplane's menus or in other environments.",
        ),
        UsbKind::Other => (entry.rule == Assignment::Kept)
            .then_some("The host settings keep it on the host, which may need it."),
    };
    let speed = entry.super_speed.then_some(
        "It is a USB 3 device, and environments get USB 2 ports: it runs slower, and some USB 3 devices do not work at all.",
    );
    let driver = "The environment needs its own driver for it, which older systems may not have.";
    what.into_iter()
        .chain(speed)
        .chain(std::iter::once(driver))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The rules as the page lists them: ID, device, rule. Hubs, keyboards and
/// mice stay on the host whatever the settings say, and what the settings do
/// not keep goes to the primary environment.
fn rule_rows(rules: &Rules) -> Vec<Vec<String>> {
    let kept = "Kept by the host";
    let row = |id: &str, device: &str, rule: &str| {
        vec![id.to_owned(), device.to_owned(), rule.to_owned()]
    };
    std::iter::once(row("Any", "Hubs", kept))
        .chain(std::iter::once(row("Any", "Keyboards and mice", kept)))
        .chain(rules.keep.iter().map(|device| {
            row(
                &device.id.to_string(),
                device.name.as_deref().unwrap_or("Not plugged in"),
                kept,
            )
        }))
        .chain(std::iter::once(row(
            "Any",
            "Everything else",
            "Primary environment",
        )))
        .collect()
}

struct BuiltInIcons {
    disk: Image,
    keyboard: Image,
    touchpad: Image,
    graphics: Image,
    sound: Image,
}

/// The built-in devices in the order the page expects: the internal disk,
/// keyboard, touchpad, graphics and sound, each there even if not found.
fn built_in_devices(built_in: &BuiltIn, icons: BuiltInIcons) -> Vec<Device> {
    let input_note = "The host reads every input device and passes key presses on. They cannot be given to an environment.";
    let named = |icon: Image, name: &str, device: Device| Device {
        icon,
        name: name.into(),
        ..device
    };
    vec![
        named(
            icons.disk,
            "Internal disk",
            built_in.disk.as_ref().map_or_else(not_found, disk),
        ),
        named(
            icons.keyboard,
            "Keyboard",
            built_in
                .keyboard
                .as_ref()
                .map_or_else(not_found, |keyboard| input(keyboard, input_note)),
        ),
        named(
            icons.touchpad,
            "Touchpad",
            built_in
                .touchpad
                .as_ref()
                .map_or_else(not_found, |touchpad| input(touchpad, input_note)),
        ),
        named(
            icons.graphics,
            "Graphics",
            built_in.graphics.as_ref().map_or_else(not_found, graphics),
        ),
        named(
            icons.sound,
            "Sound",
            built_in.sound.as_ref().map_or_else(not_found, sound),
        ),
    ]
}

fn not_found() -> Device {
    Device {
        subtitle: "Not found".into(),
        first_title: "Device".into(),
        note: "Backplane could not find it on the host.".into(),
        ..Device::default()
    }
}

fn disk(disk: &Disk) -> Device {
    let bus = match disk.bus {
        DiskBus::Nvme => "NVMe",
        DiskBus::Sata => "SATA",
        DiskBus::Mmc => "eMMC",
        DiskBus::Virtio => "Virtio",
        DiskBus::Other => "Other",
    };
    let model = disk.model.clone().unwrap_or_else(|| disk.device.clone());
    Device {
        subtitle: format!("{model} · {bus}").into(),
        first_title: "Device".into(),
        first: list(vec![
            vec!["Model".to_owned(), model],
            vec!["Size".to_owned(), size(disk.bytes)],
            vec!["Bus".to_owned(), bus.to_owned()],
            vec!["Name".to_owned(), disk.device.clone()],
        ]),
        note:
            "The host keeps the internal disk. Environments get virtual disks on its system volume."
                .into(),
        ..Device::default()
    }
}

fn input(input: &Input, note: &str) -> Device {
    let bus = match input.bus {
        InputBus::Ps2 => "PS/2".to_owned(),
        InputBus::I2c => "I²C".to_owned(),
        InputBus::Rmi => "Synaptics RMI4".to_owned(),
        InputBus::Usb => "USB".to_owned(),
        InputBus::Bluetooth => "Bluetooth".to_owned(),
        InputBus::Other(bus) => format!("bus {bus:#04x}"),
    };
    Device {
        subtitle: format!("Built-in · {bus}").into(),
        first_title: "Device".into(),
        first: list(vec![
            vec!["Name".to_owned(), input.name.clone()],
            vec!["Connection".to_owned(), format!("Internal ({bus})")],
        ]),
        note: note.into(),
        ..Device::default()
    }
}

fn graphics(graphics: &Graphics) -> Device {
    let id = graphics
        .id
        .map(|id| format!("{:04x}:{:04x}", id.vendor, id.device));
    let name = graphics
        .name
        .clone()
        .or_else(|| id.clone().map(|id| format!("PCI device {id}")))
        .unwrap_or_else(|| "Unknown adapter".to_owned());
    let driver = graphics.driver.clone().unwrap_or_else(|| "None".to_owned());
    let outputs = graphics
        .outputs
        .iter()
        .map(|output| output.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let displays: Vec<Vec<String>> = graphics
        .outputs
        .iter()
        .filter(|output| output.connected)
        .map(|output| {
            vec![
                output.name.clone(),
                output
                    .mode
                    .clone()
                    .unwrap_or_else(|| "Connected".to_owned()),
            ]
        })
        .collect();
    let first = [
        Some(vec!["Name".to_owned(), name.clone()]),
        Some(vec!["Driver".to_owned(), driver.clone()]),
        id.map(|id| vec!["PCI ID".to_owned(), id]),
        (!outputs.is_empty()).then(|| vec!["Outputs".to_owned(), outputs]),
    ];
    Device {
        subtitle: format!("{name} · {driver}").into(),
        first_title: "Adapter".into(),
        first: list(first.into_iter().flatten().collect()),
        second_title: if displays.is_empty() {
            SharedString::new()
        } else {
            "Connected displays".into()
        },
        second: list(displays),
        note: "The host draws the screen. Environments get an emulated adapter, set on their Hardware tab.".into(),
        ..Device::default()
    }
}

fn sound(sound: &Sound) -> Device {
    let driver = sound.driver.clone().unwrap_or_else(|| "None".to_owned());
    let first = [
        Some(vec!["Card".to_owned(), sound.name.clone()]),
        Some(vec!["Driver".to_owned(), driver.clone()]),
        (!sound.codecs.is_empty()).then(|| vec!["Codecs".to_owned(), sound.codecs.join(", ")]),
    ];
    Device {
        subtitle: format!("{} · {driver}", sound.name).into(),
        first_title: "Device".into(),
        first: list(first.into_iter().flatten().collect()),
        note: "The host mixes every environment's sound. Set each one's card on its Hardware tab."
            .into(),
        ..Device::default()
    }
}

/// A size in bytes as disk makers give it, in powers of 1000.
fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["bytes", "kB", "MB", "GB", "TB"];
    let (power, unit) = UNITS
        .iter()
        .enumerate()
        .rev()
        .find(|(power, _)| bytes >= 1000_u64.pow(u32::try_from(*power).unwrap_or(0)))
        .unwrap_or((0, &"bytes"));
    let scale = 1000_u128.pow(u32::try_from(power).unwrap_or(0));
    let tenths = u128::from(bytes) * 10 / scale;
    if power == 0 || tenths >= 100 {
        format!("{} {unit}", (tenths + 5) / 10)
    } else {
        format!("{}.{} {unit}", tenths / 10, tenths % 10)
    }
}

fn list(rows: Vec<Vec<String>>) -> ModelRc<ListRow> {
    model(
        rows.into_iter()
            .map(|row| ListRow {
                icon: Image::default(),
                cells: model(row.into_iter().map(SharedString::from).collect()),
                depth: 0,
            })
            .collect(),
    )
}

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

#[cfg(test)]
mod tests {
    use backplane_protocol::control::{
        Assignment, UsbEntry, UsbId,
        devices::{BuiltIn, Graphics, KeptDevice, Output, PciId, Rules},
    };
    use slint::{Image, Model};

    use super::*;

    const ID: UsbId = UsbId {
        vendor: 0x0781,
        product: 0x5567,
    };

    fn entry(assignment: Assignment, owner: Option<&str>, attached: bool) -> UsbEntry {
        let kind = match assignment {
            Assignment::Hub => UsbKind::Hub,
            Assignment::Input => UsbKind::Input,
            Assignment::Kept | Assignment::Primary | Assignment::Redirected => UsbKind::Other,
        };
        UsbEntry {
            device: "1-8".to_owned(),
            id: ID,
            name: Some("Cruzer Blade".to_owned()),
            kind,
            assignment,
            rule: if assignment == Assignment::Redirected {
                Assignment::Primary
            } else {
                assignment
            },
            through_hub: None,
            owner: owner.map(str::to_owned),
            attached,
            super_speed: false,
        }
    }

    fn cells(rows: &ModelRc<ListRow>) -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.cells.iter().map(|cell| cell.to_string()).collect())
            .collect()
    }

    #[test]
    fn usb_statuses() {
        let cases = [
            (
                Assignment::Hub,
                None,
                false,
                "Kept by the host",
                true,
                false,
            ),
            (
                Assignment::Input,
                None,
                false,
                "Kept by the host",
                true,
                false,
            ),
            (
                Assignment::Kept,
                None,
                false,
                "Kept by the host",
                true,
                false,
            ),
            (Assignment::Primary, None, false, "Not in use", true, false),
            (
                Assignment::Primary,
                Some("Windows XP"),
                true,
                "In use by Windows XP",
                true,
                false,
            ),
            (
                Assignment::Primary,
                Some("Windows XP"),
                false,
                "Could not be given to Windows XP",
                true,
                false,
            ),
            (
                Assignment::Redirected,
                Some("Proxy VM"),
                true,
                "In use by Proxy VM",
                true,
                true,
            ),
        ];
        for (assignment, owner, attached, status, can_redirect, redirected) in cases {
            let device = usb_device(
                &entry(assignment, owner, attached),
                owner.map(str::to_owned),
                Image::default(),
            );
            assert_eq!(device.status, status, "{assignment:?}");
            assert_eq!(device.can_redirect, can_redirect, "{assignment:?}");
            assert_eq!(device.redirected, redirected, "{assignment:?}");
            assert_eq!(device.port, "1-8");
        }
    }

    #[test]
    fn hubs_and_the_devices_behind_them() {
        let hub = |kind, assignment, owner: Option<&str>| UsbEntry {
            kind,
            rule: Assignment::Hub,
            ..entry(assignment, owner, owner.is_some())
        };
        let behind = UsbEntry {
            device: "1-2.3".to_owned(),
            through_hub: Some("1-2".to_owned()),
            ..entry(Assignment::Redirected, Some("blank"), true)
        };
        let cases = [
            (
                "a root hub cannot be redirected",
                hub(UsbKind::RootHub, Assignment::Hub, None),
                "Kept by the host",
                false,
                false,
            ),
            (
                "a hub can be",
                hub(UsbKind::Hub, Assignment::Hub, None),
                "Kept by the host",
                true,
                false,
            ),
            (
                "a redirected hub says where its devices go",
                hub(UsbKind::Hub, Assignment::Redirected, Some("Blank")),
                "Redirected to Blank",
                true,
                true,
            ),
            (
                "a device behind it is not redirected itself",
                behind,
                "In use by Blank",
                true,
                false,
            ),
        ];
        for (name, entry, status, can_redirect, redirected) in cases {
            let device = usb_device(
                &entry,
                entry.owner.as_ref().map(|_| "Blank".to_owned()),
                Image::default(),
            );
            assert_eq!(device.status, status, "{name}");
            assert_eq!(device.can_redirect, can_redirect, "{name}");
            assert_eq!(device.redirected, redirected, "{name}");
        }
    }

    #[test]
    fn redirect_warnings() {
        let driver =
            "The environment needs its own driver for it, which older systems may not have.";
        let cases = [
            (
                "a plain device needs a driver",
                UsbKind::Other,
                Assignment::Primary,
                false,
                vec![driver],
            ),
            (
                "a kept device may be needed by the host",
                UsbKind::Other,
                Assignment::Kept,
                false,
                vec!["The host settings keep it on the host", driver],
            ),
            (
                "input stops working on the host",
                UsbKind::Input,
                Assignment::Input,
                false,
                vec!["the host cannot read it", driver],
            ),
            (
                "a hub takes everything behind it",
                UsbKind::Hub,
                Assignment::Hub,
                false,
                vec!["Everything plugged into it goes too", driver],
            ),
            (
                "USB 3 falls back to USB 2",
                UsbKind::Other,
                Assignment::Primary,
                true,
                vec!["It is a USB 3 device", driver],
            ),
            (
                "a root hub has none",
                UsbKind::RootHub,
                Assignment::Hub,
                false,
                vec![],
            ),
        ];
        for (name, kind, rule, super_speed, parts) in cases {
            let warning = redirect_warning(&UsbEntry {
                kind,
                rule,
                super_speed,
                ..entry(rule, None, false)
            });
            assert!(
                parts.iter().all(|part| warning.contains(part)),
                "{name}: {warning}"
            );
            assert_eq!(warning.is_empty(), parts.is_empty(), "{name}");
        }
    }

    #[test]
    fn usb_device_names() {
        let cases = [
            (Some("Cruzer Blade"), "Cruzer Blade"),
            (None, "USB device 0781:5567"),
        ];
        for (name, expected) in cases {
            let device = usb_device(
                &UsbEntry {
                    name: name.map(str::to_owned),
                    ..entry(Assignment::Primary, None, false)
                },
                None,
                Image::default(),
            );
            assert_eq!(device.name, expected);
            assert_eq!(device.subtitle, "0781:5567 · port 1-8");
        }
    }

    #[test]
    fn rules_list_the_fixed_policy_around_the_kept_devices() {
        let rules = Rules {
            keep: vec![
                KeptDevice {
                    id: ID,
                    name: Some("Cruzer Blade".to_owned()),
                },
                KeptDevice {
                    id: UsbId {
                        vendor: 0x0bda,
                        product: 0x8153,
                    },
                    name: None,
                },
            ],
        };
        let expected = [
            ["Any", "Hubs", "Kept by the host"],
            ["Any", "Keyboards and mice", "Kept by the host"],
            ["0781:5567", "Cruzer Blade", "Kept by the host"],
            ["0bda:8153", "Not plugged in", "Kept by the host"],
            ["Any", "Everything else", "Primary environment"],
        ]
        .map(|row| row.map(str::to_owned).to_vec());
        assert_eq!(rule_rows(&rules), expected);
    }

    fn icons() -> BuiltInIcons {
        BuiltInIcons {
            disk: Image::default(),
            keyboard: Image::default(),
            touchpad: Image::default(),
            graphics: Image::default(),
            sound: Image::default(),
        }
    }

    #[test]
    fn built_in_devices_keep_their_places_when_missing() {
        let built_in = BuiltIn {
            graphics: Some(Graphics {
                name: Some("Kaby Lake-U GT2 [HD Graphics 620]".to_owned()),
                id: Some(PciId {
                    vendor: 0x8086,
                    device: 0x5916,
                }),
                driver: Some("i915".to_owned()),
                outputs: vec![
                    Output {
                        name: "HDMI-A-1".to_owned(),
                        connected: false,
                        mode: None,
                    },
                    Output {
                        name: "eDP-1".to_owned(),
                        connected: true,
                        mode: Some("1366x768".to_owned()),
                    },
                ],
            }),
            ..BuiltIn::default()
        };
        let devices = built_in_devices(&built_in, icons());
        let listed: Vec<(String, String)> = devices
            .iter()
            .map(|device| (device.name.to_string(), device.subtitle.to_string()))
            .collect();
        let expected = [
            ("Internal disk", "Not found"),
            ("Keyboard", "Not found"),
            ("Touchpad", "Not found"),
            ("Graphics", "Kaby Lake-U GT2 [HD Graphics 620] · i915"),
            ("Sound", "Not found"),
        ]
        .map(|(name, subtitle)| (name.to_owned(), subtitle.to_owned()));
        assert_eq!(listed, expected);
        assert_eq!(
            cells(&devices[3].first),
            [
                ["Name", "Kaby Lake-U GT2 [HD Graphics 620]"],
                ["Driver", "i915"],
                ["PCI ID", "8086:5916"],
                ["Outputs", "HDMI-A-1, eDP-1"],
            ]
            .map(|row| row.map(str::to_owned).to_vec())
        );
        assert_eq!(cells(&devices[3].second), [["eDP-1", "1366x768"]]);
    }

    #[test]
    fn sizes() {
        let cases = [
            (0, "0 bytes"),
            (999, "999 bytes"),
            (1_000, "1.0 kB"),
            (1_500_000, "1.5 MB"),
            (32_000_000_000, "32 GB"),
            (512_110_190_592, "512 GB"),
            (2_000_398_934_016, "2.0 TB"),
        ];
        for (bytes, expected) in cases {
            assert_eq!(size(bytes), expected, "{bytes}");
        }
    }
}
