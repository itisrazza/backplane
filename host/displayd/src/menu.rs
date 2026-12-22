//! The interrupt menu's state and keyboard handling. Drawing is in `screen`.

use backplane_protocol::display::{Action, Class, Connection, Tray, VmEntry};

use crate::icons::Icon;

// evdev keycodes the menu responds to.
const KEY_ESC: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_KPENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;

/// How far Left and Right move the volume, in percent.
const VOLUME_STEP: u8 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Close,
    /// Do this and close the menu.
    Run(Action),
    /// Do this and keep the menu open.
    Apply(Action),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Resume,
    ShutDownGuest,
    PowerOptions,
    SwitchTo,
    Network,
    Volume,
    Battery,
    /// Switch to the management VM, by its index in the menu's VM list.
    Settings(usize),
    /// A VM to switch to, by its index in the menu's VM list.
    Vm(usize),
    /// A Wi-Fi network to join, by its index in the tray's list.
    Wifi(usize),
    ToggleWifi,
    PowerOffGuest,
    ResetGuest,
    ShutDownHost,
    RestartHost,
    Back,
    Cancel,
    ConfirmReplace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Main,
    SwitchTo,
    PowerOptions,
    Network,
    /// Starting the primary VM `target` means shutting down `running` first.
    ConfirmReplace {
        target: usize,
        running: usize,
    },
}

/// What the menu shows, for drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub title: String,
    /// Drawn after the title, lighter: the foreground VM on the main page.
    pub subtitle: Option<String>,
    pub items: Vec<Entry>,
    pub selected: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub icon: Icon,
    pub label: String,
}

/// The menu, with the VMs and the tray as they were when it opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    foreground: Option<String>,
    vms: Vec<VmEntry>,
    tray: Tray,
    page: Page,
    selected: usize,
}

impl Menu {
    pub fn new(foreground: Option<&str>, vms: &[VmEntry], tray: &Tray) -> Self {
        Self {
            foreground: foreground.map(str::to_owned),
            vms: vms.to_vec(),
            tray: tray.clone(),
            page: Page::Main,
            selected: 0,
        }
    }

    pub fn view(&self) -> View {
        View {
            title: self.title(),
            subtitle: self.subtitle(),
            items: self
                .items()
                .into_iter()
                .map(|item| Entry {
                    icon: self.icon(item),
                    label: self.label(item),
                })
                .collect(),
            selected: self.selected,
        }
    }

    /// Handles a key press, given as an evdev keycode.
    pub fn press(&mut self, code: u32) -> Outcome {
        let items = self.items();
        let count = items.len();
        let selected = items[self.selected];
        match code {
            KEY_UP => {
                self.selected = (self.selected + count - 1) % count;
                Outcome::Stay
            }
            KEY_DOWN => {
                self.selected = (self.selected + 1) % count;
                Outcome::Stay
            }
            KEY_LEFT if selected == Item::Volume => self.step_volume(false),
            KEY_RIGHT if selected == Item::Volume => self.step_volume(true),
            KEY_ESC => self.back(),
            KEY_ENTER | KEY_KPENTER => self.choose(selected),
            _ => Outcome::Stay,
        }
    }

    fn go(&mut self, page: Page) -> Outcome {
        self.page = page;
        self.selected = 0;
        Outcome::Stay
    }

    fn back(&mut self) -> Outcome {
        match self.page {
            Page::Main => Outcome::Close,
            Page::SwitchTo | Page::PowerOptions | Page::Network => self.go(Page::Main),
            Page::ConfirmReplace { .. } => self.go(Page::SwitchTo),
        }
    }

    fn choose(&mut self, item: Item) -> Outcome {
        let guest = |action: fn(String) -> Action| {
            self.foreground
                .clone()
                .map_or(Outcome::Stay, |vm| Outcome::Run(action(vm)))
        };
        match item {
            Item::Resume => Outcome::Close,
            Item::ShutDownGuest => guest(|vm| Action::ShutDownGuest { vm }),
            Item::PowerOffGuest => guest(|vm| Action::PowerOffGuest { vm }),
            Item::ResetGuest => guest(|vm| Action::ResetGuest { vm }),
            Item::ShutDownHost => Outcome::Run(Action::ShutDownHost),
            Item::RestartHost => Outcome::Run(Action::RestartHost),
            Item::PowerOptions => self.go(Page::PowerOptions),
            Item::SwitchTo => self.go(Page::SwitchTo),
            Item::Network => self.go(Page::Network),
            Item::Volume => self.toggle_mute(),
            Item::Battery => Outcome::Stay,
            Item::Vm(target) => self.switch_to(target),
            Item::Settings(target) => self.run_switch(target),
            Item::Wifi(index) => self.wifi(index).map_or(Outcome::Stay, |network| {
                Outcome::Run(Action::JoinWifi {
                    ssid: network.ssid.clone(),
                })
            }),
            Item::ToggleWifi => self.toggle_wifi(),
            Item::ConfirmReplace => match self.page {
                Page::ConfirmReplace { target, .. } => self.run_switch(target),
                _ => Outcome::Stay,
            },
            Item::Back | Item::Cancel => self.back(),
        }
    }

    /// Changes the menu's own copy too, so the item shows the new level at once.
    fn step_volume(&mut self, up: bool) -> Outcome {
        let Some(volume) = self.tray.volume.as_mut() else {
            return Outcome::Stay;
        };
        let level = if up {
            volume.level.saturating_add(VOLUME_STEP).min(100)
        } else {
            volume.level.saturating_sub(VOLUME_STEP)
        };
        let level = level - level % VOLUME_STEP;
        volume.level = level;
        volume.muted = false;
        Outcome::Apply(Action::SetVolume { level })
    }

    fn toggle_mute(&mut self) -> Outcome {
        let Some(volume) = self.tray.volume.as_mut() else {
            return Outcome::Stay;
        };
        volume.muted = !volume.muted;
        Outcome::Apply(Action::SetMute {
            muted: volume.muted,
        })
    }

    fn toggle_wifi(&mut self) -> Outcome {
        let Some(network) = self.tray.network.as_mut() else {
            return Outcome::Stay;
        };
        network.wifi_enabled = !network.wifi_enabled;
        Outcome::Run(Action::SetWifi {
            enabled: network.wifi_enabled,
        })
    }

    fn wifi(&self, index: usize) -> Option<&backplane_protocol::display::WifiNetwork> {
        self.tray.network.as_ref()?.wifi.get(index)
    }

    /// Switching to a primary VM that is not running shuts down the running
    /// one, so that needs confirming.
    fn switch_to(&mut self, target: usize) -> Outcome {
        let starts_primary = self
            .vms
            .get(target)
            .is_some_and(|vm| !vm.running && vm.class == Class::Primary);
        let running = self
            .vms
            .iter()
            .position(|vm| vm.running && vm.class == Class::Primary);
        match running {
            Some(running) if starts_primary => self.go(Page::ConfirmReplace { target, running }),
            _ => self.run_switch(target),
        }
    }

    fn run_switch(&self, target: usize) -> Outcome {
        self.vms.get(target).map_or(Outcome::Stay, |vm| {
            Outcome::Run(Action::SwitchTo { vm: vm.id.clone() })
        })
    }

    fn foreground_vm(&self) -> Option<&VmEntry> {
        let id = self.foreground.as_ref()?;
        self.vms.iter().find(|vm| &vm.id == id)
    }

    fn is_management(&self) -> bool {
        self.foreground_vm()
            .is_some_and(|vm| vm.class == Class::Management)
    }

    /// The VMs other than the foreground one, by index.
    fn others(&self) -> impl Iterator<Item = (usize, &VmEntry)> {
        self.vms
            .iter()
            .enumerate()
            .filter(|(_, vm)| Some(&vm.id) != self.foreground.as_ref())
    }

    /// The VMs to offer under Switch to: the management VM has an item of its
    /// own.
    fn switch_targets(&self) -> impl Iterator<Item = usize> {
        self.others()
            .filter(|(_, vm)| vm.class != Class::Management)
            .map(|(index, _)| index)
    }

    /// The management VM, unless it is the foreground one.
    fn settings(&self) -> Option<usize> {
        self.others()
            .find(|(_, vm)| vm.class == Class::Management)
            .map(|(index, _)| index)
    }

    /// The host's network, sound and battery, unless the foreground guest's
    /// agent offers them itself.
    fn tray_items(&self) -> Vec<Item> {
        if self.foreground_vm().is_some_and(|vm| vm.agent) {
            return Vec::new();
        }
        [
            self.tray.network.as_ref().map(|_| Item::Network),
            self.tray.volume.map(|_| Item::Volume),
            self.tray.battery.map(|_| Item::Battery),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn items(&self) -> Vec<Item> {
        match self.page {
            Page::Main if self.is_management() => vec![Item::ShutDownHost, Item::RestartHost],
            Page::Main => {
                let guest = self
                    .foreground
                    .as_ref()
                    .map(|_| [Item::ShutDownGuest, Item::PowerOptions]);
                let switch = self.switch_targets().next().map(|_| Item::SwitchTo);
                [Item::Resume]
                    .into_iter()
                    .chain(guest.into_iter().flatten())
                    .chain(switch)
                    .chain(self.tray_items())
                    .chain(self.settings().map(Item::Settings))
                    .collect()
            }
            Page::SwitchTo => self
                .switch_targets()
                .map(Item::Vm)
                .chain([Item::Back])
                .collect(),
            Page::PowerOptions => vec![Item::Cancel, Item::PowerOffGuest, Item::ResetGuest],
            Page::Network => {
                let networks = self.tray.network.as_ref().map_or(0, |network| {
                    if network.wifi_enabled {
                        network.wifi.len()
                    } else {
                        0
                    }
                });
                (0..networks)
                    .map(Item::Wifi)
                    .chain([Item::ToggleWifi, Item::Back])
                    .collect()
            }
            Page::ConfirmReplace { .. } => vec![Item::Cancel, Item::ConfirmReplace],
        }
    }

    fn name(&self, index: usize) -> &str {
        self.vms.get(index).map_or("", |vm| vm.name.as_str())
    }

    fn title(&self) -> String {
        match self.page {
            Page::Main => "Backplane".to_owned(),
            Page::SwitchTo => "Switch to".to_owned(),
            Page::PowerOptions => "Power options".to_owned(),
            Page::Network => "Network".to_owned(),
            Page::ConfirmReplace { target, running } => format!(
                "Shut down {} to start {}?",
                self.name(running),
                self.name(target)
            ),
        }
    }

    fn subtitle(&self) -> Option<String> {
        if self.page != Page::Main {
            return None;
        }
        self.foreground_vm().map(|vm| match vm.class {
            Class::Management => "Management".to_owned(),
            _ => vm.name.clone(),
        })
    }

    fn label(&self, item: Item) -> String {
        match item {
            Item::Resume => "Resume".to_owned(),
            Item::ShutDownGuest | Item::ShutDownHost => "Shut down".to_owned(),
            Item::PowerOptions => "Power options…".to_owned(),
            Item::SwitchTo => "Switch to…".to_owned(),
            Item::Network => self.network_label(),
            Item::Volume => self.tray.volume.map_or_else(String::new, |volume| {
                if volume.muted {
                    "Muted".to_owned()
                } else {
                    format!("{}%", volume.level)
                }
            }),
            Item::Battery => self.tray.battery.map_or_else(String::new, |battery| {
                if battery.charging {
                    format!("{}% (charging)", battery.charge)
                } else {
                    format!("{}%", battery.charge)
                }
            }),
            Item::Settings(_) => "Settings".to_owned(),
            Item::Vm(index) => match self.vms.get(index) {
                Some(vm) if vm.running => vm.name.clone(),
                Some(vm) => format!("{} (not running)", vm.name),
                None => String::new(),
            },
            Item::Wifi(index) => self.wifi(index).map_or_else(String::new, |network| {
                if network.connected {
                    format!("{} (connected)", network.ssid)
                } else {
                    network.ssid.clone()
                }
            }),
            Item::ToggleWifi => match &self.tray.network {
                Some(network) if network.wifi_enabled => "Turn off Wi-Fi".to_owned(),
                _ => "Turn on Wi-Fi".to_owned(),
            },
            Item::PowerOffGuest => "Power off".to_owned(),
            Item::ResetGuest => "Reboot".to_owned(),
            Item::RestartHost => "Restart".to_owned(),
            Item::Back => "Back".to_owned(),
            Item::Cancel => "Cancel".to_owned(),
            Item::ConfirmReplace => "Shut down and switch".to_owned(),
        }
    }

    fn network_label(&self) -> String {
        let Some(network) = &self.tray.network else {
            return String::new();
        };
        match &network.connection {
            Some(Connection::Wired) => "Wired".to_owned(),
            Some(Connection::Wifi { ssid }) => ssid.clone(),
            None if !network.wifi_enabled => "Wi-Fi off".to_owned(),
            None => "Not connected".to_owned(),
        }
    }

    fn icon(&self, item: Item) -> Icon {
        match item {
            Item::Resume => Icon::Play,
            Item::ShutDownGuest | Item::ShutDownHost | Item::PowerOffGuest => Icon::Power,
            Item::PowerOptions => Icon::Lightning,
            Item::ResetGuest | Item::RestartHost => Icon::Restart,
            Item::SwitchTo | Item::ConfirmReplace => Icon::SwitchTo,
            Item::Network => self.network_icon(),
            Item::Volume => match self.tray.volume {
                Some(volume) if volume.muted || volume.level == 0 => Icon::VolumeMute,
                Some(volume) if volume.level < 50 => Icon::VolumeDown,
                _ => Icon::VolumeUp,
            },
            Item::Battery => match self.tray.battery {
                Some(battery) if battery.charging => Icon::BatteryCharging,
                Some(battery) if battery.charge >= 80 => Icon::BatteryFull,
                Some(battery) if battery.charge >= 30 => Icon::BatteryHalf,
                _ => Icon::BatteryEmpty,
            },
            Item::Wifi(index) => self
                .wifi(index)
                .map_or(Icon::Wifi, |network| signal_icon(network.signal)),
            Item::ToggleWifi => Icon::WifiOff,
            Item::Settings(_) => Icon::Settings,
            Item::Vm(_) => Icon::Display,
            Item::Back => Icon::Back,
            Item::Cancel => Icon::Cancel,
        }
    }

    fn network_icon(&self) -> Icon {
        let Some(network) = &self.tray.network else {
            return Icon::WifiOff;
        };
        match &network.connection {
            Some(Connection::Wired) => Icon::Wired,
            Some(Connection::Wifi { ssid }) => network
                .wifi
                .iter()
                .find(|wifi| &wifi.ssid == ssid)
                .map_or(Icon::Wifi, |wifi| signal_icon(wifi.signal)),
            None => Icon::WifiOff,
        }
    }
}

fn signal_icon(signal: u8) -> Icon {
    match signal {
        67.. => Icon::Wifi,
        34..=66 => Icon::Wifi2,
        _ => Icon::Wifi1,
    }
}

#[cfg(test)]
mod tests {
    use backplane_protocol::display::{Battery, Network, Volume, WifiNetwork};

    use super::*;

    fn entry(id: &str, name: &str, class: Class, running: bool) -> VmEntry {
        VmEntry {
            id: id.to_owned(),
            name: name.to_owned(),
            class,
            running,
            agent: false,
        }
    }

    fn xp() -> VmEntry {
        entry("xp", "Windows XP", Class::Primary, true)
    }

    fn xp_with_agent() -> VmEntry {
        VmEntry {
            agent: true,
            ..xp()
        }
    }

    fn blank(running: bool) -> VmEntry {
        entry("blank", "Blank", Class::Portable, running)
    }

    fn win7() -> VmEntry {
        entry("win7", "Windows 7", Class::Primary, false)
    }

    fn manager(running: bool) -> VmEntry {
        entry("manager", "Backplane Setup", Class::Management, running)
    }

    fn wifi(ssid: &str, signal: u8, connected: bool) -> WifiNetwork {
        WifiNetwork {
            ssid: ssid.to_owned(),
            signal,
            secured: true,
            connected,
        }
    }

    fn tray() -> Tray {
        Tray {
            network: Some(Network {
                connection: Some(Connection::Wifi {
                    ssid: "Home".to_owned(),
                }),
                wifi_enabled: true,
                wifi: vec![wifi("Home", 80, true), wifi("Cafe", 40, false)],
            }),
            volume: Some(Volume {
                level: 50,
                muted: false,
            }),
            battery: Some(Battery {
                charge: 99,
                charging: true,
            }),
        }
    }

    struct Case {
        name: &'static str,
        foreground: Option<&'static str>,
        vms: Vec<VmEntry>,
        tray: Tray,
        keys: &'static [u32],
        outcome: Outcome,
        /// The title and items shown afterwards.
        title: &'static str,
        items: &'static [&'static str],
    }

    impl Default for Case {
        fn default() -> Self {
            Self {
                name: "",
                foreground: Some("xp"),
                vms: vec![xp(), blank(false)],
                tray: Tray::default(),
                keys: &[],
                outcome: Outcome::Stay,
                title: "Backplane",
                items: MAIN,
            }
        }
    }

    fn switch_to(vm: &str) -> Outcome {
        Outcome::Run(Action::SwitchTo { vm: vm.to_owned() })
    }

    const MAIN: &[&str] = &["Resume", "Shut down", "Power options…", "Switch to…"];
    const ALONE: &[&str] = &["Resume", "Shut down", "Power options…"];
    const WITH_TRAY: &[&str] = &[
        "Resume",
        "Shut down",
        "Power options…",
        "Switch to…",
        "Home",
        "50%",
        "99% (charging)",
    ];

    /// Presses each case's keys on a fresh menu, then checks the last
    /// outcome and what the menu shows.
    fn check(cases: Vec<Case>) {
        for case in cases {
            let mut menu = Menu::new(case.foreground, &case.vms, &case.tray);
            let outcome = case
                .keys
                .iter()
                .fold(Outcome::Stay, |_, &key| menu.press(key));
            let view = menu.view();
            assert_eq!(outcome, case.outcome, "{}", case.name);
            assert_eq!(view.title, case.title, "{}", case.name);
            let labels: Vec<&str> = view.items.iter().map(|item| item.label.as_str()).collect();
            assert_eq!(labels, case.items, "{}", case.name);
        }
    }

    #[test]
    fn main_page() {
        check(vec![
            Case {
                name: "opens on the main page",
                ..Case::default()
            },
            Case {
                name: "without another VM there is nothing to switch to",
                vms: vec![xp()],
                items: ALONE,
                ..Case::default()
            },
            Case {
                name: "without a foreground VM there is no guest to act on",
                foreground: None,
                vms: vec![blank(false)],
                items: &["Resume", "Switch to…"],
                ..Case::default()
            },
            Case {
                name: "Resume closes",
                keys: &[KEY_ENTER],
                outcome: Outcome::Close,
                ..Case::default()
            },
            Case {
                name: "Escape on the main page closes",
                keys: &[KEY_ESC],
                outcome: Outcome::Close,
                ..Case::default()
            },
            Case {
                name: "Down wraps to the top",
                vms: vec![xp()],
                keys: &[KEY_DOWN, KEY_DOWN, KEY_DOWN, KEY_ENTER],
                outcome: Outcome::Close,
                items: ALONE,
                ..Case::default()
            },
            Case {
                name: "other keys do nothing",
                keys: &[30, 57, KEY_LEFT],
                ..Case::default()
            },
            Case {
                name: "Shut down names the foreground VM",
                keys: &[KEY_DOWN, KEY_ENTER],
                outcome: Outcome::Run(Action::ShutDownGuest {
                    vm: "xp".to_owned(),
                }),
                ..Case::default()
            },
        ]);
    }

    #[test]
    fn subtitles() {
        let cases = [
            (Some("xp"), Some("Windows XP")),
            (Some("manager"), Some("Management")),
            (None, None),
        ];
        for (foreground, expected) in cases {
            let menu = Menu::new(foreground, &[xp(), manager(true)], &Tray::default());
            assert_eq!(menu.view().subtitle.as_deref(), expected, "{foreground:?}");
        }
    }

    #[test]
    fn power_options() {
        check(vec![
            Case {
                name: "Power options opens its page",
                keys: &[KEY_DOWN, KEY_DOWN, KEY_ENTER],
                title: "Power options",
                items: &["Cancel", "Power off", "Reboot"],
                ..Case::default()
            },
            Case {
                name: "Power off acts on the foreground VM",
                keys: &[KEY_DOWN, KEY_DOWN, KEY_ENTER, KEY_DOWN, KEY_KPENTER],
                outcome: Outcome::Run(Action::PowerOffGuest {
                    vm: "xp".to_owned(),
                }),
                title: "Power options",
                items: &["Cancel", "Power off", "Reboot"],
                ..Case::default()
            },
            Case {
                name: "Reboot resets the foreground VM",
                keys: &[KEY_DOWN, KEY_DOWN, KEY_ENTER, KEY_UP, KEY_ENTER],
                outcome: Outcome::Run(Action::ResetGuest {
                    vm: "xp".to_owned(),
                }),
                title: "Power options",
                items: &["Cancel", "Power off", "Reboot"],
                ..Case::default()
            },
            Case {
                name: "Cancel returns to the main page",
                keys: &[KEY_DOWN, KEY_DOWN, KEY_ENTER, KEY_ENTER],
                ..Case::default()
            },
        ]);
    }

    #[test]
    fn management() {
        check(vec![
            Case {
                name: "the management VM offers only the host's power",
                foreground: Some("manager"),
                vms: vec![xp(), manager(true)],
                tray: tray(),
                items: &["Shut down", "Restart"],
                ..Case::default()
            },
            Case {
                name: "Shut down shuts the host down",
                foreground: Some("manager"),
                vms: vec![xp(), manager(true)],
                keys: &[KEY_ENTER],
                outcome: Outcome::Run(Action::ShutDownHost),
                items: &["Shut down", "Restart"],
                ..Case::default()
            },
            Case {
                name: "Restart restarts the host",
                foreground: Some("manager"),
                vms: vec![xp(), manager(true)],
                keys: &[KEY_DOWN, KEY_ENTER],
                outcome: Outcome::Run(Action::RestartHost),
                items: &["Shut down", "Restart"],
                ..Case::default()
            },
        ]);
    }

    #[test]
    fn tray_items() {
        check(vec![
            Case {
                name: "a guest without an agent gets the tray",
                tray: tray(),
                items: WITH_TRAY,
                ..Case::default()
            },
            Case {
                name: "a guest with an agent offers them itself",
                vms: vec![xp_with_agent(), blank(false)],
                tray: tray(),
                items: MAIN,
                ..Case::default()
            },
            Case {
                name: "what the host cannot tell is left out",
                tray: Tray {
                    battery: None,
                    ..tray()
                },
                items: &[
                    "Resume",
                    "Shut down",
                    "Power options…",
                    "Switch to…",
                    "Home",
                    "50%",
                ],
                ..Case::default()
            },
            Case {
                name: "Right raises the volume and keeps the menu open",
                tray: tray(),
                keys: &[KEY_UP, KEY_UP, KEY_RIGHT],
                outcome: Outcome::Apply(Action::SetVolume { level: 55 }),
                items: &[
                    "Resume",
                    "Shut down",
                    "Power options…",
                    "Switch to…",
                    "Home",
                    "55%",
                    "99% (charging)",
                ],
                ..Case::default()
            },
            Case {
                name: "Left lowers it, never below silence",
                tray: Tray {
                    volume: Some(Volume {
                        level: 3,
                        muted: false,
                    }),
                    ..tray()
                },
                keys: &[KEY_UP, KEY_UP, KEY_LEFT],
                outcome: Outcome::Apply(Action::SetVolume { level: 0 }),
                items: &[
                    "Resume",
                    "Shut down",
                    "Power options…",
                    "Switch to…",
                    "Home",
                    "0%",
                    "99% (charging)",
                ],
                ..Case::default()
            },
            Case {
                name: "Enter on the volume mutes",
                tray: tray(),
                keys: &[KEY_UP, KEY_UP, KEY_ENTER],
                outcome: Outcome::Apply(Action::SetMute { muted: true }),
                items: &[
                    "Resume",
                    "Shut down",
                    "Power options…",
                    "Switch to…",
                    "Home",
                    "Muted",
                    "99% (charging)",
                ],
                ..Case::default()
            },
            Case {
                name: "the battery does nothing",
                tray: tray(),
                keys: &[KEY_UP, KEY_ENTER],
                items: WITH_TRAY,
                ..Case::default()
            },
        ]);
    }

    #[test]
    fn network() {
        let off = Tray {
            network: Some(Network {
                connection: None,
                wifi_enabled: false,
                wifi: vec![wifi("Home", 80, false)],
            }),
            ..Tray::default()
        };
        check(vec![
            Case {
                name: "the network item lists the saved networks in range",
                tray: tray(),
                keys: &[KEY_UP, KEY_UP, KEY_UP, KEY_ENTER],
                title: "Network",
                items: &["Home (connected)", "Cafe", "Turn off Wi-Fi", "Back"],
                ..Case::default()
            },
            Case {
                name: "choosing a network joins it",
                tray: tray(),
                keys: &[KEY_UP, KEY_UP, KEY_UP, KEY_ENTER, KEY_DOWN, KEY_ENTER],
                outcome: Outcome::Run(Action::JoinWifi {
                    ssid: "Cafe".to_owned(),
                }),
                title: "Network",
                items: &["Home (connected)", "Cafe", "Turn off Wi-Fi", "Back"],
                ..Case::default()
            },
            Case {
                name: "Wi-Fi can be turned off",
                tray: tray(),
                keys: &[KEY_UP, KEY_UP, KEY_UP, KEY_ENTER, KEY_UP, KEY_UP, KEY_ENTER],
                outcome: Outcome::Run(Action::SetWifi { enabled: false }),
                title: "Network",
                items: &["Turn on Wi-Fi", "Back"],
                ..Case::default()
            },
            Case {
                name: "with Wi-Fi off no networks are offered",
                tray: off.clone(),
                keys: &[KEY_UP, KEY_ENTER],
                title: "Network",
                items: &["Turn on Wi-Fi", "Back"],
                ..Case::default()
            },
            Case {
                name: "the item says Wi-Fi is off",
                tray: off,
                items: &[
                    "Resume",
                    "Shut down",
                    "Power options…",
                    "Switch to…",
                    "Wi-Fi off",
                ],
                ..Case::default()
            },
        ]);
    }

    #[test]
    fn switching() {
        check(vec![
            Case {
                name: "Switch to lists the other VMs",
                vms: vec![blank(false), xp(), win7()],
                keys: &[KEY_UP, KEY_ENTER],
                title: "Switch to",
                items: &["Blank (not running)", "Windows 7 (not running)", "Back"],
                ..Case::default()
            },
            Case {
                name: "choosing a portable VM switches to it",
                keys: &[KEY_UP, KEY_ENTER, KEY_ENTER],
                outcome: switch_to("blank"),
                title: "Switch to",
                items: &["Blank (not running)", "Back"],
                ..Case::default()
            },
            Case {
                name: "choosing a running primary VM needs no confirming",
                foreground: Some("blank"),
                vms: vec![blank(true), xp()],
                keys: &[KEY_UP, KEY_ENTER, KEY_ENTER],
                outcome: switch_to("xp"),
                title: "Switch to",
                items: &["Windows XP", "Back"],
                ..Case::default()
            },
            Case {
                name: "choosing a stopped primary VM asks first",
                vms: vec![xp(), win7()],
                keys: &[KEY_UP, KEY_ENTER, KEY_ENTER],
                title: "Shut down Windows XP to start Windows 7?",
                items: &["Cancel", "Shut down and switch"],
                ..Case::default()
            },
            Case {
                name: "confirming replaces the primary VM",
                vms: vec![xp(), win7()],
                keys: &[KEY_UP, KEY_ENTER, KEY_ENTER, KEY_DOWN, KEY_ENTER],
                outcome: switch_to("win7"),
                title: "Shut down Windows XP to start Windows 7?",
                items: &["Cancel", "Shut down and switch"],
                ..Case::default()
            },
            Case {
                name: "a stopped primary VM starts without asking when none runs",
                foreground: Some("blank"),
                vms: vec![
                    blank(true),
                    entry("xp", "Windows XP", Class::Primary, false),
                ],
                keys: &[KEY_UP, KEY_ENTER, KEY_ENTER],
                outcome: switch_to("xp"),
                title: "Switch to",
                items: &["Windows XP (not running)", "Back"],
                ..Case::default()
            },
            Case {
                name: "Escape from the confirmation returns to Switch to",
                vms: vec![xp(), win7()],
                keys: &[KEY_UP, KEY_ENTER, KEY_ENTER, KEY_ESC],
                title: "Switch to",
                items: &["Windows 7 (not running)", "Back"],
                ..Case::default()
            },
            Case {
                name: "Back returns to the main page",
                keys: &[KEY_UP, KEY_ENTER, KEY_DOWN, KEY_ENTER],
                ..Case::default()
            },
        ]);
    }

    #[test]
    fn settings() {
        const WITH_SETTINGS: &[&str] = &[
            "Resume",
            "Shut down",
            "Power options…",
            "Switch to…",
            "Settings",
        ];
        check(vec![
            Case {
                name: "the management VM is an item of its own",
                vms: vec![xp(), blank(false), manager(false)],
                items: WITH_SETTINGS,
                ..Case::default()
            },
            Case {
                name: "Switch to leaves out the management VM",
                vms: vec![xp(), blank(false), manager(false)],
                keys: &[KEY_UP, KEY_UP, KEY_ENTER],
                title: "Switch to",
                items: &["Blank (not running)", "Back"],
                ..Case::default()
            },
            Case {
                name: "Settings switches to the management VM",
                vms: vec![xp(), blank(false), manager(false)],
                keys: &[KEY_UP, KEY_ENTER],
                outcome: switch_to("manager"),
                items: WITH_SETTINGS,
                ..Case::default()
            },
            Case {
                name: "with only the management VM besides, there is nothing to switch to",
                vms: vec![xp(), manager(true)],
                items: &["Resume", "Shut down", "Power options…", "Settings"],
                ..Case::default()
            },
        ]);
    }
}
