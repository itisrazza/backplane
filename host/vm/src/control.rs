use std::{
    io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
};

use backplane_protocol::vm::{Reply, Request};
use backplane_qmp::Qmp;
use tracing::{error, info};

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Qmp(#[from] backplane_qmp::Error),
    #[error("failed to create the display socket")]
    Socket(#[source] io::Error),
}

/// Carries out `request`, returning the reply and any descriptor to send with it.
pub fn handle(request: &Request, qmp: &mut Qmp) -> (Reply, Option<OwnedFd>) {
    match perform(request, qmp) {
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

fn perform(request: &Request, qmp: &mut Qmp) -> Result<(Reply, Option<OwnedFd>), Error> {
    match request {
        Request::PowerDown => qmp.system_powerdown()?,
        Request::Reset => qmp.system_reset()?,
        Request::PowerOff => qmp.quit()?,
        Request::OpenDisplay => {
            let (ours, theirs) = UnixStream::pair().map_err(Error::Socket)?;
            qmp.add_dbus_display_client(theirs.as_fd())?;
            return Ok((Reply::Display, Some(ours.into())));
        }
    }
    Ok((Reply::Done, None))
}
