mod vm;

use std::{
    env, io,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    process::{Command, ExitCode},
};

use backplane_config::{Settings, Vm};
use backplane_protocol::{
    self as protocol, Connection,
    display::{Action, Update},
    vm::Request,
};
use backplane_service::display_chain;
use clap::Parser;
use rustix::{
    event::{PollFd, PollFlags, poll},
    io::Errno,
};
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

use crate::vm::RunningVm;

/// Backplane's main service: starts VMs and tells displayd what to show.
#[derive(Parser)]
struct Args {
    /// The service user's home, holding backplane.toml and vm/. Defaults to
    /// `$HOME`.
    #[arg(long)]
    home: Option<PathBuf>,

    /// Power off the host once every VM has shut down.
    #[arg(long)]
    power_off_when_idle: bool,
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("HOME is not set; pass --home")]
    NoHome,
    #[error("XDG_RUNTIME_DIR is not set; run in a user session")]
    NoRuntimeDir,
    #[error(transparent)]
    Config(#[from] backplane_config::Error),
    #[error(transparent)]
    Service(#[from] backplane_service::Error),
    #[error(transparent)]
    Vm(#[from] vm::Error),
    #[error("failed to set up signal handling")]
    Signals(#[source] io::Error),
    #[error("failed to accept a displayd connection")]
    Accept(#[source] io::Error),
    #[error("failed to poll for events")]
    Poll(#[source] Errno),
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();

    match run(&Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!(error = %display_chain(&error), "backplaned failed");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<(), Error> {
    let home = args
        .home
        .clone()
        .or_else(|| env::var_os("HOME").map(PathBuf::from))
        .ok_or(Error::NoHome)?;
    let settings = Settings::load(&home)?;
    // Loaded here only to report a broken definition before starting its unit.
    let default = Vm::load(&backplane_config::vm_dir(&home, &settings.default_vm))?;

    let runtime = protocol::runtime_dir().ok_or(Error::NoRuntimeDir)?;
    let socket = protocol::backplaned_socket(&runtime);
    let listener = backplane_service::listen(&socket)?;
    info!(socket = %socket.display(), "listening for displayd");

    let signals = backplane_service::signal_pipe().map_err(Error::Signals)?;
    let mut state = State {
        vm: Some(RunningVm::start(&default.id, &runtime)?),
        displays: Vec::new(),
        power_off_when_idle: args.power_off_when_idle,
    };
    state.serve(&signals, &listener)
}

struct State {
    /// The foreground VM. Only one VM runs for now.
    vm: Option<RunningVm>,
    displays: Vec<Connection>,
    power_off_when_idle: bool,
}

const SIGNALS: usize = 0;
const LISTENER: usize = 1;
const VM: usize = 2;
const DISPLAYS: usize = 3;

impl State {
    /// Serves displayd until a signal arrives. VMs keep running after
    /// backplaned exits; it reconnects to them when it starts again.
    fn serve(&mut self, signals: &UnixStream, listener: &UnixListener) -> Result<(), Error> {
        loop {
            let readable = self.wait(signals, listener)?;
            let is_readable = |index| readable.get(index).copied().unwrap_or(false);

            if is_readable(SIGNALS) {
                info!("signal received, exiting");
                return Ok(());
            }
            if is_readable(LISTENER) {
                let accepted = backplane_service::accept_all(listener).map_err(Error::Accept)?;
                accepted
                    .into_iter()
                    .map(Connection::new)
                    .for_each(|display| self.add_display(display));
            }
            if is_readable(VM) {
                self.check_vm();
            }
            let mut index = DISPLAYS;
            let mut displays = std::mem::take(&mut self.displays);
            displays.retain_mut(|display| {
                let keep = !is_readable(index) || self.handle_display(display);
                index += 1;
                keep
            });
            self.displays.append(&mut displays);
        }
    }

    fn wait(&self, signals: &UnixStream, listener: &UnixListener) -> Result<Vec<bool>, Error> {
        // A missing VM keeps its slot so the indices stay fixed; the listener's
        // fd stands in, and its readiness there is ignored.
        let vm_fd: BorrowedFd = self
            .vm
            .as_ref()
            .map_or_else(|| listener.as_fd(), AsFd::as_fd);
        let mut fds: Vec<PollFd> = [signals.as_fd(), listener.as_fd(), vm_fd]
            .into_iter()
            .chain(self.displays.iter().map(AsFd::as_fd))
            .map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN))
            .collect();
        match poll(&mut fds, None) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(errno) => return Err(Error::Poll(errno)),
        }
        Ok(fds
            .iter()
            .enumerate()
            .map(|(index, fd)| {
                (index != VM || self.vm.is_some())
                    && fd
                        .revents()
                        .intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR)
            })
            .collect())
    }

    fn add_display(&mut self, mut display: Connection) {
        info!("displayd connected");
        if self.send_foreground(&mut display) {
            self.displays.push(display);
        }
    }

    /// Tells `display` what to show. Returns whether to keep it.
    fn send_foreground(&mut self, display: &mut Connection) -> bool {
        let result = match &mut self.vm {
            Some(vm) => match vm.open_display() {
                Ok(fd) => display.send(&Update::Foreground { vm: vm.id.clone() }, &[fd.as_fd()]),
                Err(error) => {
                    error!(error = %display_chain(&error), "failed to open the VM's display");
                    display.send(&Update::NoForeground, &[])
                }
            },
            None => display.send(&Update::NoForeground, &[]),
        };
        match result {
            Ok(()) => true,
            Err(error) => {
                warn!(error = %display_chain(&error), "dropping displayd");
                false
            }
        }
    }

    /// Handles a message from displayd. Returns whether to keep it.
    fn handle_display(&mut self, display: &mut Connection) -> bool {
        let action = match display.receive::<Action>() {
            Ok(received) => received.message,
            Err(protocol::Error::Closed) => {
                info!("displayd disconnected");
                return false;
            }
            Err(error) => {
                warn!(error = %display_chain(&error), "dropping displayd");
                return false;
            }
        };
        self.perform(action);
        true
    }

    fn perform(&mut self, action: Action) {
        let Some(vm) = &mut self.vm else {
            warn!(?action, "no VM to act on");
            return;
        };
        let request = match action {
            Action::ShutDownGuest => Request::PowerDown,
            Action::PowerOffGuest => Request::PowerOff,
        };
        match vm.request(request) {
            Ok(()) => info!(?action, id = vm.id, "menu action carried out"),
            Err(error) => error!(?action, error = %display_chain(&error), "menu action failed"),
        }
    }

    fn check_vm(&mut self) {
        let Some(vm) = &mut self.vm else {
            return;
        };
        if vm.check() {
            return;
        }
        info!(id = vm.id, "VM has shut down");
        self.vm = None;
        self.displays
            .retain_mut(|display| match display.send(&Update::NoForeground, &[]) {
                Ok(()) => true,
                Err(error) => {
                    warn!(error = %display_chain(&error), "dropping displayd");
                    false
                }
            });
        self.on_idle();
    }

    /// Every VM has shut down.
    fn on_idle(&self) {
        if !self.power_off_when_idle {
            info!("every VM has shut down; leaving the host running");
            return;
        }
        info!("every VM has shut down; powering off the host");
        match Command::new("systemctl").arg("poweroff").status() {
            Ok(status) if status.success() => {}
            Ok(status) => error!(%status, "systemctl poweroff failed"),
            Err(error) => error!(%error, "failed to run systemctl poweroff"),
        }
    }
}
