//! The Environments page's part of the control API: what each VM is made of.

#![allow(
    clippy::unused_self,
    reason = "a stub until the page goes live; remove once it uses self"
)]

use backplane_config::Vm;
use backplane_protocol::control::{Reply, Update, environments};

use super::State;

/// What the Environments page's requests keep between them.
#[derive(Debug, Default)]
pub(super) struct Environments {}

impl State {
    pub(super) fn environments_request(&mut self, request: &environments::Request) -> Reply {
        match *request {}
    }

    /// The updates a client gets when it subscribes, beyond the VM list.
    pub(super) fn environments_updates(&self) -> Vec<Update> {
        Vec::new()
    }

    /// What `vm` is made of, for its entry in the VM list.
    pub(super) fn vm_details(&self, _vm: &Vm) -> environments::Details {
        environments::Details::default()
    }
}
