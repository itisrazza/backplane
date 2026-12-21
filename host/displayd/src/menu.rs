//! The interrupt menu's state and keyboard handling. Drawing is in `screen`.

use backplane_protocol::display::{Action, Class, VmEntry};

use crate::icons::Icon;

// evdev keycodes the menu responds to.
const KEY_ESC: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_KPENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_DOWN: u32 = 108;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Close,
    Run(Action),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Resume,
    SwitchTo,
    ShutDownGuest,
    PowerOffGuest,
    /// Switch to the management VM, by its index in the menu's VM list.
    Settings(usize),
    /// A VM to switch to, by its index in the menu's VM list.
    Vm(usize),
    Back,
    Cancel,
    ConfirmPowerOff,
    ConfirmReplace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Main,
    SwitchTo,
    ConfirmPowerOff,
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
    pub items: Vec<Entry>,
    pub selected: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub icon: Icon,
    pub label: String,
}

/// The menu, with the VMs as they were when it opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    foreground: Option<String>,
    vms: Vec<VmEntry>,
    page: Page,
    selected: usize,
}

impl Menu {
    pub fn new(foreground: Option<&str>, vms: &[VmEntry]) -> Self {
        Self {
            foreground: foreground.map(str::to_owned),
            vms: vms.to_vec(),
            page: Page::Main,
            selected: 0,
        }
    }

    pub fn view(&self) -> View {
        View {
            title: self.title(),
            items: self
                .items()
                .into_iter()
                .map(|item| Entry {
                    icon: icon(item),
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
        match code {
            KEY_UP => {
                self.selected = (self.selected + count - 1) % count;
                Outcome::Stay
            }
            KEY_DOWN => {
                self.selected = (self.selected + 1) % count;
                Outcome::Stay
            }
            KEY_ESC => self.back(),
            KEY_ENTER | KEY_KPENTER => self.choose(items[self.selected]),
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
            Page::SwitchTo | Page::ConfirmPowerOff => self.go(Page::Main),
            Page::ConfirmReplace { .. } => self.go(Page::SwitchTo),
        }
    }

    fn choose(&mut self, item: Item) -> Outcome {
        match (item, self.foreground.clone()) {
            (Item::Resume, _) => Outcome::Close,
            (Item::SwitchTo, _) => self.go(Page::SwitchTo),
            (Item::ShutDownGuest, Some(vm)) => Outcome::Run(Action::ShutDownGuest { vm }),
            (Item::PowerOffGuest, _) => self.go(Page::ConfirmPowerOff),
            (Item::ConfirmPowerOff, Some(vm)) => Outcome::Run(Action::PowerOffGuest { vm }),
            (Item::Vm(target), _) => self.switch_to(target),
            (Item::Settings(target), _) => self.run_switch(target),
            (Item::ConfirmReplace, _) => match self.page {
                Page::ConfirmReplace { target, .. } => self.run_switch(target),
                _ => Outcome::Stay,
            },
            (Item::Back | Item::Cancel, _) => self.back(),
            // Only offered with a foreground VM.
            (Item::ShutDownGuest | Item::ConfirmPowerOff, None) => Outcome::Stay,
        }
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

    fn items(&self) -> Vec<Item> {
        match self.page {
            Page::Main => {
                let switch = self.switch_targets().next().map(|_| Item::SwitchTo);
                let guest = self
                    .foreground
                    .as_ref()
                    .map(|_| [Item::ShutDownGuest, Item::PowerOffGuest]);
                [Item::Resume]
                    .into_iter()
                    .chain(switch)
                    .chain(guest.into_iter().flatten())
                    .chain(self.settings().map(Item::Settings))
                    .collect()
            }
            Page::SwitchTo => self
                .switch_targets()
                .map(Item::Vm)
                .chain([Item::Back])
                .collect(),
            Page::ConfirmPowerOff => vec![Item::Cancel, Item::ConfirmPowerOff],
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
            Page::ConfirmPowerOff => "Power off the guest now?".to_owned(),
            Page::ConfirmReplace { target, running } => format!(
                "Shut down {} to start {}?",
                self.name(running),
                self.name(target)
            ),
        }
    }

    fn label(&self, item: Item) -> String {
        match item {
            Item::Resume => "Resume".to_owned(),
            Item::SwitchTo => "Switch to…".to_owned(),
            Item::ShutDownGuest => "Shut down guest".to_owned(),
            Item::PowerOffGuest => "Power off guest".to_owned(),
            Item::Settings(_) => "Settings".to_owned(),
            Item::Vm(index) => match self.vms.get(index) {
                Some(vm) if vm.running => vm.name.clone(),
                Some(vm) => format!("{} (not running)", vm.name),
                None => String::new(),
            },
            Item::Back => "Back".to_owned(),
            Item::Cancel => "Cancel".to_owned(),
            Item::ConfirmPowerOff => "Power off".to_owned(),
            Item::ConfirmReplace => "Shut down and switch".to_owned(),
        }
    }
}

fn icon(item: Item) -> Icon {
    match item {
        Item::Resume => Icon::Play,
        Item::SwitchTo | Item::ConfirmReplace => Icon::SwitchTo,
        Item::ShutDownGuest => Icon::Power,
        Item::PowerOffGuest | Item::ConfirmPowerOff => Icon::Plug,
        Item::Settings(_) => Icon::Settings,
        Item::Vm(_) => Icon::Display,
        Item::Back => Icon::Back,
        Item::Cancel => Icon::Cancel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, name: &str, class: Class, running: bool) -> VmEntry {
        VmEntry {
            id: id.to_owned(),
            name: name.to_owned(),
            class,
            running,
        }
    }

    fn xp() -> VmEntry {
        entry("xp", "Windows XP", Class::Primary, true)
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

    struct Case {
        name: &'static str,
        foreground: Option<&'static str>,
        vms: Vec<VmEntry>,
        keys: &'static [u32],
        outcome: Outcome,
        /// The title and items shown afterwards.
        title: &'static str,
        items: &'static [&'static str],
    }

    fn switch_to(vm: &str) -> Outcome {
        Outcome::Run(Action::SwitchTo { vm: vm.to_owned() })
    }

    const MAIN: &[&str] = &["Resume", "Switch to…", "Shut down guest", "Power off guest"];

    /// Presses each case's keys on a fresh menu, then checks the last
    /// outcome and what the menu shows.
    fn check(cases: Vec<Case>) {
        for case in cases {
            let mut menu = Menu::new(case.foreground, &case.vms);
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
                foreground: Some("xp"),
                vms: vec![xp(), blank(false)],
                keys: &[],
                outcome: Outcome::Stay,
                title: "Backplane",
                items: MAIN,
            },
            Case {
                name: "without another VM there is nothing to switch to",
                foreground: Some("xp"),
                vms: vec![xp()],
                keys: &[],
                outcome: Outcome::Stay,
                title: "Backplane",
                items: &["Resume", "Shut down guest", "Power off guest"],
            },
            Case {
                name: "without a foreground VM there is no guest to act on",
                foreground: None,
                vms: vec![blank(false)],
                keys: &[],
                outcome: Outcome::Stay,
                title: "Backplane",
                items: &["Resume", "Switch to…"],
            },
            Case {
                name: "Resume closes",
                foreground: Some("xp"),
                vms: vec![xp()],
                keys: &[KEY_ENTER],
                outcome: Outcome::Close,
                title: "Backplane",
                items: &["Resume", "Shut down guest", "Power off guest"],
            },
            Case {
                name: "Escape on the main page closes",
                foreground: Some("xp"),
                vms: vec![xp()],
                keys: &[KEY_ESC],
                outcome: Outcome::Close,
                title: "Backplane",
                items: &["Resume", "Shut down guest", "Power off guest"],
            },
            Case {
                name: "Down wraps to the top",
                foreground: Some("xp"),
                vms: vec![xp()],
                keys: &[KEY_DOWN, KEY_DOWN, KEY_DOWN, KEY_ENTER],
                outcome: Outcome::Close,
                title: "Backplane",
                items: &["Resume", "Shut down guest", "Power off guest"],
            },
            Case {
                name: "other keys do nothing",
                foreground: Some("xp"),
                vms: vec![xp()],
                keys: &[30, 57],
                outcome: Outcome::Stay,
                title: "Backplane",
                items: &["Resume", "Shut down guest", "Power off guest"],
            },
        ]);
    }

    #[test]
    fn switching() {
        check(vec![
            Case {
                name: "Switch to lists the other VMs",
                foreground: Some("xp"),
                vms: vec![blank(false), xp(), win7()],
                keys: &[KEY_DOWN, KEY_ENTER],
                outcome: Outcome::Stay,
                title: "Switch to",
                items: &["Blank (not running)", "Windows 7 (not running)", "Back"],
            },
            Case {
                name: "choosing a portable VM switches to it",
                foreground: Some("xp"),
                vms: vec![blank(false), xp()],
                keys: &[KEY_DOWN, KEY_ENTER, KEY_ENTER],
                outcome: switch_to("blank"),
                title: "Switch to",
                items: &["Blank (not running)", "Back"],
            },
            Case {
                name: "choosing a running primary VM needs no confirming",
                foreground: Some("blank"),
                vms: vec![blank(true), xp()],
                keys: &[KEY_DOWN, KEY_ENTER, KEY_ENTER],
                outcome: switch_to("xp"),
                title: "Switch to",
                items: &["Windows XP", "Back"],
            },
            Case {
                name: "choosing a stopped primary VM asks first",
                foreground: Some("xp"),
                vms: vec![xp(), win7()],
                keys: &[KEY_DOWN, KEY_ENTER, KEY_ENTER],
                outcome: Outcome::Stay,
                title: "Shut down Windows XP to start Windows 7?",
                items: &["Cancel", "Shut down and switch"],
            },
            Case {
                name: "confirming replaces the primary VM",
                foreground: Some("xp"),
                vms: vec![xp(), win7()],
                keys: &[KEY_DOWN, KEY_ENTER, KEY_ENTER, KEY_DOWN, KEY_ENTER],
                outcome: switch_to("win7"),
                title: "Shut down Windows XP to start Windows 7?",
                items: &["Cancel", "Shut down and switch"],
            },
            Case {
                name: "a stopped primary VM starts without asking when none runs",
                foreground: Some("blank"),
                vms: vec![
                    blank(true),
                    entry("xp", "Windows XP", Class::Primary, false),
                ],
                keys: &[KEY_DOWN, KEY_ENTER, KEY_ENTER],
                outcome: switch_to("xp"),
                title: "Switch to",
                items: &["Windows XP (not running)", "Back"],
            },
            Case {
                name: "Escape from the confirmation returns to Switch to",
                foreground: Some("xp"),
                vms: vec![xp(), win7()],
                keys: &[KEY_DOWN, KEY_ENTER, KEY_ENTER, KEY_ESC],
                outcome: Outcome::Stay,
                title: "Switch to",
                items: &["Windows 7 (not running)", "Back"],
            },
            Case {
                name: "Back returns to the main page",
                foreground: Some("xp"),
                vms: vec![xp(), blank(false)],
                keys: &[KEY_DOWN, KEY_ENTER, KEY_DOWN, KEY_ENTER],
                outcome: Outcome::Stay,
                title: "Backplane",
                items: MAIN,
            },
        ]);
    }

    #[test]
    fn power_off() {
        check(vec![
            Case {
                name: "Shut down guest names the foreground VM",
                foreground: Some("xp"),
                vms: vec![xp(), blank(false)],
                keys: &[KEY_DOWN, KEY_DOWN, KEY_ENTER],
                outcome: Outcome::Run(Action::ShutDownGuest {
                    vm: "xp".to_owned(),
                }),
                title: "Backplane",
                items: MAIN,
            },
            Case {
                name: "Power off guest asks first",
                foreground: Some("xp"),
                vms: vec![xp(), blank(false)],
                keys: &[KEY_UP, KEY_ENTER],
                outcome: Outcome::Stay,
                title: "Power off the guest now?",
                items: &["Cancel", "Power off"],
            },
            Case {
                name: "confirming powers off the foreground VM",
                foreground: Some("xp"),
                vms: vec![xp(), blank(false)],
                keys: &[KEY_UP, KEY_ENTER, KEY_DOWN, KEY_KPENTER],
                outcome: Outcome::Run(Action::PowerOffGuest {
                    vm: "xp".to_owned(),
                }),
                title: "Power off the guest now?",
                items: &["Cancel", "Power off"],
            },
            Case {
                name: "Cancel returns to the main page",
                foreground: Some("xp"),
                vms: vec![xp(), blank(false)],
                keys: &[KEY_UP, KEY_ENTER, KEY_ENTER],
                outcome: Outcome::Stay,
                title: "Backplane",
                items: MAIN,
            },
        ]);
    }

    #[test]
    fn settings() {
        check(vec![
            Case {
                name: "the management VM is an item of its own",
                foreground: Some("xp"),
                vms: vec![xp(), blank(false), manager(false)],
                keys: &[],
                outcome: Outcome::Stay,
                title: "Backplane",
                items: &[
                    "Resume",
                    "Switch to…",
                    "Shut down guest",
                    "Power off guest",
                    "Settings",
                ],
            },
            Case {
                name: "Switch to leaves out the management VM",
                foreground: Some("xp"),
                vms: vec![xp(), blank(false), manager(false)],
                keys: &[KEY_DOWN, KEY_ENTER],
                outcome: Outcome::Stay,
                title: "Switch to",
                items: &["Blank (not running)", "Back"],
            },
            Case {
                name: "Settings switches to the management VM",
                foreground: Some("xp"),
                vms: vec![xp(), blank(false), manager(false)],
                keys: &[KEY_UP, KEY_ENTER],
                outcome: switch_to("manager"),
                title: "Backplane",
                items: &[
                    "Resume",
                    "Switch to…",
                    "Shut down guest",
                    "Power off guest",
                    "Settings",
                ],
            },
            Case {
                name: "with only the management VM besides, there is nothing to switch to",
                foreground: Some("xp"),
                vms: vec![xp(), manager(true)],
                keys: &[],
                outcome: Outcome::Stay,
                title: "Backplane",
                items: &["Resume", "Shut down guest", "Power off guest", "Settings"],
            },
            Case {
                name: "Settings is not offered from the management VM",
                foreground: Some("manager"),
                vms: vec![xp(), manager(true)],
                keys: &[],
                outcome: Outcome::Stay,
                title: "Backplane",
                items: &["Resume", "Switch to…", "Shut down guest", "Power off guest"],
            },
        ]);
    }
}
