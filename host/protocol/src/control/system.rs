//! The System page and the top bar: the host's information, activity, storage,
//! displays and events.

use serde::{Deserialize, Serialize};

use crate::display;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Request {
    /// Set the host's output volume, in percent, up to 100.
    SetVolume {
        level: u8,
    },
    SetMute {
        muted: bool,
    },
    /// Shut every VM down, then the host.
    ShutDownHost,
    /// Shut every VM down, then restart the host.
    RestartHost,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Reply {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Update {
    Information(Box<Information>),
    Activity(Box<Activity>),
    Storage(Storage),
    Power(Power),
    Clock(Clock),
    /// The host's screens, as `displayd` reports them.
    Displays(Vec<display::Output>),
    /// The host's output volume, or none when it has no sound output.
    Volume(Option<display::Volume>),
}

/// The machine Backplane runs on, and Backplane itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Information {
    pub machine: Machine,
    pub backplane: Backplane,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub vendor: String,
    pub model: String,
    pub processor: String,
    pub cores: u32,
    pub threads: u32,
    /// In bytes.
    pub memory: u64,
    pub firmware: Firmware,
    /// The firmware's version, as the vendor gives it.
    pub firmware_version: String,
    /// The host's operating system, such as NixOS 25.11.
    pub os: String,
    /// The host kernel's release, such as 6.12.4.
    pub kernel: String,
    /// Whether `/dev/kvm` is there.
    pub kvm: bool,
    pub virtualization: Option<Virtualization>,
    /// Seconds since the host booted.
    pub uptime: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Firmware {
    Uefi,
    Bios,
}

/// The processor's virtualisation extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Virtualization {
    IntelVtx,
    AmdV,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Backplane {
    pub version: String,
    /// Seconds since `backplaned` started.
    pub uptime: u64,
    /// The environments defined and running, not counting the management VM.
    pub defined: u32,
    pub running: u32,
}

/// What uses the host's processors and memory, sampled every second.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    /// Each processor's time over the last second, as shares of it.
    pub processors: Vec<Split<f32>>,
    /// In bytes, as are the memory figures beneath.
    pub memory_total: u64,
    pub memory_used: Split<u64>,
    pub swap_total: u64,
    pub swap_used: Split<u64>,
    /// The load averages over 1, 5 and 15 minutes.
    pub load: [f32; 3],
    /// Seconds since the host booted.
    pub uptime: u64,
    /// Each running VM, then Backplane's own services.
    pub groups: Vec<Group>,
}

/// Something split between the environments, Backplane's services, and the
/// rest of the host: its kernel and anything else running there.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Split<T> {
    pub environments: T,
    pub backplane: T,
    pub host: T,
}

/// A running VM or Backplane's services, and their processes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub kind: GroupKind,
    pub usage: Usage,
    pub processes: Vec<Process>,
    /// The group's processor use over the last minute, a sample a second,
    /// oldest first.
    pub cpu_history: Vec<f32>,
    /// Its memory over the same samples, in bytes.
    pub memory_history: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum GroupKind {
    Environment { id: String },
    Backplane,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub state: ProcessState,
    pub usage: Usage,
}

/// What a process or group used over the last second.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Usage {
    /// Processor time, in shares of one processor.
    pub cpu: f32,
    /// In bytes.
    pub memory: u64,
    /// Bytes read from and written to storage, a second.
    pub disk: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessState {
    Running,
    Sleeping,
    /// Waiting on storage, uninterruptibly.
    Waiting,
    Stopped,
    Zombie,
    Idle,
    Other,
}

/// The filesystem holding the VMs, and their disks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Storage {
    /// In bytes, as are the sizes beneath.
    pub total: u64,
    pub used: u64,
    /// What `backplaned` can still write.
    pub available: u64,
    pub vms: Vec<VmStorage>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VmStorage {
    pub name: String,
    pub disks: Vec<DiskFile>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiskFile {
    /// The file's name, without its directory.
    pub name: String,
    /// The space it takes on disk, or none if it could not be read.
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Power {
    /// Every battery taken together, if the machine has any.
    pub battery: Option<Battery>,
    /// The screen's brightness, from 0 to 1, if the host can tell.
    pub brightness: Option<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Battery {
    /// From 0 to 1.
    pub charge: f32,
    pub status: BatteryStatus,
    /// Seconds until full when charging, or until empty when discharging,
    /// if the batteries report their power.
    pub remaining: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BatteryStatus {
    Charging,
    Discharging,
    Full,
    /// On mains power, but holding its charge.
    NotCharging,
    Unknown,
}

/// The host's time zone, which the management VM has no data for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clock {
    /// Seconds east of UTC, now.
    pub utc_offset: i32,
}
