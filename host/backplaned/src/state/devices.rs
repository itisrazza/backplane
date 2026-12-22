//! The Devices page's part of the control API, beyond USB pass-through in usb.rs.

mod hardware;

use std::time::{Duration, Instant};

use backplane_config::edit;
use backplane_protocol::control::{
    Update,
    devices::{self, BuiltIn, KeptDevice, Rules},
};

use tracing::info;

use super::State;

/// How often the built-in hardware is read again while a client follows it,
/// to notice a display plugged in.
const RESCAN: Duration = Duration::from_secs(5);

/// What the page's requests and ticks keep between them.
#[derive(Debug, Default)]
pub(super) struct Devices {
    /// The built-in hardware as last published.
    built_in: Option<BuiltIn>,
    next_scan: Option<Instant>,
    /// The rules as last published.
    rules: Option<Rules>,
}

impl State {
    pub(super) fn devices_request(
        &mut self,
        request: &devices::Request,
    ) -> Result<(), edit::Error> {
        let devices::Request::SetKept { id, kept } = *request;
        edit::set_usb_kept(&self.home, id, kept)?;
        info!(%id, kept, "changed the USB devices the host keeps");
        self.keep.retain(|&listed| listed != id);
        if kept {
            self.keep.push(id);
        }
        self.reconcile_usb();
        Ok(())
    }

    /// The updates a client gets when it subscribes.
    pub(super) fn devices_updates(&self) -> Vec<Update> {
        vec![
            Update::Devices(devices::Update::BuiltIn(Box::new(hardware::read()))),
            Update::Devices(devices::Update::Rules(self.device_rules())),
        ]
    }

    /// When [`Self::devices_tick`] next has work to do, if ever. The main loop
    /// wakes by then.
    pub(super) fn devices_next_tick(&self) -> Option<Instant> {
        self.has_subscribers()
            .then(|| self.devices.next_scan.unwrap_or_else(Instant::now))
    }

    /// Called on every pass of the main loop, at `now`; does nothing unless
    /// a tick is due.
    pub(super) fn devices_tick(&mut self, now: Instant) {
        if !self.has_subscribers() || self.devices.next_scan.is_some_and(|due| now < due) {
            return;
        }
        self.devices.next_scan = Some(now + RESCAN);
        let built_in = hardware::read();
        let previous = self.devices.built_in.replace(built_in.clone());
        // Subscribing sent the first reading already.
        if previous.is_some_and(|previous| previous != built_in) {
            self.publish(&Update::Devices(devices::Update::BuiltIn(Box::new(
                built_in,
            ))));
        }
    }

    /// Publishes the rules if they have changed. Besides the settings, a
    /// kept device's name is known only while it is plugged in.
    pub(super) fn publish_device_rules(&mut self) {
        let rules = self.device_rules();
        if self.devices.rules.as_ref() == Some(&rules) {
            return;
        }
        self.devices.rules = Some(rules.clone());
        self.publish(&Update::Devices(devices::Update::Rules(rules)));
    }

    fn device_rules(&self) -> Rules {
        let name = |id| {
            self.usb
                .iter()
                .find(|tracked| tracked.device.id == id)
                .and_then(|tracked| tracked.device.name.clone())
        };
        Rules {
            keep: self
                .keep
                .iter()
                .map(|&id| KeptDevice { id, name: name(id) })
                .collect(),
        }
    }
}
