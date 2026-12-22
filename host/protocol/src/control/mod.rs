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
    /// Move a USB device, by its port path, to a running portable VM.
    Redirect {
        device: String,
        vm: String,
    },
    /// Return a redirected USB device to the primary VM.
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbEntry {
    /// The port path, such as `1-8`, which names the device in requests.
    pub device: String,
    pub id: UsbId,
    pub name: Option<String>,
    pub assignment: Assignment,
    /// The VM the device is meant to be in, if any.
    pub owner: Option<String>,
    /// Whether the device is passed through to `owner`. False when attaching
    /// it failed.
    pub attached: bool,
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
    /// Redirected by hand to a portable VM.
    Redirected,
}
