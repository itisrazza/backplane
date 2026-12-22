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
    ResetGuest {
        vm: String,
    },
    /// Shut every guest down, then the host.
    ShutDownHost,
    /// Shut every guest down, then restart the host.
    RestartHost,
    /// Join the saved Wi-Fi network with this SSID.
    JoinWifi {
        ssid: String,
    },
    SetWifi {
        enabled: bool,
    },
    /// Set the host's output volume, in percent.
    SetVolume {
        level: u8,
    },
    SetMute {
        muted: bool,
    },
}

/// A VM the menu can offer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VmEntry {
    pub id: String,
    pub name: String,
    pub class: Class,
    pub running: bool,
    /// Whether the guest's agent is linked and answering, so the guest offers
    /// the host's network, sound and battery itself.
    pub agent: bool,
}

/// The host's network, sound and battery, which the menu offers like a tray
/// for guests that cannot. Each is left out when the host cannot tell.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tray {
    pub network: Option<Network>,
    pub volume: Option<Volume>,
    pub battery: Option<Battery>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Network {
    pub connection: Option<Connection>,
    pub wifi_enabled: bool,
    /// Saved Wi-Fi networks in range, strongest first.
    pub wifi: Vec<WifiNetwork>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Connection {
    Wired,
    Wifi { ssid: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiNetwork {
    pub ssid: String,
    /// From 0 to 100.
    pub signal: u8,
    /// Whether it needs a password or other credentials.
    pub secured: bool,
    pub connected: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Volume {
    /// In percent; above 100 is amplified.
    pub level: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    /// In percent.
    pub charge: u8,
    pub charging: bool,
}

/// What `displayd` should show. Sent by `backplaned` when `displayd` connects
/// and whenever it changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Update {
    /// Show this VM. Its display socket is attached as the only descriptor.
    Foreground {
        vm: String,
    },
    /// No VM is running; show the splash.
    NoForeground,
    /// Every VM and whether it is running, for **Switch to…**.
    Vms {
        vms: Vec<VmEntry>,
    },
    Tray(Tray),
}
