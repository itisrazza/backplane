//! The interrupt menu's state and keyboard handling. Drawing is in `screen`.

// evdev keycodes the menu responds to.
const KEY_ESC: u32 = 1;
const KEY_ENTER: u32 = 28;
const KEY_KPENTER: u32 = 96;
const KEY_UP: u32 = 103;
const KEY_DOWN: u32 = 108;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    ShutDownGuest,
    PowerOffGuest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    Close,
    Run(Action),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Item {
    Resume,
    ShutDownGuest,
    PowerOffGuest,
    Cancel,
    ConfirmPowerOff,
}

impl Item {
    fn label(self) -> &'static str {
        match self {
            Item::Resume => "Resume",
            Item::ShutDownGuest => "Shut down guest",
            Item::PowerOffGuest => "Power off guest",
            Item::Cancel => "Cancel",
            Item::ConfirmPowerOff => "Power off",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Main,
    ConfirmPowerOff,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Page::Main => "Backplane",
            Page::ConfirmPowerOff => "Power off the guest now?",
        }
    }

    fn items(self) -> &'static [Item] {
        match self {
            Page::Main => &[Item::Resume, Item::ShutDownGuest, Item::PowerOffGuest],
            Page::ConfirmPowerOff => &[Item::Cancel, Item::ConfirmPowerOff],
        }
    }
}

/// What the menu shows, for drawing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub title: &'static str,
    pub items: Vec<&'static str>,
    pub selected: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    page: Page,
    selected: usize,
}

impl Menu {
    pub fn new() -> Self {
        Self::on(Page::Main)
    }

    fn on(page: Page) -> Self {
        Self { page, selected: 0 }
    }

    pub fn view(&self) -> View {
        View {
            title: self.page.title(),
            items: self.page.items().iter().map(|item| item.label()).collect(),
            selected: self.selected,
        }
    }

    /// Handles a key press, given as an evdev keycode.
    pub fn press(&mut self, code: u32) -> Outcome {
        let count = self.page.items().len();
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
            KEY_ENTER | KEY_KPENTER => self.choose(self.page.items()[self.selected]),
            _ => Outcome::Stay,
        }
    }

    fn back(&mut self) -> Outcome {
        match self.page {
            Page::Main => Outcome::Close,
            Page::ConfirmPowerOff => {
                *self = Self::on(Page::Main);
                Outcome::Stay
            }
        }
    }

    fn choose(&mut self, item: Item) -> Outcome {
        match item {
            Item::Resume => Outcome::Close,
            Item::ShutDownGuest => Outcome::Run(Action::ShutDownGuest),
            Item::PowerOffGuest => {
                *self = Self::on(Page::ConfirmPowerOff);
                Outcome::Stay
            }
            Item::Cancel => self.back(),
            Item::ConfirmPowerOff => Outcome::Run(Action::PowerOffGuest),
        }
    }
}
