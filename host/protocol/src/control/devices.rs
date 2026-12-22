//! The Devices page: the host's devices beyond USB pass-through, and the rules for them.

use backplane_config::UsbId;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// Keep every USB device with this id on the host, or stop keeping them,
    /// by changing `[usb] keep` in the host settings.
    SetKept { id: UsbId, kept: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Update {
    /// The host's built-in hardware.
    BuiltIn(Box<BuiltIn>),
    /// What decides where each USB device goes, beyond the fixed policy:
    /// hubs, keyboards and mice stay on the host, and everything not kept
    /// goes to the primary VM.
    Rules(Rules),
}

/// The host's built-in hardware, each part absent if it was not found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuiltIn {
    pub disk: Option<Disk>,
    pub keyboard: Option<Input>,
    pub touchpad: Option<Input>,
    pub graphics: Option<Graphics>,
    pub sound: Option<Sound>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disk {
    /// The kernel's name for it, such as `nvme0n1`.
    pub device: String,
    pub model: Option<String>,
    pub bytes: u64,
    pub bus: DiskBus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiskBus {
    Nvme,
    Sata,
    Mmc,
    Virtio,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Input {
    pub name: String,
    pub bus: InputBus,
}

/// How an input device is connected, from the kernel's `BUS_*` numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputBus {
    Ps2,
    I2c,
    /// Synaptics RMI4, over `SMBus` or I²C.
    Rmi,
    Usb,
    Bluetooth,
    Other(u16),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Graphics {
    /// The adapter's name from the hardware database.
    pub name: Option<String>,
    /// Its PCI vendor and device ids.
    pub id: Option<PciId>,
    pub driver: Option<String>,
    pub outputs: Vec<Output>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PciId {
    pub vendor: u16,
    pub device: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Output {
    /// The connector, such as `eDP-1`.
    pub name: String,
    pub connected: bool,
    /// The preferred mode of what is connected, such as `1366x768`.
    pub mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sound {
    /// The card's name from the hardware database, or ALSA's.
    pub name: String,
    pub driver: Option<String>,
    /// The codecs on the card, such as `Realtek ALC257`.
    pub codecs: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    /// The devices listed under `[usb] keep` in the host settings.
    pub keep: Vec<KeptDevice>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptDevice {
    pub id: UsbId,
    /// Its name, while it is plugged in.
    pub name: Option<String>,
}
