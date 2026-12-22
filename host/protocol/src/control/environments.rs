//! The Environments page: what each VM is made of, beyond its state.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// Change what a VM is made of, from the next time it starts.
    Configure {
        vm: String,
        configuration: Configuration,
    },
    /// Make a primary VM the one that starts when the machine does.
    SetDefault { vm: String },
}

/// The part of a VM's definition a client may change. The rest names files on
/// the host or arguments for QEMU, which the control API does not take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Configuration {
    /// Guest memory in MiB.
    pub memory: u32,
    pub machine: Machine,
    pub display: Display,
    /// None for no network adapter.
    pub network: Option<NicModel>,
    /// Whether it starts when Backplane does, for a portable VM.
    pub autostart: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Update {}

/// What a VM is made of, as the Environments page shows it: its definition,
/// and when it last started and stopped.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Details {
    pub machine: Machine,
    /// Guest memory in MiB.
    pub memory: u32,
    pub display: Display,
    pub rtc: Rtc,
    pub disks: Vec<Disk>,
    /// The disc image given to QEMU with `-cdrom` in the extra arguments.
    pub cdrom: Option<String>,
    /// The network adapter, on QEMU's user-mode network. None for no adapter.
    pub network: Option<NicModel>,
    /// The sound card. Its output goes nowhere yet.
    pub audio: Option<AudioModel>,
    pub kernel: Option<Kernel>,
    /// Whether it starts when Backplane does, for a portable VM.
    pub autostart: bool,
    /// How the agent inside the guest reaches Backplane. None for no guest
    /// services.
    pub guest_services: Option<GuestServices>,
    pub extra_args: Vec<String>,
    /// When its current or last run started, if backplaned saw it start.
    pub started: Option<SystemTime>,
    /// When it last stopped, if backplaned saw it stop.
    pub stopped: Option<SystemTime>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Machine {
    /// i440FX with PIIX, 32-bit.
    #[default]
    Pc,
    /// Q35 with ICH9, 64-bit.
    Q35,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Display {
    #[default]
    Std,
    Cirrus,
    Bochs,
    VirtioGpu,
}

/// What the guest's real-time clock counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rtc {
    #[default]
    Localtime,
    Utc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Disk {
    pub path: String,
    pub interface: DiskInterface,
    /// The disk's size as the guest sees it: a qcow2 image's virtual size,
    /// or any other file's length. None when it could not be read.
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiskInterface {
    #[default]
    Ide,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NicModel {
    Rtl8139,
    Ne2kIsa,
    E1000,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AudioModel {
    Sb16,
    Ac97,
}

/// How guest services inside a primary VM reach Backplane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuestServices {
    Vsock,
    /// An emulated serial port, COM2, for guests with no vsock driver.
    Serial,
}

/// A Linux kernel that QEMU boots directly, without firmware.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kernel {
    pub image: String,
    pub initrd: Option<String>,
    pub command_line: Option<String>,
}
