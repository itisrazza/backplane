//! Plumbing shared by the host services: logging, error reporting, signals,
//! and listening sockets.

use std::{
    fs,
    io::{self, IsTerminal, Read},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
};

use signal_hook::consts::{SIGINT, SIGTERM};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to create directory {path}")]
    CreateDir {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to remove stale socket {path}")]
    StaleSocket {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to listen on {path}")]
    Listen {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Sets up logging to stdout, filtered by `RUST_LOG` (default `info`), in
/// colour only on a terminal, so the journal gets plain text.
pub fn init_logging() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_ansi(io::stdout().is_terminal())
        .init();
}

/// Formats an error with all its causes, outermost first.
#[must_use]
pub fn display_chain(error: &dyn std::error::Error) -> String {
    std::iter::successors(Some(error), |error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}

/// Returns the read end of a pipe that becomes readable on SIGINT or SIGTERM.
///
/// # Errors
///
/// Fails if the pipe cannot be created or the handlers registered.
pub fn signal_pipe() -> io::Result<UnixStream> {
    let (read, write) = UnixStream::pair()?;
    read.set_nonblocking(true)?;
    for signal in [SIGINT, SIGTERM] {
        signal_hook::low_level::pipe::register(signal, write.try_clone()?)?;
    }
    Ok(read)
}

/// Empties a non-blocking pipe, such as the one [`signal_pipe`] returns.
pub fn drain(pipe: &UnixStream) {
    let mut buffer = [0; 64];
    while matches!((&*pipe).read(&mut buffer), Ok(read) if read > 0) {}
}

/// Removes the file at `path` if there is one.
///
/// # Errors
///
/// Fails if the file exists and cannot be removed.
pub fn remove_stale(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(Error::StaleSocket {
            path: path.to_owned(),
            source: error,
        }),
        _ => Ok(()),
    }
}

/// Listens on `path`, creating its directory and replacing a socket left by
/// an earlier run. The listener is non-blocking, for use with [`accept_all`].
///
/// # Errors
///
/// Fails if the directory cannot be created, the old socket removed, or the
/// new one bound.
pub fn listen(path: &Path) -> Result<UnixListener, Error> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|source| Error::CreateDir {
            path: dir.to_owned(),
            source,
        })?;
    }
    remove_stale(path)?;
    let listen_error = |source| Error::Listen {
        path: path.to_owned(),
        source,
    };
    let listener = UnixListener::bind(path).map_err(listen_error)?;
    listener.set_nonblocking(true).map_err(listen_error)?;
    Ok(listener)
}

/// Accepts every pending connection, returning them as blocking streams.
///
/// # Errors
///
/// Fails if accepting or configuring a connection fails.
pub fn accept_all(listener: &UnixListener) -> io::Result<Vec<UnixStream>> {
    let mut accepted = Vec::new();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false)?;
                accepted.push(stream);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(accepted),
            Err(error) => return Err(error),
        }
    }
}
