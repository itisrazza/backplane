mod rules;
mod state;
mod usb;
mod vm;

use std::{
    env, io,
    path::{Path, PathBuf},
    process::ExitCode,
};

use backplane_config::{Class, GuestServices, Settings, Vm};
use backplane_protocol as protocol;
use backplane_service::display_chain;
use clap::Parser;
use rustix::io::Errno;
use tracing::{error, info, warn};

use crate::{
    state::{Sockets, State},
    vm::RunningVm,
};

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
    #[error("the default VM {id} is not among the VMs that loaded")]
    UnknownDefault { id: String },
    #[error(transparent)]
    Service(#[from] backplane_service::Error),
    #[error(transparent)]
    Vm(#[from] vm::Error),
    #[error(transparent)]
    Usb(#[from] usb::Error),
    #[error("failed to record that Backplane has started, in {path}")]
    Marker {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to set up signal handling")]
    Signals(#[source] io::Error),
    #[error("failed to listen on vsock port {port}")]
    Vsock {
        port: u32,
        #[source]
        source: io::Error,
    },
    #[error("failed to accept a connection")]
    Accept(#[source] io::Error),
    #[error("failed to poll for events")]
    Poll(#[source] Errno),
}

fn main() -> ExitCode {
    backplane_service::init_logging();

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
    let vms = load_vms(&home)?;
    if !vms.iter().any(|vm| vm.id == settings.default_vm) {
        return Err(Error::UnknownDefault {
            id: settings.default_vm,
        });
    }

    let runtime = protocol::runtime_dir().ok_or(Error::NoRuntimeDir)?;
    let sockets = listen(&runtime)?;
    let usb = usb::Watcher::open()?;

    let running = reconnect(&vms, &runtime);
    let mut state = State::new(
        &runtime,
        vms,
        settings.default_vm.clone(),
        running,
        settings.usb.keep,
        usb,
        args.power_off_when_idle,
    );
    state.start_boot_vms_once()?;
    state.serve(&sockets)
}

fn listen(runtime: &Path) -> Result<Sockets, Error> {
    let displays = protocol::backplaned_socket(runtime);
    let controls = protocol::control_socket(runtime);
    let port = protocol::vsock::CONTROL_PORT;
    let guest_port = protocol::vsock::GUEST_PORT;
    let sockets = Sockets {
        signals: backplane_service::signal_pipe().map_err(Error::Signals)?,
        displays: backplane_service::listen(&displays)?,
        controls: backplane_service::listen(&controls)?,
        managers: protocol::vsock::listen_on(port)
            .map_err(|source| Error::Vsock { port, source })?,
        guests: protocol::vsock::listen_on(guest_port).map_err(|source| Error::Vsock {
            port: guest_port,
            source,
        })?,
    };
    info!(
        displays = %displays.display(),
        controls = %controls.display(),
        vsock_port = port,
        guest_port,
        "listening"
    );
    Ok(sockets)
}

/// Loads every VM. A VM whose definition is broken is reported and left out.
fn load_vms(home: &Path) -> Result<Vec<Vm>, Error> {
    let vms: Vec<Vm> = backplane_config::load_vms(home)?
        .into_iter()
        .filter_map(|loaded| {
            loaded
                .inspect_err(|error| {
                    error!(error = %display_chain(error), "leaving out a VM that failed to load");
                })
                .ok()
        })
        .collect();
    vms.iter()
        .filter(|vm| {
            vm.definition.guest_services != GuestServices::None
                && vm.definition.class != Class::Primary
        })
        .for_each(|vm| {
            warn!(
                id = vm.id,
                class = ?vm.definition.class,
                "only primary VMs have guest services; ignoring guest_services"
            );
        });
    vms.iter()
        .filter(|vm| vm.definition.autostart && vm.definition.class != Class::Portable)
        .for_each(|vm| {
            warn!(
                id = vm.id,
                class = ?vm.definition.class,
                "only portable VMs autostart; ignoring autostart"
            );
        });
    Ok(state::leave_out_cid_clashes(vms))
}

/// Reconnects to the VMs whose `vm` processes are already running.
fn reconnect(vms: &[Vm], runtime: &Path) -> Vec<RunningVm> {
    vms.iter()
        .filter_map(|vm| {
            RunningVm::reconnect(&vm.id, runtime)
                .inspect_err(|error| {
                    error!(id = vm.id, error = %display_chain(error), "failed to reconnect to VM");
                })
                .ok()
                .flatten()
        })
        .collect()
}
