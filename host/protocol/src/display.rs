//! Messages between `displayd` and `backplaned`. Both directions are one-way:
//! `displayd` reports what the user chose, and `backplaned` says what to show.

use serde::{Deserialize, Serialize};

/// An interrupt menu choice, for the foreground VM. Sent by `displayd`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Action {
    ShutDownGuest,
    PowerOffGuest,
}

/// What `displayd` should show. Sent by `backplaned` when `displayd` connects
/// and whenever the foreground changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Update {
    /// Show this VM. Its display socket is attached as the only descriptor.
    Foreground { vm: String },
    /// No VM is running; show the splash.
    NoForeground,
}
