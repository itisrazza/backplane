//! Requests from `backplanectl` to `backplaned`, and its replies. Each request
//! gets exactly one reply.
//!
//! This stands in for the management VM's control API until that exists.

pub use backplane_config::UsbId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    /// List the host's USB devices and where each one is.
    ListUsb,
    /// Move a USB device, by its port path, to a running portable VM.
    Redirect { device: String, vm: String },
    /// Return a redirected USB device to the primary VM.
    Return { device: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    Done,
    Usb { devices: Vec<UsbEntry> },
    Failed { reason: String },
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
