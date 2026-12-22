//! The System page and the top bar: the host's information, activity, storage and events.
#![allow(
    clippy::needless_pass_by_value,
    reason = "a stub until the page goes live"
)]

use backplane_protocol::control::system;

use super::Link;
use crate::Manager;

/// Wires the page's callbacks to send their requests on `link`.
pub(super) fn connect(_manager: &Manager, _link: &Link) {}

/// Empties what the page shows live, until `backplaned` sends it.
pub(super) fn clear(_manager: &Manager) {}

pub(super) fn show(_weak: &slint::Weak<Manager>, update: system::Update) {
    match update {}
}

pub(super) fn replied(
    _weak: &slint::Weak<Manager>,
    _request: system::Request,
    reply: system::Reply,
) {
    match reply {}
}

/// What `request` asked for, after "Could not".
pub(super) fn describe(request: &system::Request) -> String {
    match *request {}
}
