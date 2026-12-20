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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    Done,
    /// The display socket is attached as the message's only file descriptor.
    Display,
    Failed {
        reason: String,
    },
}
