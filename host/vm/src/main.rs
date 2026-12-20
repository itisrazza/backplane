mod control;
mod qemu;

use std::{
    env, fs, io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use backplane_config::Vm;
use backplane_protocol::{Connection, vm::Request};
use backplane_qmp::Qmp;
use clap::Parser;
use rustix::{
    event::{PollFd, PollFlags, poll},
    io::Errno,
    process::{Pid, PidfdFlags, pidfd_open},
};
use signal_hook::consts::{SIGINT, SIGTERM};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

/// How long QEMU has to create its QMP socket after starting.
const QMP_TIMEOUT: Duration = Duration::from_secs(10);
const QMP_RETRY: Duration = Duration::from_millis(100);

/// Runs one VM: parents its QEMU and serves requests for it.
#[derive(Parser)]
struct Args {
    /// The VM's directory, holding its vm.toml.
    dir: PathBuf,

    /// Control socket to listen on. Defaults to
    /// `$XDG_RUNTIME_DIR/backplane/vm/<id>.sock`.
    #[arg(long)]
    socket: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Config(#[from] backplane_config::Error),
    #[error("XDG_RUNTIME_DIR is not set; pass --socket or run in a user session")]
    NoRuntimeDir,
    #[error("failed to create runtime directory {path}")]
    RuntimeDir {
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
    #[error("failed to start {program}")]
    Spawn {
        program: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("failed to watch QEMU for exit")]
    Pidfd(#[source] Errno),
    #[error("QEMU exited before its QMP socket appeared ({status})")]
    ExitedEarly { status: ExitStatus },
    #[error("QEMU did not open its QMP socket within {QMP_TIMEOUT:?}")]
    QmpTimeout(#[source] backplane_qmp::Error),
    #[error("failed to check on QEMU")]
    Wait(#[source] io::Error),
    #[error("failed to set up signal handling")]
    Signals(#[source] io::Error),
    #[error("failed to accept a control connection")]
    Accept(#[source] io::Error),
    #[error("failed to poll for events")]
    Poll(#[source] Errno),
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    match run(&Args::parse()) {
        Ok(status) => exit_code(status),
        Err(error) => {
            error!(error = %display_chain(&error), "vm failed");
            ExitCode::FAILURE
        }
    }
}

pub fn display_chain(error: &dyn std::error::Error) -> String {
    std::iter::successors(Some(error), |error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}

/// Passes on QEMU's exit code. A QEMU killed by a signal counts as a failure.
fn exit_code(status: ExitStatus) -> ExitCode {
    status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from)
}

fn run(args: &Args) -> Result<ExitStatus, Error> {
    let vm = Vm::load(&args.dir)?;
    let runtime = runtime_dir()?;
    let control_path = args
        .socket
        .clone()
        .unwrap_or_else(|| runtime.join(format!("{}.sock", vm.id)));
    let qmp_path = runtime.join(format!("{}.qmp", vm.id));

    let listener = listen(&control_path)?;
    remove_stale(&qmp_path)?;

    let program = qemu::program(vm.definition.machine);
    let mut child = Command::new(program)
        .args(qemu::args(&vm.definition, &qmp_path))
        .stdin(Stdio::null())
        .spawn()
        .map_err(|source| Error::Spawn { program, source })?;
    info!(
        id = vm.id,
        name = vm.definition.name,
        pid = child.id(),
        "QEMU started"
    );

    let result = supervise(&mut child, &qmp_path, &listener);
    if result.is_err() {
        stop(&mut child);
    }
    remove_quietly(&control_path);
    remove_quietly(&qmp_path);
    result
}

fn supervise(
    child: &mut Child,
    qmp_path: &Path,
    listener: &UnixListener,
) -> Result<ExitStatus, Error> {
    let pid = Pid::from_child(child);
    let exited = pidfd_open(pid, PidfdFlags::empty()).map_err(Error::Pidfd)?;
    let mut qmp = connect_qmp(child, qmp_path)?;
    let signals = signal_pipe().map_err(Error::Signals)?;
    serve(child, &exited, &signals, listener, &mut qmp)
}

/// Kills QEMU when `vm` cannot look after it.
fn stop(child: &mut Child) {
    if let Err(error) = child.kill().and_then(|()| child.wait().map(drop)) {
        error!(%error, "failed to stop QEMU");
    }
}

fn runtime_dir() -> Result<PathBuf, Error> {
    let path = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .ok_or(Error::NoRuntimeDir)?
        .join("backplane/vm");
    fs::create_dir_all(&path).map_err(|source| Error::RuntimeDir {
        path: path.clone(),
        source,
    })?;
    Ok(path)
}

fn remove_stale(path: &Path) -> Result<(), Error> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(Error::StaleSocket {
            path: path.to_owned(),
            source: error,
        }),
        _ => Ok(()),
    }
}

fn remove_quietly(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        warn!(path = %path.display(), %error, "failed to remove socket");
    }
}

fn listen(path: &Path) -> Result<UnixListener, Error> {
    remove_stale(path)?;
    let listen_error = |source| Error::Listen {
        path: path.to_owned(),
        source,
    };
    let listener = UnixListener::bind(path).map_err(listen_error)?;
    listener.set_nonblocking(true).map_err(listen_error)?;
    info!(socket = %path.display(), "listening");
    Ok(listener)
}

/// Waits for QEMU to open its QMP socket, giving up if QEMU exits first.
fn connect_qmp(child: &mut Child, path: &Path) -> Result<Qmp, Error> {
    let deadline = Instant::now() + QMP_TIMEOUT;
    loop {
        match Qmp::connect(path) {
            Ok(qmp) => return Ok(qmp),
            Err(error) if Instant::now() >= deadline => return Err(Error::QmpTimeout(error)),
            Err(_) => {}
        }
        if let Some(status) = child.try_wait().map_err(Error::Wait)? {
            return Err(Error::ExitedEarly { status });
        }
        thread::sleep(QMP_RETRY);
    }
}

/// Returns the read end of a pipe that becomes readable on SIGINT or SIGTERM.
fn signal_pipe() -> io::Result<UnixStream> {
    let (read, write) = UnixStream::pair()?;
    read.set_nonblocking(true)?;
    for signal in [SIGINT, SIGTERM] {
        signal_hook::low_level::pipe::register(signal, write.try_clone()?)?;
    }
    Ok(read)
}

fn drain(signals: &UnixStream) {
    let mut buffer = [0; 64];
    while matches!(io::Read::read(&mut &*signals, &mut buffer), Ok(read) if read > 0) {}
}

const EXITED: usize = 0;
const SIGNALS: usize = 1;
const LISTENER: usize = 2;
const CLIENTS: usize = 3;

/// Serves control connections until QEMU exits, returning its status.
///
/// A signal asks the guest to shut down, as its power button would, rather
/// than killing it.
fn serve(
    child: &mut Child,
    exited: &OwnedFd,
    signals: &UnixStream,
    listener: &UnixListener,
    qmp: &mut Qmp,
) -> Result<ExitStatus, Error> {
    let mut clients: Vec<Connection> = Vec::new();
    loop {
        let readable = wait(exited, signals, listener, &clients)?;
        let is_readable = |index| readable.get(index).copied().unwrap_or(false);

        if is_readable(EXITED) {
            let status = child.wait().map_err(Error::Wait)?;
            info!(%status, "QEMU exited");
            return Ok(status);
        }
        if is_readable(SIGNALS) {
            drain(signals);
            info!("signal received; asking the guest to shut down");
            let (reply, _) = control::handle(&Request::PowerDown, qmp);
            info!(?reply, "shutdown requested");
        }
        if is_readable(LISTENER) {
            clients.extend(accept_all(listener)?);
        }
        let mut index = CLIENTS;
        clients.retain_mut(|client| {
            let keep = !is_readable(index) || respond(client, qmp);
            index += 1;
            keep
        });
    }
}

fn wait(
    exited: &OwnedFd,
    signals: &UnixStream,
    listener: &UnixListener,
    clients: &[Connection],
) -> Result<Vec<bool>, Error> {
    let mut fds: Vec<PollFd> = [exited.as_fd(), signals.as_fd(), listener.as_fd()]
        .into_iter()
        .chain(clients.iter().map(AsFd::as_fd))
        .map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN))
        .collect();
    match poll(&mut fds, None) {
        Ok(_) | Err(Errno::INTR) => {}
        Err(errno) => return Err(Error::Poll(errno)),
    }
    Ok(fds
        .iter()
        .map(|fd| {
            fd.revents()
                .intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR)
        })
        .collect())
}

fn accept_all(listener: &UnixListener) -> Result<Vec<Connection>, Error> {
    let mut accepted = Vec::new();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).map_err(Error::Accept)?;
                info!("control client connected");
                accepted.push(Connection::new(stream));
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(accepted),
            Err(error) => return Err(Error::Accept(error)),
        }
    }
}

/// Answers one request. Returns whether to keep the client.
fn respond(client: &mut Connection, qmp: &mut Qmp) -> bool {
    let request = match client.receive::<Request>() {
        Ok(received) => received.message,
        Err(backplane_protocol::Error::Closed) => {
            info!("control client disconnected");
            return false;
        }
        Err(error) => {
            warn!(error = %display_chain(&error), "dropping control client");
            return false;
        }
    };
    let (reply, fd) = control::handle(&request, qmp);
    let fds: Vec<_> = fd.iter().map(AsFd::as_fd).collect();
    match client.send(&reply, &fds) {
        Ok(()) => true,
        Err(error) => {
            warn!(error = %display_chain(&error), "failed to reply; dropping control client");
            false
        }
    }
}
