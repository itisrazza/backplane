//! Sample data in the shape backplaned will give, until the UI talks to it.

mod devices;
mod media;
mod network;
mod shared;
mod system;

use slint::{ComponentHandle, Image, ModelRc, SharedString, VecModel};

use crate::{Data, Environment, Icons, ListRow, Manager, Notification, WifiNetwork};

fn bar(data: &Data, icons: &Icons) {
    data.set_clock("21:38".into());
    let network = |icon: Image, name: &str, secured: bool, status: &str| WifiNetwork {
        icon,
        name: name.into(),
        secured,
        status: status.into(),
    };
    data.set_nearby_networks(model(vec![
        network(icons.get_wifi(), "[Nistor]", true, "Connected"),
        network(icons.get_wifi(), "[Nistor 5G]", true, "Saved"),
        network(icons.get_wifi_2(), "[Neighbour]", true, ""),
        network(icons.get_wifi_1(), "[Café free Wi-Fi]", false, ""),
    ]));
    data.set_volume(0.65);
    data.set_sound_output("Built-in speakers".into());
    data.set_sound_note("[headset] is with Windows XP".into());
    data.set_battery(0.76);
    data.set_battery_status("Charging, full in 40 minutes".into());
    data.set_brightness(0.7);
    data.set_month("December 2026".into());
    data.set_month_start(1);
    data.set_month_days(31);
    data.set_today(22);
    data.set_notifications(model(vec![
        Notification {
            icon: icons.get_cloud_arrow_down(),
            text: "Backplane 1.01 is ready to install".into(),
        },
        Notification {
            icon: icons.get_usb_symbol(),
            text: "ARCHISO plugged in, kept on the host".into(),
        },
    ]));
}

/// Fills `manager` with the mockup's data.
pub fn show_sample(manager: &Manager) {
    let data = manager.global::<Data>();
    let icons = manager.global::<Icons>();

    let environments = environments();
    data.set_has_primary(environments.iter().any(|environment| !environment.portable));
    data.set_has_portable(environments.iter().any(|environment| environment.portable));
    data.set_running_primary(
        environments
            .iter()
            .find(|environment| environment.running && !environment.portable)
            .map(|environment| environment.name.clone())
            .unwrap_or_default(),
    );
    data.set_environments(model(environments));
    bar(&data, &icons);
    media::show(&data, &icons);
    devices::show(&data, &icons);
    network::show(&data, &icons);
    system::show(&data);
    shared::show(&data, &icons);

    data.set_snapshots(rows(&[
        (icons.get_disc(), 0, &["Clean install", "[date]"]),
        (icons.get_box_fill(), 1, &["Drivers", "[date]"]),
        (icons.get_box_fill(), 2, &["Visual Studio 2008", "[date]"]),
        (icons.get_box_fill(), 2, &["Current state", "now"]),
    ]));
    crate::load_editor(manager);
    data.set_operating_systems(plain(&[
        &["Windows XP", "pc · cirrus · RTL8139 · SB16"],
        &["Windows 2000", "pc · cirrus · NE2000 · SB16"],
        &["Windows 98 SE", "pc · cirrus · NE2000 · SB16"],
        &["Windows 7", "q35 · std · e1000 · AC97"],
        &["Linux (2.6 era)", "pc · std · e1000 · AC97"],
        &["Other", "Set everything by hand"],
    ]));
}

fn environments() -> Vec<Environment> {
    let legacy_pc = "Backplane Legacy PC (pc-i1440fx-10.0)";
    let environment = |name: &str, status: &str, portable: bool, running: bool| Environment {
        id: name.to_lowercase().replace(' ', "-").into(),
        name: name.into(),
        status: status.into(),
        machine: if portable { "[machine]" } else { legacy_pc }.into(),
        icon: Image::default(),
        portable,
        running,
        default: status.ends_with("Default"),
        autostart: false,
        memory: "512 MiB".into(),
        disk: "disk.qcow2 · IDE 0:0 · 20 GiB, data.qcow2 · IDE 0:1 · 8 GiB".into(),
        cdrom: "Visual Studio 2008.iso".into(),
        display: "Cirrus Logic GD5446".into(),
        network: "RTL8139".into(),
        audio: "Sound Blaster 16".into(),
        integration: if running {
            "Backplane Agent 0.1.0 on Windows XP, responsive"
        } else {
            "Guest services over COM2"
        }
        .into(),
        clock: "Local time".into(),
        stopped: "[date], shut down by the guest".into(),
        ran_for: "[duration]".into(),
        memory_mib: 512,
        machine_index: 0,
        display_index: 1,
        network_index: 0,
        disks: plain(&[
            &[
                "disk.qcow2",
                "IDE 0:0",
                "20 GiB",
                "~/vm/windows-xp/disk.qcow2",
            ],
            &[
                "data.qcow2",
                "IDE 0:1",
                "8 GiB",
                "~/vm/windows-xp/data.qcow2",
            ],
        ]),
        kernel_image: "".into(),
        initrd: "".into(),
        command_line: "".into(),
        extra_args: "".into(),
    };
    vec![
        environment("Windows XP", "Running, Default", false, true),
        Environment {
            memory: "256 MiB".into(),
            memory_mib: 256,
            disk: "win2k.qcow2 · IDE 0:0 · 8 GiB".into(),
            disks: plain(&[&[
                "win2k.qcow2",
                "IDE 0:0",
                "8 GiB",
                "~/vm/windows-2000/win2k.qcow2",
            ]]),
            cdrom: "Empty".into(),
            network: "NE2000 (ISA)".into(),
            network_index: 1,
            ..environment("Windows 2000", "Stopped", false, false)
        },
        environment("Windows 7", "Stopped", false, false),
        environment("Ubuntu 10.04", "Stopped", true, false),
        environment("Proxy VM", "Running", true, true),
    ]
}

pub(crate) fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

pub(crate) fn cells(cells: &[&str]) -> ModelRc<SharedString> {
    model(cells.iter().map(|&cell| cell.into()).collect())
}

/// Rows with an icon and a depth in the tree.
pub(crate) fn rows(rows: &[(Image, i32, &[&str])]) -> ModelRc<ListRow> {
    model(
        rows.iter()
            .map(|(icon, depth, row)| ListRow {
                icon: icon.clone(),
                cells: cells(row),
                depth: *depth,
            })
            .collect(),
    )
}

/// Rows with neither icons nor depth.
pub(crate) fn plain(rows: &[&[&str]]) -> ModelRc<ListRow> {
    model(
        rows.iter()
            .map(|row| ListRow {
                icon: Image::default(),
                cells: cells(row),
                depth: 0,
            })
            .collect(),
    )
}
