//! Messages between `displayd` and `backplaned`. Both directions are one-way:
//! `displayd` reports the screens and what the user chose, and `backplaned`
//! says what to show.

pub use backplane_config::Class;
use serde::{Deserialize, Serialize};

/// What `displayd` sends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Report {
    /// Every display connector, sent when `displayd` connects.
    Screens {
        outputs: Vec<Output>,
    },
    Action(Action),
}

/// A display connector of the host's graphics card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Output {
    /// The kernel's name for it, such as `eDP-1` or `HDMI-A-1`.
    pub name: String,
    /// A laptop's built-in panel.
    pub internal: bool,
    pub connected: bool,
    /// Whether `displayd` draws on it.
    pub in_use: bool,
    /// Its physical size in millimetres, when the screen reports one.
    pub size_mm: Option<(u32, u32)>,
    /// The modes the screen offers, the preferred one marked.
    pub modes: Vec<Mode>,
    /// The mode `displayd` drives it at, if it is in use.
    pub current: Option<Mode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mode {
    pub width: u16,
    pub height: u16,
    /// In hertz.
    pub refresh: u32,
    pub preferred: bool,
}

/// An interrupt menu choice. Sent by `displayd`. Each names the VM it was made
/// for, so a choice made just before the foreground changed still reaches it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    /// Make this VM foreground, starting it if needed. Switching to a primary
    /// VM shuts down the running one first.
    SwitchTo {
        vm: String,
    },
    ShutDownGuest {
        vm: String,
    },
    PowerOffGuest {
        vm: String,
    },
}

/// A VM the menu can offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VmEntry {
    pub id: String,
    pub name: String,
    pub class: Class,
    pub running: bool,
}

/// What `displayd` should show. Sent by `backplaned` when `displayd` connects
/// and whenever it changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Update {
    /// Show this VM. Its display socket is attached as the only descriptor.
    Foreground { vm: String },
    /// No VM is running; show the splash.
    NoForeground,
    /// Every VM and whether it is running, for **Switch to…**.
    Vms { vms: Vec<VmEntry> },
}
