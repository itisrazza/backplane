//! The Network page: the host's interfaces and how each environment reaches the network.
#![allow(
    clippy::needless_pass_by_value,
    reason = "a stub until the page goes live"
)]

use backplane_protocol::control::network;

use super::Link;
use crate::Manager;

/// Wires the page's callbacks to send their requests on `link`.
pub(super) fn connect(_manager: &Manager, _link: &Link) {}

/// Empties what the page shows live, until `backplaned` sends it.
pub(super) fn clear(_manager: &Manager) {}

pub(super) fn show(_weak: &slint::Weak<Manager>, update: network::Update) {
    match update {}
}

pub(super) fn replied(
    _weak: &slint::Weak<Manager>,
    _request: network::Request,
    reply: network::Reply,
) {
    match reply {}
}

/// What `request` asked for, after "Could not".
pub(super) fn describe(request: &network::Request) -> String {
    match *request {}
}
