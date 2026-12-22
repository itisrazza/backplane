mod control;
mod qemu;

use std::{
    fs, io,
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use backplane_config::{GuestServices, Vm};
use backplane_protocol::{Connection, vm::Request, vsock::guest_cid};
use backplane_qmp::Qmp;
use backplane_service::display_chain;
use clap::Parser;
use control::Control;
use qemu::GuestLink;
use rustix::{
    event::{PollFd, PollFlags, poll},
    io::Errno,
    process::{Pid, PidfdFlags, pidfd_open},
};
use tracing::{error, info, warn};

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
    #[error(transparent)]
    Service(#[from] backplane_service::Error),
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
    #[error("failed to read the screen size from {}", path.display())]
    ReadScreen {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} holds {text:?}, not a screen size such as 1366x768", path.display())]
    BadScreen { path: PathBuf, text: String },
}

fn main() -> ExitCode {
    backplane_service::init_logging();

    match run(&Args::parse()) {
        Ok(status) => exit_code(status),
        Err(error) => {
            error!(error = %display_chain(&error), "vm failed");
            ExitCode::FAILURE
        }
    }
}

/// Passes on QEMU's exit code. A QEMU killed by a signal counts as a failure.
fn exit_code(status: ExitStatus) -> ExitCode {
    status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from)
}

/// The size of the screen `displayd` draws on, if it has reported one.
fn screen(runtime: &Path) -> Result<Option<qemu::Screen>, Error> {
    let path = backplane_protocol::screen_file(runtime);
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(source) => return Err(Error::ReadScreen { path, source }),
    };
    qemu::Screen::parse(&text)
        .map(Some)
        .ok_or(Error::BadScreen { path, text })
}

fn run(args: &Args) -> Result<ExitStatus, Error> {
    let vm = Vm::load(&args.dir)?;
    let runtime = backplane_protocol::runtime_dir().ok_or(Error::NoRuntimeDir)?;
    let control_path = args
        .socket
        .clone()
        .unwrap_or_else(|| backplane_protocol::vm_socket(&runtime, &vm.id));
    let qmp_path = control_path.with_extension("qmp");
    let guest_path = control_path.with_extension("guest");
    let listener = backplane_service::listen(&control_path)?;
    info!(socket = %control_path.display(), "listening");
    backplane_service::remove_stale(&qmp_path)?;
    backplane_service::remove_stale(&guest_path)?;
    let guest = guest_link(&vm, &guest_path);

    let program = qemu::program(vm.definition.machine);
    let mut child = Command::new(program)
        .args(qemu::args(
            &vm.definition,
            &qmp_path,
            screen(&runtime)?,
            guest,
        ))
        .stdin(Stdio::null())
        .spawn()
        .map_err(|source| Error::Spawn { program, source })?;
    info!(
        id = vm.id,
        name = vm.definition.name,
        pid = child.id(),
        ?guest,
        "QEMU started"
    );

    let result = supervise(&mut child, &qmp_path, &listener);
    if result.is_err() {
        stop(&mut child);
    }
    remove_quietly(&control_path);
    remove_quietly(&qmp_path);
    remove_quietly(&guest_path);
    result
}

fn guest_link<'a>(vm: &Vm, socket: &'a Path) -> GuestLink<'a> {
    match vm.definition.guest_link() {
        GuestServices::None => GuestLink::None,
        GuestServices::Vsock => GuestLink::Vsock {
            cid: guest_cid(&vm.id),
        },
        GuestServices::Serial => GuestLink::Serial { socket },
    }
}

fn supervise(
    child: &mut Child,
    qmp_path: &Path,
    listener: &UnixListener,
) -> Result<ExitStatus, Error> {
    let pid = Pid::from_child(child);
    let exited = pidfd_open(pid, PidfdFlags::empty()).map_err(Error::Pidfd)?;
    let mut control = Control::new(connect_qmp(child, qmp_path)?);
    let signals = backplane_service::signal_pipe().map_err(Error::Signals)?;
    serve(child, &exited, &signals, listener, &mut control)
}

/// Kills QEMU when `vm` cannot look after it.
fn stop(child: &mut Child) {
    if let Err(error) = child.kill().and_then(|()| child.wait().map(drop)) {
        error!(%error, "failed to stop QEMU");
    }
}

fn remove_quietly(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        warn!(path = %path.display(), %error, "failed to remove socket");
    }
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
    control: &mut Control,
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
            backplane_service::drain(signals);
            info!("signal received; asking the guest to shut down");
            let (reply, _) = control.handle(&Request::PowerDown);
            info!(?reply, "shutdown requested");
        }
        if is_readable(LISTENER) {
            let accepted = backplane_service::accept_all(listener).map_err(Error::Accept)?;
            info!(count = accepted.len(), "control clients connected");
            clients.extend(accepted.into_iter().map(Connection::new));
        }
        let mut index = CLIENTS;
        clients.retain_mut(|client| {
            let keep = !is_readable(index) || respond(client, control);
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

/// Answers one request. Returns whether to keep the client.
fn respond(client: &mut Connection, control: &mut Control) -> bool {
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
    let (reply, fd) = control.handle(&request);
    let fds: Vec<_> = fd.iter().map(AsFd::as_fd).collect();
    match client.send(&reply, &fds) {
        Ok(()) => true,
        Err(error) => {
            warn!(error = %display_chain(&error), "failed to reply; dropping control client");
            false
        }
    }
}
