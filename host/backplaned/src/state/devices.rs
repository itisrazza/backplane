//! The Devices page's part of the control API, beyond USB pass-through in usb.rs.

#![allow(
    clippy::unused_self,
    reason = "a stub until the page goes live; remove once it uses self"
)]

use std::time::Instant;

use backplane_protocol::control::{Reply, Update, devices};

use super::State;

/// What the page's requests and ticks keep between them.
#[derive(Debug, Default)]
pub(super) struct Devices {}

impl State {
    pub(super) fn devices_request(&mut self, request: &devices::Request) -> Reply {
        match *request {}
    }

    /// The updates a client gets when it subscribes.
    pub(super) fn devices_updates(&self) -> Vec<Update> {
        Vec::new()
    }

    /// When [`Self::devices_tick`] next has work to do, if ever. The main loop
    /// wakes by then.
    pub(super) fn devices_next_tick(&self) -> Option<Instant> {
        None
    }

    /// Called on every pass of the main loop, at `now`; does nothing unless
    /// a tick is due.
    pub(super) fn devices_tick(&mut self, _now: Instant) {}
}
