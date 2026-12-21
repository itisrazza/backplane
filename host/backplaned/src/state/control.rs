//! Answering backplanectl.

use std::mem;

use backplane_protocol::{
    self as protocol, Connection,
    control::{Reply, Request},
};
use backplane_service::display_chain;
use tracing::{info, warn};

use super::State;

impl State {
    /// Answers the backplanectl connections that are readable, dropping
    /// those that have gone.
    pub(super) fn serve_controls(&mut self, readable: &[bool]) {
        let mut controls = mem::take(&mut self.controls);
        let mut index = 0;
        controls.retain_mut(|control| {
            let is_readable = readable.get(index).copied().unwrap_or(false);
            index += 1;
            !is_readable || self.answer(control)
        });
        self.controls.append(&mut controls);
    }

    /// Answers one request. Returns whether to keep the connection.
    fn answer(&mut self, control: &mut Connection) -> bool {
        let request = match control.receive::<Request>() {
            Ok(received) => received.message,
            Err(protocol::Error::Closed) => return false,
            Err(error) => {
                warn!(error = %display_chain(&error), "dropping backplanectl");
                return false;
            }
        };
        info!(?request, "backplanectl request");
        let reply = self.perform_control(&request);
        match control.send(&reply, &[]) {
            Ok(()) => true,
            Err(error) => {
                warn!(error = %display_chain(&error), "failed to reply; dropping backplanectl");
                false
            }
        }
    }

    fn perform_control(&mut self, request: &Request) -> Reply {
        let result = match request {
            Request::ListUsb => {
                return Reply::Usb {
                    devices: self.usb_entries(),
                };
            }
            Request::Redirect { device, vm } => self.redirect_usb(device, vm),
            Request::Return { device } => self.return_usb(device),
        };
        match result {
            Ok(()) => Reply::Done,
            Err(error) => Reply::Failed {
                reason: display_chain(&error),
            },
        }
    }
}
