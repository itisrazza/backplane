//! The System page's and top bar's part of the control API.

#![allow(
    clippy::unused_self,
    reason = "a stub until the page goes live; remove once it uses self"
)]

use std::time::Instant;

use backplane_protocol::control::{Reply, Update, system};

use super::State;

/// What the page's requests and ticks keep between them.
#[derive(Debug, Default)]
pub(super) struct System {}

impl State {
    pub(super) fn system_request(&mut self, request: &system::Request) -> Reply {
        match *request {}
    }

    /// The updates a client gets when it subscribes.
    pub(super) fn system_updates(&self) -> Vec<Update> {
        Vec::new()
    }

    /// When [`Self::system_tick`] next has work to do, if ever. The main loop
    /// wakes by then.
    pub(super) fn system_next_tick(&self) -> Option<Instant> {
        None
    }

    /// Called on every pass of the main loop, at `now`; does nothing unless
    /// a tick is due.
    pub(super) fn system_tick(&mut self, _now: Instant) {}
}
