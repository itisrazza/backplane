//! Messages between `displayd` and `backplaned`. Both directions are one-way:
//! `displayd` reports what the user chose, and `backplaned` says what to show.

pub use backplane_config::Class;
use serde::{Deserialize, Serialize};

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
