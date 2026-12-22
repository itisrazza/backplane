//! The layout canvas's artboards, as states of the UI.

use backplane_manager::{Manager, Navigation, Overlay, PageId, StatusItem};
use slint::ComponentHandle;

/// Every scene, named after its artboard.
pub const NAMES: &[&str] = &[
    "Main",
    "Env-Stopped",
    "Env-Portable",
    "Env-Empty",
    "Env-Power-Menu",
    "Env-Hardware",
    "Env-Hardware-Disks",
    "Env-Hardware-Display",
    "Env-Hardware-Network",
    "Env-Boot",
    "Env-Snapshots",
    "Env-Snapshot-Take",
    "Env-Delete",
    "Env-New-Type",
    "Env-New-OS",
    "Env-New-Storage",
    "Env-New-Review",
    "Media",
    "Media-Attached",
    "Media-LocalSend",
    "Media-SFTP",
    "Media-Transfers",
    "Media-Attach",
    "Media-Create-Disk",
    "Media-Add-Share",
    "Media-Conflict",
    "Media-LocalSend-Incoming",
    "Devices",
    "Devices-General",
    "Devices-Rules",
    "Devices-Bluetooth",
    "Devices-Pair",
    "Devices-Input",
    "Devices-Graphics",
    "Network",
    "Network-WiFi",
    "Network-WiFi-Password",
    "Network-Topology",
    "Network-Virtual",
    "Network-Firewall",
    "Network-Diagnostics",
    "Flyout-WiFi",
    "Flyout-Volume",
    "Flyout-Battery",
    "Flyout-Clock",
    "Flyout-Power",
];

/// Puts `manager`, already filled with sample data, into the scene `name`.
pub fn show(manager: &Manager, name: &str) -> Result<(), String> {
    let navigation = manager.global::<Navigation>();
    let environment = |index: i32, tab: i32| {
        navigation.set_page(PageId::Environments);
        navigation.set_environment(index);
        navigation.set_environment_tab(tab);
    };
    let hardware = |category: i32| {
        environment(0, 1);
        navigation.set_hardware_category(category);
    };
    let wizard = |step: i32| {
        environment(0, 0);
        navigation.set_wizard_step(step);
        navigation.set_overlay(Overlay::NewEnvironment);
    };
    let flyout = |item: StatusItem| {
        environment(0, 0);
        navigation.set_flyout(item);
    };
    let media = |section: i32, overlay: Overlay| {
        navigation.set_page(PageId::Media);
        navigation.set_media_section(section);
        navigation.set_overlay(overlay);
    };
    let device = |section: i32, tab: i32, overlay: Overlay| {
        navigation.set_page(PageId::Devices);
        navigation.set_devices_section(section);
        navigation.set_device_tab(tab);
        navigation.set_overlay(overlay);
    };
    let network = |section: i32, overlay: Overlay| {
        navigation.set_page(PageId::Network);
        navigation.set_network_section(section);
        navigation.set_overlay(overlay);
    };
    match name {
        "Main" => environment(0, 0),
        "Env-Stopped" => environment(1, 0),
        "Env-Portable" => environment(4, 0),
        "Env-Empty" => backplane_manager::clear_environments(manager),
        "Env-Power-Menu" => {
            environment(0, 0);
            navigation.set_overlay(Overlay::PowerMenu);
        }
        "Env-Hardware" => hardware(1),
        "Env-Hardware-Disks" => hardware(3),
        "Env-Hardware-Display" => hardware(2),
        "Env-Hardware-Network" => hardware(5),
        "Env-Boot" => environment(0, 2),
        "Env-Snapshots" => environment(0, 3),
        "Env-Snapshot-Take" => {
            environment(0, 3);
            navigation.set_overlay(Overlay::TakeSnapshot);
        }
        "Env-Delete" => {
            environment(1, 0);
            navigation.set_overlay(Overlay::DeleteEnvironment);
        }
        "Env-New-Type" => wizard(0),
        "Env-New-OS" => wizard(1),
        "Env-New-Storage" => wizard(4),
        "Env-New-Review" => wizard(7),
        "Media" => media(0, Overlay::None),
        "Media-Attached" => media(100, Overlay::None),
        "Media-LocalSend" => media(1, Overlay::None),
        "Media-SFTP" => media(2, Overlay::None),
        "Media-Transfers" => media(3, Overlay::None),
        "Media-Attach" => media(0, Overlay::AttachMedia),
        "Media-Create-Disk" => media(0, Overlay::CreateDisk),
        "Media-Add-Share" => media(0, Overlay::AddShare),
        "Media-Conflict" => media(3, Overlay::FileConflict),
        "Media-LocalSend-Incoming" => media(1, Overlay::LocalsendIncoming),
        "Devices" => device(100, 1, Overlay::None),
        "Devices-General" => device(100, 0, Overlay::None),
        "Devices-Rules" => device(1, 0, Overlay::None),
        "Devices-Bluetooth" => device(200, 0, Overlay::None),
        "Devices-Pair" => device(200, 0, Overlay::PairDevice),
        "Devices-Input" => device(301, 0, Overlay::None),
        "Devices-Graphics" => device(303, 0, Overlay::None),
        "Network" => network(0, Overlay::None),
        "Network-WiFi" => network(3, Overlay::None),
        "Network-WiFi-Password" => network(3, Overlay::WifiPassword),
        "Network-Topology" => network(1, Overlay::None),
        "Network-Virtual" => network(100, Overlay::None),
        "Network-Firewall" => network(6, Overlay::None),
        "Network-Diagnostics" => network(7, Overlay::None),
        "Flyout-WiFi" => flyout(StatusItem::Wifi),
        "Flyout-Volume" => flyout(StatusItem::Volume),
        "Flyout-Battery" => flyout(StatusItem::Battery),
        "Flyout-Clock" => flyout(StatusItem::Clock),
        "Flyout-Power" => flyout(StatusItem::Power),
        _ => return Err(format!("no scene named {name}; --list shows them")),
    }
    Ok(())
}
