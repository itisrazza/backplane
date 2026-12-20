use std::{
    io,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    time::Duration,
};

use backplane_protocol::{
    self as protocol, Connection, Received,
    display::{Action, Update},
};
use backplane_service::display_chain;
use tracing::{debug, info, warn};

/// How often to try reaching `backplaned` while it is not there.
pub const RETRY: Duration = Duration::from_millis(500);

/// The connection to `backplaned`. displayd starts before it and outlives its
/// restarts, so the connection is made, and remade, whenever it can be.
pub struct Control {
    socket: PathBuf,
    connection: Option<Connection>,
}

impl Control {
    pub fn new(socket: PathBuf) -> Self {
        Self {
            socket,
            connection: None,
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connection.is_some()
    }

    /// Tries to connect if not connected.
    pub fn reconnect(&mut self) {
        if self.connection.is_some() {
            return;
        }
        match UnixStream::connect(&self.socket) {
            Ok(stream) => {
                info!(socket = %self.socket.display(), "connected to backplaned");
                self.connection = Some(Connection::new(stream));
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                debug!(socket = %self.socket.display(), "backplaned is not there yet");
            }
            Err(error) => {
                warn!(socket = %self.socket.display(), %error, "failed to connect to backplaned");
            }
        }
    }

    /// Reads the next update. Returns `None` if the connection was lost.
    pub fn receive(&mut self) -> Option<Received<Update>> {
        let connection = self.connection.as_mut()?;
        match connection.receive::<Update>() {
            Ok(received) => Some(received),
            Err(protocol::Error::Closed) => {
                warn!("backplaned disconnected");
                self.connection = None;
                None
            }
            Err(error) => {
                warn!(error = %display_chain(&error), "lost backplaned");
                self.connection = None;
                None
            }
        }
    }

    /// Sends a menu choice. A failure is logged: the menu keeps working, and
    /// the connection is remade.
    pub fn send(&mut self, action: Action) {
        let Some(connection) = self.connection.as_mut() else {
            warn!(?action, "backplaned is not connected; dropping menu action");
            return;
        };
        match connection.send(&action, &[]) {
            Ok(()) => info!(?action, "menu action sent to backplaned"),
            Err(error) => {
                warn!(?action, error = %display_chain(&error), "failed to send menu action");
                self.connection = None;
            }
        }
    }

    pub fn fd(&self) -> Option<BorrowedFd<'_>> {
        self.connection.as_ref().map(AsFd::as_fd)
    }
}
