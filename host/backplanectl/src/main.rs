//! Speaks the control API to `backplaned` over its control socket: the same
//! API the management VM uses over vsock.

use std::{io, os::unix::net::UnixStream, path::PathBuf, process::ExitCode, time::Duration};

use backplane_protocol::{
    self as protocol, Connection, Received,
    control::{Assignment, Message, Reply, Request, Update, UsbEntry, VmStatus},
};
use backplane_service::display_chain;
use clap::{Parser, Subcommand};

/// Redirecting a device can mean detaching it from one guest and attaching it
/// to another.
const REPLY_TIMEOUT: Duration = Duration::from_secs(30);

/// Controls Backplane's host services.
#[derive(Parser)]
struct Args {
    /// backplaned's control socket. Defaults to
    /// `$XDG_RUNTIME_DIR/backplane/control.sock`.
    #[arg(long)]
    socket: Option<PathBuf>,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// VMs and their state.
    Vm {
        #[command(subcommand)]
        command: Option<VmCommand>,
    },
    /// Host USB devices and where they are.
    Usb {
        #[command(subcommand)]
        command: Option<UsbCommand>,
    },
    /// Print every update backplaned sends, as the management VM receives
    /// them, until interrupted.
    Watch,
}

#[derive(Subcommand)]
enum VmCommand {
    /// List every VM and whether it is running. The default.
    List,
    /// Start a VM without showing it. Starting a primary VM shuts down the
    /// running one first.
    Start { vm: String },
    /// Show a VM, starting it if needed.
    SwitchTo { vm: String },
    /// Press the guest's power button.
    ShutDown { vm: String },
    /// Stop the guest immediately.
    PowerOff { vm: String },
    /// Hard reset the guest.
    Reset { vm: String },
}

#[derive(Subcommand)]
enum UsbCommand {
    /// List the host's USB devices and where each one is. The default.
    List,
    /// Move a device to a running VM, whatever the rules say. A hub takes
    /// every device behind it.
    Redirect {
        /// The device's port, such as 1-8, as `usb list` shows it.
        device: String,
        /// The VM's id.
        vm: String,
    },
    /// Send a redirected device back to where the rules put it.
    Return {
        /// The device's port, such as 1-8.
        device: String,
    },
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("XDG_RUNTIME_DIR is not set; pass --socket or run in a user session")]
    NoRuntimeDir,
    #[error("failed to reach backplaned at {path}")]
    Connect {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to configure the connection to backplaned")]
    Configure(#[source] io::Error),
    #[error("request to backplaned failed")]
    Protocol(#[from] protocol::Error),
    #[error("backplaned refused: {reason}")]
    Refused { reason: String },
    #[error("backplaned answered {reply:?}, which does not fit the request")]
    UnexpectedReply { reply: Reply },
    #[error("backplaned sent the update {update:?} without a subscription")]
    UnexpectedUpdate { update: Update },
}

fn main() -> ExitCode {
    match run(&Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("backplanectl: {}", display_chain(&error));
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<(), Error> {
    let socket = match &args.socket {
        Some(socket) => socket.clone(),
        None => protocol::control_socket(&protocol::runtime_dir().ok_or(Error::NoRuntimeDir)?),
    };
    let stream = UnixStream::connect(&socket).map_err(|source| Error::Connect {
        path: socket,
        source,
    })?;
    // Updates come only when something changes, so watching waits for ever.
    let timeout = (!matches!(args.command, Command::Watch)).then_some(REPLY_TIMEOUT);
    stream.set_read_timeout(timeout).map_err(Error::Configure)?;
    let mut connection = Connection::new(stream);

    let request = match &args.command {
        Command::Vm { command } => vm_request(command.as_ref().unwrap_or(&VmCommand::List)),
        Command::Usb { command } => usb_request(command.as_ref().unwrap_or(&UsbCommand::List)),
        Command::Watch => return watch(&mut connection),
    };
    connection.send(&request, &[])?;
    match (&request, reply(&mut connection)?) {
        (Request::ListVms, Reply::Vms { vms }) => print!("{}", vm_table(&vms)),
        (Request::ListUsb, Reply::Usb { devices }) => print!("{}", usb_table(&devices)),
        (Request::ListVms | Request::ListUsb, reply) => {
            return Err(Error::UnexpectedReply { reply });
        }
        (_, Reply::Done) => {}
        (_, Reply::Failed { reason }) => return Err(Error::Refused { reason }),
        (_, reply) => return Err(Error::UnexpectedReply { reply }),
    }
    Ok(())
}

fn vm_request(command: &VmCommand) -> Request {
    match command {
        VmCommand::List => Request::ListVms,
        VmCommand::Start { vm } => Request::Start { vm: vm.clone() },
        VmCommand::SwitchTo { vm } => Request::SwitchTo { vm: vm.clone() },
        VmCommand::ShutDown { vm } => Request::ShutDown { vm: vm.clone() },
        VmCommand::PowerOff { vm } => Request::PowerOff { vm: vm.clone() },
        VmCommand::Reset { vm } => Request::Reset { vm: vm.clone() },
    }
}

fn usb_request(command: &UsbCommand) -> Request {
    match command {
        UsbCommand::List => Request::ListUsb,
        UsbCommand::Redirect { device, vm } => Request::Redirect {
            device: device.clone(),
            vm: vm.clone(),
        },
        UsbCommand::Return { device } => Request::Return {
            device: device.clone(),
        },
    }
}

/// Reads the reply to the request just sent. Updates come only after
/// subscribing, so anything else is out of place.
fn reply(connection: &mut Connection) -> Result<Reply, Error> {
    match connection.receive::<Message>()?.message {
        Message::Reply(reply) => Ok(reply),
        Message::Update(update) => Err(Error::UnexpectedUpdate { update }),
    }
}

fn watch(connection: &mut Connection) -> Result<(), Error> {
    connection.send(&Request::Subscribe, &[])?;
    match reply(connection)? {
        Reply::Done => {}
        Reply::Failed { reason } => return Err(Error::Refused { reason }),
        reply => return Err(Error::UnexpectedReply { reply }),
    }
    loop {
        match connection.receive::<Message>() {
            Ok(Received {
                message: Message::Update(Update::Vms { vms }),
                ..
            }) => print!("{}", vm_table(&vms)),
            Ok(Received {
                message: Message::Update(Update::Usb { devices }),
                ..
            }) => print!("{}", usb_table(&devices)),
            Ok(Received {
                message: Message::Update(update),
                ..
            }) => println!("{update:#?}"),
            Ok(Received {
                message: Message::Reply(reply),
                ..
            }) => return Err(Error::UnexpectedReply { reply }),
            Err(error) => return Err(error.into()),
        }
        println!();
    }
}

fn vm_table(vms: &[VmStatus]) -> String {
    let rows: Vec<Vec<String>> = vms
        .iter()
        .map(|vm| {
            let state = match (vm.running, vm.default) {
                (true, true) => "running, default",
                (true, false) => "running",
                (false, true) => "stopped, default",
                (false, false) => "stopped",
            };
            let guest = match &vm.guest {
                Some(guest) if guest.responsive => "responsive",
                Some(_) => "not responding",
                None => "-",
            };
            vec![
                vm.id.clone(),
                format!("{:?}", vm.class).to_lowercase(),
                state.to_owned(),
                guest.to_owned(),
                vm.name.clone(),
            ]
        })
        .collect();
    table(&["ID", "CLASS", "STATE", "GUEST", "NAME"], &rows)
}

fn usb_table(devices: &[UsbEntry]) -> String {
    let rows: Vec<Vec<String>> = devices
        .iter()
        .map(|device| {
            vec![
                device.device.clone(),
                device.id.to_string(),
                location(device),
                device.name.clone().unwrap_or_default(),
            ]
        })
        .collect();
    table(&["PORT", "ID", "WHERE", "NAME"], &rows)
}

/// Lines up `rows` under `header`, in columns two spaces apart.
fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let header: Vec<String> = header.iter().map(|&title| title.to_owned()).collect();
    let widths: Vec<usize> = (0..header.len())
        .map(|column| {
            std::iter::once(&header)
                .chain(rows)
                .map(|row| row[column].chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let lines: Vec<String> = std::iter::once(&header)
        .chain(rows)
        .map(|row| {
            row.iter()
                .zip(&widths)
                .map(|(cell, &width)| format!("{cell:width$}"))
                .collect::<Vec<_>>()
                .join("  ")
                .trim_end()
                .to_owned()
        })
        .collect();
    lines.join("\n") + "\n"
}

fn location(device: &UsbEntry) -> String {
    match (&device.owner, device.attached, device.assignment) {
        (Some(vm), true, Assignment::Redirected) => match &device.through_hub {
            Some(hub) => format!("{vm} (with hub {hub})"),
            None => format!("{vm} (redirected)"),
        },
        (Some(vm), true, _) => vm.clone(),
        (Some(vm), false, _) => format!("host (passing to {vm} failed)"),
        (None, _, Assignment::Hub) => "host (hub)".to_owned(),
        (None, _, Assignment::Input) => "host (keyboard or mouse)".to_owned(),
        (None, _, Assignment::Kept) => "host (kept)".to_owned(),
        (None, _, Assignment::Primary | Assignment::Redirected) => "host (no VM)".to_owned(),
    }
}
