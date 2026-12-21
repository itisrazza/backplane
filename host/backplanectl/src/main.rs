//! Asks `backplaned` to do things that will later be done from the management
//! VM, such as redirecting USB devices.

use std::{io, os::unix::net::UnixStream, path::PathBuf, process::ExitCode, time::Duration};

use backplane_protocol::{
    self as protocol, Connection,
    control::{Assignment, Reply, Request, UsbEntry},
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
    /// Host USB devices and where they are.
    Usb {
        #[command(subcommand)]
        command: Option<UsbCommand>,
    },
}

#[derive(Subcommand)]
enum UsbCommand {
    /// List the host's USB devices and where each one is. The default.
    List,
    /// Move a device from the primary VM to a running portable VM.
    Redirect {
        /// The device's port, such as 1-8, as `usb list` shows it.
        device: String,
        /// The portable VM's id.
        vm: String,
    },
    /// Return a redirected device to the primary VM.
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
    stream
        .set_read_timeout(Some(REPLY_TIMEOUT))
        .map_err(Error::Configure)?;
    let mut connection = Connection::new(stream);

    let Command::Usb { command } = &args.command;
    let request = match command.as_ref().unwrap_or(&UsbCommand::List) {
        UsbCommand::List => Request::ListUsb,
        UsbCommand::Redirect { device, vm } => Request::Redirect {
            device: device.clone(),
            vm: vm.clone(),
        },
        UsbCommand::Return { device } => Request::Return {
            device: device.clone(),
        },
    };
    let is_list = request == Request::ListUsb;
    connection.send(&request, &[])?;
    match connection.receive::<Reply>()?.message {
        Reply::Usb { devices } if is_list => {
            print!("{}", usb_table(&devices));
            Ok(())
        }
        Reply::Done if !is_list => Ok(()),
        Reply::Failed { reason } => Err(Error::Refused { reason }),
        reply => Err(Error::UnexpectedReply { reply }),
    }
}

fn usb_table(devices: &[UsbEntry]) -> String {
    let rows: Vec<[String; 4]> = devices
        .iter()
        .map(|device| {
            [
                device.device.clone(),
                device.id.to_string(),
                location(device),
                device.name.clone().unwrap_or_default(),
            ]
        })
        .collect();
    let header = ["PORT", "ID", "WHERE", "NAME"].map(str::to_owned);
    let widths: Vec<usize> = (0..header.len())
        .map(|column| {
            std::iter::once(&header)
                .chain(&rows)
                .map(|row| row[column].chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    let lines: Vec<String> = std::iter::once(&header)
        .chain(&rows)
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
        (Some(vm), true, Assignment::Redirected) => format!("{vm} (redirected)"),
        (Some(vm), true, _) => vm.clone(),
        (Some(vm), false, _) => format!("host (passing to {vm} failed)"),
        (None, _, Assignment::Hub) => "host (hub)".to_owned(),
        (None, _, Assignment::Input) => "host (keyboard or mouse)".to_owned(),
        (None, _, Assignment::Kept) => "host (kept)".to_owned(),
        (None, _, Assignment::Primary | Assignment::Redirected) => "host (no VM)".to_owned(),
    }
}
