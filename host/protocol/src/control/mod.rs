//! The control API: requests to `backplaned`, its replies, and the updates it
//! pushes. The management VM speaks it over vsock, and `backplanectl` over the
//! control socket.
//!
//! Each request gets exactly one reply, in order. After
//! [`Request::Subscribe`], updates arrive between replies whenever what they
//! describe changes, so a client reads [`Message`]s and tells the two apart.
//!
//! Each page of the management UI beyond the VMs' state and USB has its own
//! module, with its own requests, replies and updates.

pub mod devices;
pub mod environments;
pub mod network;
pub mod system;

pub use backplane_config::{Class, UsbId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// Send updates from now on, starting with the current state.
    Subscribe,
    /// List every VM and its state.
    ListVms,
    /// Start a VM without showing it. Starting a primary VM shuts down the
    /// running one first; the new one is then shown once it starts.
    Start {
        vm: String,
    },
    /// Make a VM foreground, starting it if needed, as the interrupt menu's
    /// **Switch to…** does.
    SwitchTo {
        vm: String,
    },
    /// Press the guest's ACPI power button.
    ShutDown {
        vm: String,
    },
    /// Stop the guest immediately.
    PowerOff {
        vm: String,
    },
    /// Hard reset the guest.
    Reset {
        vm: String,
    },
    /// List the host's USB devices and where each one is.
    ListUsb,
    /// Move a USB device, by its port path, to a running VM other than the
    /// management VM, whatever the rules say. A hub takes every device behind
    /// it, including those plugged in later.
    Redirect {
        device: String,
        vm: String,
    },
    /// Send a redirected USB device back to where the rules put it.
    Return {
        device: String,
    },
    Environments(environments::Request),
    Devices(devices::Request),
    System(system::Request),
    Network(network::Request),
}

/// Anything `backplaned` sends a client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Message {
    Reply(Reply),
    Update(Update),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {
    Done,
    Vms { vms: Vec<VmStatus> },
    Usb { devices: Vec<UsbEntry> },
    Failed { reason: String },
    Environments(environments::Reply),
    Devices(devices::Reply),
    System(system::Reply),
    Network(network::Reply),
}

/// What changed, for a subscribed client. Each carries the whole new state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Update {
    Vms { vms: Vec<VmStatus> },
    Usb { devices: Vec<UsbEntry> },
    Environments(environments::Update),
    Devices(devices::Update),
    System(system::Update),
    Network(network::Update),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VmStatus {
    pub id: String,
    pub name: String,
    pub class: Class,
    pub running: bool,
    /// The VM that starts when the machine does.
    pub default: bool,
    pub details: environments::Details,
    /// The agent inside the guest, while it is connected.
    pub guest: Option<GuestStatus>,
}

/// The agent inside a guest, connected through
/// [guest services](crate::guest).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuestStatus {
    /// Its name and version, such as `Backplane Agent 0.1.0`.
    pub agent: String,
    /// The guest's operating system, such as `Linux 6.18.1`.
    pub os: String,
    /// Whether it answered its last heartbeat in time.
    pub responsive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbEntry {
    /// The port path, such as `1-8`, which names the device in requests.
    pub device: String,
    pub id: UsbId,
    pub name: Option<String>,
    pub kind: UsbKind,
    /// Where the device is, by the rules or by hand.
    pub assignment: Assignment,
    /// Where the rules alone put it, and so where it goes when returned.
    pub rule: Assignment,
    /// The redirected hub it goes with, by port path, when it is redirected
    /// only because it is behind one.
    pub through_hub: Option<String>,
    /// The VM the device is meant to be in, if any.
    pub owner: Option<String>,
    /// Whether the device is passed through to `owner`. False when attaching
    /// it failed. A hub is never passed through itself, so for a redirected
    /// hub this is true.
    pub attached: bool,
    /// Whether it runs at USB 3 speeds. Guests get USB 2 controllers, where
    /// it falls back to USB 2.
    pub super_speed: bool,
}

/// What a USB device is, as far as the rules go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UsbKind {
    /// Part of the host's USB controller; it cannot be redirected.
    RootHub,
    Hub,
    /// Has a keyboard or mouse interface.
    Input,
    Other,
}

/// Why a USB device is where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Assignment {
    /// Hubs stay on the host.
    Hub,
    /// Keyboards and mice stay on the host, which routes their input.
    Input,
    /// Listed in the host settings to stay on the host.
    Kept,
    /// Goes to the primary VM.
    Primary,
    /// Redirected by hand, itself or with the hub it is behind.
    Redirected,
}
