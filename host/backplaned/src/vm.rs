use std::{
    io,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
    thread,
    time::{Duration, Instant},
};

use backplane_protocol::{
    self as protocol, Connection, Received,
    vm::{Reply, Request},
};
use tracing::{info, warn};

/// How long a VM's `vm` process has to open its control socket.
const START_TIMEOUT: Duration = Duration::from_secs(15);
const START_RETRY: Duration = Duration::from_millis(200);

/// How long to wait for `vm` to answer a request.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to run systemctl to start {unit}")]
    Systemctl {
        unit: String,
        #[source]
        source: io::Error,
    },
    #[error("systemctl could not start {unit} ({status})")]
    StartFailed { unit: String, status: ExitStatus },
    #[error("vm for {id} did not open {path} within {START_TIMEOUT:?}")]
    StartTimeout {
        id: String,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to reach the running vm for {id} at {path}")]
    Reconnect {
        id: String,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to configure the connection to vm {id}")]
    Configure {
        id: String,
        #[source]
        source: io::Error,
    },
    #[error("request to vm {id} failed")]
    Protocol {
        id: String,
        #[source]
        source: protocol::Error,
    },
    #[error("vm {id} refused {request:?}: {reason}")]
    Refused {
        id: String,
        request: Request,
        reason: String,
    },
    #[error("vm {id} answered {request:?} with {reply:?}")]
    UnexpectedReply {
        id: String,
        request: Request,
        reply: Reply,
    },
}

/// A running VM, through the control socket of its `vm` process.
pub struct RunningVm {
    pub id: String,
    control: Connection,
}

impl RunningVm {
    /// Starts the VM's systemd unit, if it is not already running, and
    /// connects to its `vm` process.
    pub fn start(id: &str, runtime_dir: &Path) -> Result<Self, Error> {
        let unit = format!("backplane-vm@{id}.service");
        let status = Command::new("systemctl")
            .args(["--user", "start", &unit])
            .status()
            .map_err(|source| Error::Systemctl {
                unit: unit.clone(),
                source,
            })?;
        if !status.success() {
            return Err(Error::StartFailed { unit, status });
        }
        info!(unit, "VM unit started");

        let path = protocol::vm_socket(runtime_dir, id);
        let stream = connect(&path).map_err(|source| Error::StartTimeout {
            id: id.to_owned(),
            path: path.clone(),
            source,
        })?;
        Self::from_stream(id, &path, stream)
    }

    /// Connects to the VM's `vm` process if it is already running, as it is
    /// when `backplaned` restarts. Returns `None` if it is not.
    pub fn reconnect(id: &str, runtime_dir: &Path) -> Result<Option<Self>, Error> {
        let path = protocol::vm_socket(runtime_dir, id);
        match UnixStream::connect(&path) {
            Ok(stream) => Self::from_stream(id, &path, stream).map(Some),
            // A socket left behind by a vm that was killed refuses connections.
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                Ok(None)
            }
            Err(source) => Err(Error::Reconnect {
                id: id.to_owned(),
                path,
                source,
            }),
        }
    }

    fn from_stream(id: &str, path: &Path, stream: UnixStream) -> Result<Self, Error> {
        stream
            .set_read_timeout(Some(REPLY_TIMEOUT))
            .map_err(|source| Error::Configure {
                id: id.to_owned(),
                source,
            })?;
        info!(id, socket = %path.display(), "connected to vm");
        Ok(Self {
            id: id.to_owned(),
            control: Connection::new(stream),
        })
    }

    pub fn request(&mut self, request: Request) -> Result<(), Error> {
        let received = self.send(request.clone())?;
        match received.message {
            Reply::Done => Ok(()),
            reply => Err(self.unexpected(request, reply)),
        }
    }

    /// The port paths of the USB devices passed through to the guest.
    pub fn list_usb(&mut self) -> Result<Vec<String>, Error> {
        let received = self.send(Request::ListUsb)?;
        match received.message {
            Reply::Usb { devices } => Ok(devices),
            reply => Err(self.unexpected(Request::ListUsb, reply)),
        }
    }

    pub fn open_display(&mut self) -> Result<OwnedFd, Error> {
        let received = self.send(Request::OpenDisplay)?;
        match (received.message, received.fds.into_iter().next()) {
            (Reply::Display, Some(fd)) => Ok(fd),
            (reply, _) => Err(self.unexpected(Request::OpenDisplay, reply)),
        }
    }

    /// Handles the connection becoming readable outside a request, which
    /// means `vm` has gone. Returns whether the VM is still running.
    pub fn check(&mut self) -> bool {
        match self.control.receive::<Reply>() {
            Err(protocol::Error::Closed) => false,
            Ok(received) => {
                warn!(id = self.id, reply = ?received.message, "ignoring a late reply from vm");
                true
            }
            Err(error) => {
                warn!(id = self.id, error = %backplane_service::display_chain(&error), "lost vm");
                false
            }
        }
    }

    fn send(&mut self, request: Request) -> Result<Received<Reply>, Error> {
        let protocol_error = |source| Error::Protocol {
            id: self.id.clone(),
            source,
        };
        self.control.send(&request, &[]).map_err(protocol_error)?;
        let received = self.control.receive::<Reply>().map_err(protocol_error)?;
        match received.message {
            Reply::Failed { reason } => Err(Error::Refused {
                id: self.id.clone(),
                request,
                reason,
            }),
            _ => Ok(received),
        }
    }

    fn unexpected(&self, request: Request, reply: Reply) -> Error {
        Error::UnexpectedReply {
            id: self.id.clone(),
            request,
            reply,
        }
    }
}

impl AsFd for RunningVm {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.control.as_fd()
    }
}

/// Connects to `path`, waiting for `vm` to create it.
fn connect(path: &Path) -> io::Result<UnixStream> {
    let deadline = Instant::now() + START_TIMEOUT;
    loop {
        match UnixStream::connect(path) {
            Ok(stream) => return Ok(stream),
            Err(error) if Instant::now() >= deadline => return Err(error),
            Err(_) => thread::sleep(START_RETRY),
        }
    }
}
