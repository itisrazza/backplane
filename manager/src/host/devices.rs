//! The Devices page: the host's devices, where each is in use, and the rules for them.
#![allow(
    clippy::needless_pass_by_value,
    reason = "a stub until the page goes live"
)]

use backplane_protocol::control::{UsbEntry, devices};

use super::Link;
use crate::Manager;

/// Wires the page's callbacks to send their requests on `link`.
pub(super) fn connect(_manager: &Manager, _link: &Link) {}

/// Empties what the page shows live, until `backplaned` sends it.
pub(super) fn clear(_manager: &Manager) {}

pub(super) fn show(_weak: &slint::Weak<Manager>, update: devices::Update) {
    match update {}
}

/// Shows the host's USB devices and where each one is.
pub(super) fn show_usb(_weak: &slint::Weak<Manager>, _devices: Vec<UsbEntry>) {}

pub(super) fn replied(
    _weak: &slint::Weak<Manager>,
    _request: devices::Request,
    reply: devices::Reply,
) {
    match reply {}
}

/// What `request` asked for, after "Could not".
pub(super) fn describe(request: &devices::Request) -> String {
    match *request {}
}
