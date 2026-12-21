use std::{
    collections::BTreeSet,
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
};

use backplane_protocol::vm::{Reply, Request};
use backplane_qmp::Qmp;
use tracing::{error, info};

use crate::qemu;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Qmp(#[from] backplane_qmp::Error),
    #[error("failed to create the display socket")]
    Socket(#[source] io::Error),
}

/// Carries out requests on the guest.
pub struct Control {
    qmp: Qmp,
    /// The port paths of the USB devices passed through.
    usb: BTreeSet<String>,
}

impl Control {
    pub fn new(qmp: Qmp) -> Self {
        Self {
            qmp,
            usb: BTreeSet::new(),
        }
    }

    /// Carries out `request`, returning the reply and any descriptor to send
    /// with it.
    pub fn handle(&mut self, request: &Request) -> (Reply, Option<OwnedFd>) {
        match self.perform(request) {
            Ok(result) => {
                info!(?request, "request done");
                result
            }
            Err(error) => {
                let reason = backplane_service::display_chain(&error);
                error!(?request, error = reason, "request failed");
                (Reply::Failed { reason }, None)
            }
        }
    }

    fn perform(&mut self, request: &Request) -> Result<(Reply, Option<OwnedFd>), Error> {
        match request {
            Request::PowerDown => self.qmp.system_powerdown()?,
            Request::Reset => self.qmp.system_reset()?,
            Request::PowerOff => self.qmp.quit()?,
            Request::OpenDisplay => {
                let (ours, theirs) = UnixStream::pair().map_err(Error::Socket)?;
                self.qmp.add_dbus_display_client(theirs.as_fd())?;
                return Ok((Reply::Display, Some(ours.into())));
            }
            Request::AttachUsb {
                device,
                bus,
                address,
            } => {
                self.qmp
                    .add_usb_host(&usb_device_id(device), qemu::USB_BUS, *bus, *address)?;
                self.usb.insert(device.clone());
            }
            Request::DetachUsb { device } => {
                self.qmp.device_del(&usb_device_id(device))?;
                self.usb.remove(device);
            }
            Request::ListUsb => {
                let devices = self.usb.iter().cloned().collect();
                return Ok((Reply::Usb { devices }, None));
            }
        }
        Ok((Reply::Done, None))
    }
}

/// QEMU's id for a passed-through USB device. Port paths such as `1-8.2` are
/// valid in QEMU ids once they start with a letter.
fn usb_device_id(port: &str) -> String {
    format!("usb-host-{port}")
}
