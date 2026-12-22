//! The layout canvas's artboards, as states of the UI.

use backplane_manager::{Manager, Navigation, Overlay, PageId, StatusItem};
use slint::ComponentHandle;

/// Where a scene is: a page, and where on it.
#[derive(Clone, Copy)]
enum Place {
    Environment {
        index: i32,
        tab: i32,
        category: i32,
    },
    /// The Environments page with no environments.
    NoEnvironments,
    /// A step of the first run, which stands in for the pages.
    FirstRun(i32),
    Media(i32),
    Devices {
        section: i32,
        tab: i32,
    },
    Network(i32),
    System {
        section: i32,
        tab: i32,
    },
}

/// A state of the UI, named after the artboard that draws it.
pub struct Scene {
    pub name: &'static str,
    place: Place,
    overlay: Overlay,
    flyout: StatusItem,
    wizard_step: i32,
}

impl Scene {
    const fn new(name: &'static str, place: Place) -> Self {
        Self {
            name,
            place,
            overlay: Overlay::None,
            flyout: StatusItem::None,
            wizard_step: 0,
        }
    }

    const fn over(self, overlay: Overlay) -> Self {
        Self { overlay, ..self }
    }

    const fn flyout(self, flyout: StatusItem) -> Self {
        Self { flyout, ..self }
    }

    const fn wizard(self, wizard_step: i32) -> Self {
        Self {
            wizard_step,
            overlay: Overlay::NewEnvironment,
            ..self
        }
    }
}

const fn environment(index: i32, tab: i32) -> Place {
    Place::Environment {
        index,
        tab,
        category: 1,
    }
}

const fn hardware(category: i32) -> Place {
    Place::Environment {
        index: 0,
        tab: 1,
        category,
    }
}

const fn devices(section: i32, tab: i32) -> Place {
    Place::Devices { section, tab }
}

const fn system(section: i32, tab: i32) -> Place {
    Place::System { section, tab }
}

const MAIN: Place = environment(0, 0);

/// Every scene.
pub const SCENES: &[Scene] = &[
    Scene::new("Main", MAIN),
    Scene::new("Env-Stopped", environment(1, 0)),
    Scene::new("Env-Portable", environment(4, 0)),
    Scene::new("Env-Empty", Place::NoEnvironments),
    Scene::new("Env-Power-Menu", MAIN).over(Overlay::PowerMenu),
    Scene::new("Env-Hardware", hardware(1)),
    Scene::new("Env-Hardware-Disks", hardware(3)),
    Scene::new("Env-Hardware-Display", hardware(2)),
    Scene::new("Env-Hardware-Network", hardware(5)),
    Scene::new("Env-Boot", environment(0, 2)),
    Scene::new("Env-Snapshots", environment(0, 3)),
    Scene::new("Env-Snapshot-Take", environment(0, 3)).over(Overlay::TakeSnapshot),
    Scene::new("Env-Delete", environment(1, 0)).over(Overlay::DeleteEnvironment),
    Scene::new("Env-New-Type", MAIN).wizard(0),
    Scene::new("Env-New-OS", MAIN).wizard(1),
    Scene::new("Env-New-Storage", MAIN).wizard(4),
    Scene::new("Env-New-Review", MAIN).wizard(7),
    Scene::new("Media", Place::Media(0)),
    Scene::new("Media-Attached", Place::Media(100)),
    Scene::new("Media-LocalSend", Place::Media(1)),
    Scene::new("Media-SFTP", Place::Media(2)),
    Scene::new("Media-Transfers", Place::Media(3)),
    Scene::new("Media-Attach", Place::Media(0)).over(Overlay::AttachMedia),
    Scene::new("Media-Create-Disk", Place::Media(0)).over(Overlay::CreateDisk),
    Scene::new("Media-Add-Share", Place::Media(0)).over(Overlay::AddShare),
    Scene::new("Media-Conflict", Place::Media(3)).over(Overlay::FileConflict),
    Scene::new("Media-LocalSend-Incoming", Place::Media(1)).over(Overlay::LocalsendIncoming),
    Scene::new("Devices", devices(100, 1)),
    Scene::new("Devices-General", devices(100, 0)),
    Scene::new("Devices-Rules", devices(1, 0)),
    Scene::new("Devices-Bluetooth", devices(200, 0)),
    Scene::new("Devices-Pair", devices(200, 0)).over(Overlay::PairDevice),
    Scene::new("Devices-Input", devices(301, 0)),
    Scene::new("Devices-Graphics", devices(303, 0)),
    Scene::new("Network", Place::Network(0)),
    Scene::new("Network-WiFi", Place::Network(3)),
    Scene::new("Network-WiFi-Password", Place::Network(3)).over(Overlay::WifiPassword),
    Scene::new("Network-Topology", Place::Network(1)),
    Scene::new("Network-Virtual", Place::Network(100)),
    Scene::new("Network-Firewall", Place::Network(6)),
    Scene::new("Network-Diagnostics", Place::Network(7)),
    Scene::new("System", system(2, 0)),
    Scene::new("System-Activity", system(1, 0)),
    Scene::new("System-Activity-History", system(1, 1)),
    Scene::new("System-Info", system(0, 0)),
    Scene::new("System-Display", system(3, 0)),
    Scene::new("System-Keyboard", system(4, 0)),
    Scene::new("System-Sound", system(5, 0)),
    Scene::new("System-Power", system(6, 0)),
    Scene::new("System-DateTime", system(7, 0)),
    Scene::new("System-Security", system(8, 0)),
    Scene::new("System-Updates", system(9, 0)),
    Scene::new("System-Storage", system(10, 0)),
    Scene::new("System-Events", system(11, 0)),
    Scene::new("System-About", system(14, 0)),
    Scene::new("Dialog-File", Place::Media(0)).over(Overlay::FilePicker),
    Scene::new("Dialog-Environment", devices(100, 1)).over(Overlay::EnvironmentPicker),
    Scene::new("Dialog-Error", MAIN).over(Overlay::ErrorDetails),
    Scene::new("Dialog-Progress", MAIN).over(Overlay::Progress),
    Scene::new("Dialog-Unsaved", hardware(1)).over(Overlay::UnsavedChanges),
    Scene::new("Dialog-Restart", hardware(1)).over(Overlay::RestartRequired),
    Scene::new("FirstRun-Welcome", Place::FirstRun(0)),
    Scene::new("FirstRun-Network", Place::FirstRun(2)),
    Scene::new("FirstRun-Password", Place::FirstRun(5)),
    Scene::new("FirstRun-Environment", Place::FirstRun(6)),
    Scene::new("FirstRun-Finish", Place::FirstRun(7)),
    Scene::new("Flyout-WiFi", MAIN).flyout(StatusItem::Wifi),
    Scene::new("Flyout-Volume", MAIN).flyout(StatusItem::Volume),
    Scene::new("Flyout-Battery", MAIN).flyout(StatusItem::Battery),
    Scene::new("Flyout-Clock", MAIN).flyout(StatusItem::Clock),
    Scene::new("Flyout-Power", MAIN).flyout(StatusItem::Power),
];

/// Puts `manager`, already filled with sample data, into the scene `name`.
pub fn show(manager: &Manager, name: &str) -> Result<(), String> {
    let scene = SCENES
        .iter()
        .find(|scene| scene.name == name)
        .ok_or_else(|| format!("no scene named {name}; --list shows them"))?;
    let navigation = manager.global::<Navigation>();
    match scene.place {
        Place::Environment {
            index,
            tab,
            category,
        } => {
            navigation.set_page(PageId::Environments);
            navigation.set_environment(index);
            navigation.set_environment_tab(tab);
            navigation.set_hardware_category(category);
        }
        Place::NoEnvironments => backplane_manager::clear_live(manager),
        Place::Media(section) => {
            navigation.set_page(PageId::Media);
            navigation.set_media_section(section);
        }
        Place::Devices { section, tab } => {
            navigation.set_page(PageId::Devices);
            navigation.set_devices_section(section);
            navigation.set_device_tab(tab);
        }
        Place::Network(section) => {
            navigation.set_page(PageId::Network);
            navigation.set_network_section(section);
        }
        Place::System { section, tab } => {
            navigation.set_page(PageId::System);
            navigation.set_system_section(section);
            navigation.set_activity_tab(tab);
        }
        Place::FirstRun(step) => {
            navigation.set_first_run(true);
            navigation.set_first_run_step(step);
        }
    }
    backplane_manager::load_editor(manager);
    navigation.set_overlay(scene.overlay);
    navigation.set_flyout(scene.flyout);
    navigation.set_wizard_step(scene.wizard_step);
    Ok(())
}
