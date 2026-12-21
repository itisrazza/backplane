//! Requests from `backplaned` (or `displayd`, for its display) to a `vm`
//! process, and its replies. Each request gets exactly one reply.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// Press the guest's ACPI power button.
    PowerDown,
    /// Hard reset the guest.
    Reset,
    /// Stop the guest immediately.
    PowerOff,
    /// Open a peer-to-peer D-Bus display connection to the guest. The reply
    /// carries the socket as a file descriptor.
    OpenDisplay,
    /// Pass a host USB device through to the guest. `device` names it in later
    /// requests: the device's port path, such as `1-8`.
    AttachUsb {
        device: String,
        bus: u8,
        address: u8,
    },
    /// Take a passed-through USB device away from the guest.
    DetachUsb { device: String },
    /// List the USB devices passed through to the guest.
    ListUsb,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    Done,
    /// The display socket is attached as the message's only file descriptor.
    Display,
    /// The port paths of the USB devices passed through to the guest.
    Usb {
        devices: Vec<String>,
    },
    Failed {
        reason: String,
    },
}
