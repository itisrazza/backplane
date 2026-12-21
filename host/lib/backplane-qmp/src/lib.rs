//! A minimal synchronous client for QEMU's QMP.

use std::{
    io::{self, BufRead, BufReader, IoSlice, Write},
    mem::MaybeUninit,
    os::{
        fd::{AsFd, BorrowedFd},
        unix::net::UnixStream,
    },
    path::{Path, PathBuf},
};

use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags, sendmsg};
use serde::{Deserialize, Serialize, de::IgnoredAny};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to connect to QMP socket {path}")]
    Connect {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("QMP I/O failed")]
    Io(#[from] io::Error),
    #[error("QMP sent a message that could not be parsed: {line}")]
    Parse {
        line: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("failed to encode QMP command {command}")]
    Encode {
        command: &'static str,
        #[source]
        source: serde_json::Error,
    },
    #[error("QMP command {command} failed: {class}: {desc}")]
    Command {
        command: &'static str,
        class: String,
        desc: String,
    },
    #[error("QMP connection closed")]
    Closed,
}

#[derive(Serialize)]
struct Command<'a, A> {
    execute: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    arguments: Option<A>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Message {
    Return {
        #[serde(rename = "return")]
        _value: IgnoredAny,
    },
    Error {
        error: CommandError,
    },
    Event {
        #[serde(rename = "event")]
        _event: IgnoredAny,
    },
    Greeting {
        #[serde(rename = "QMP")]
        _qmp: IgnoredAny,
    },
}

#[derive(Deserialize)]
struct CommandError {
    class: String,
    desc: String,
}

#[derive(Serialize)]
struct GetFd<'a> {
    fdname: &'a str,
}

#[derive(Serialize)]
struct AddClient<'a> {
    protocol: &'a str,
    fdname: &'a str,
}

#[derive(Serialize)]
struct UsbHostAdd<'a> {
    driver: &'static str,
    id: &'a str,
    bus: &'a str,
    hostbus: u8,
    hostaddr: u8,
}

#[derive(Serialize)]
struct DeviceDel<'a> {
    id: &'a str,
}

/// A minimal synchronous QMP client.
pub struct Qmp {
    reader: BufReader<UnixStream>,
}

impl Qmp {
    /// Connects to the QMP socket at `path` and negotiates capabilities.
    ///
    /// # Errors
    ///
    /// Fails if the socket cannot be reached or QEMU's greeting is not QMP.
    pub fn connect(path: &Path) -> Result<Self, Error> {
        let stream = UnixStream::connect(path).map_err(|source| Error::Connect {
            path: path.to_owned(),
            source,
        })?;
        let mut qmp = Self {
            reader: BufReader::new(stream),
        };
        qmp.read_message()?;
        qmp.execute::<()>("qmp_capabilities", None)?;
        Ok(qmp)
    }

    /// Hands `socket` to QEMU as a peer-to-peer D-Bus display client.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or QEMU rejects the command.
    pub fn add_dbus_display_client(&mut self, socket: BorrowedFd) -> Result<(), Error> {
        const FD_NAME: &str = "displayd";
        self.execute_with_fd("getfd", &GetFd { fdname: FD_NAME }, socket)?;
        self.execute(
            "add_client",
            Some(AddClient {
                protocol: "@dbus-display",
                fdname: FD_NAME,
            }),
        )
    }

    /// Passes the host USB device at `hostbus`/`hostaddr` through to the
    /// guest's USB `bus`, as the device `id`.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or QEMU rejects the command, as it does
    /// when it cannot open the device.
    pub fn add_usb_host(
        &mut self,
        id: &str,
        bus: &str,
        hostbus: u8,
        hostaddr: u8,
    ) -> Result<(), Error> {
        self.execute(
            "device_add",
            Some(UsbHostAdd {
                driver: "usb-host",
                id,
                bus,
                hostbus,
                hostaddr,
            }),
        )
    }

    /// Removes the device `id` from the guest.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or QEMU rejects the command.
    pub fn device_del(&mut self, id: &str) -> Result<(), Error> {
        self.execute("device_del", Some(DeviceDel { id }))
    }

    /// Presses the guest's ACPI power button.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or QEMU rejects the command.
    pub fn system_powerdown(&mut self) -> Result<(), Error> {
        self.execute::<()>("system_powerdown", None)
    }

    /// Hard resets the guest.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or QEMU rejects the command.
    pub fn system_reset(&mut self) -> Result<(), Error> {
        self.execute::<()>("system_reset", None)
    }

    /// Stops QEMU at once.
    ///
    /// # Errors
    ///
    /// Fails if the connection breaks or QEMU rejects the command.
    pub fn quit(&mut self) -> Result<(), Error> {
        self.execute::<()>("quit", None)
    }

    fn execute<A: Serialize>(
        &mut self,
        command: &'static str,
        arguments: Option<A>,
    ) -> Result<(), Error> {
        let line = encode(command, arguments)?;
        self.reader.get_mut().write_all(line.as_bytes())?;
        self.read_reply(command)
    }

    fn execute_with_fd<A: Serialize>(
        &mut self,
        command: &'static str,
        arguments: &A,
        fd: BorrowedFd,
    ) -> Result<(), Error> {
        let line = encode(command, Some(arguments))?;
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        let fds = [fd];
        control.push(SendAncillaryMessage::ScmRights(&fds));

        let sent = sendmsg(
            self.reader.get_ref().as_fd(),
            &[IoSlice::new(line.as_bytes())],
            &mut control,
            SendFlags::empty(),
        )
        .map_err(io::Error::from)?;
        self.reader.get_mut().write_all(&line.as_bytes()[sent..])?;
        self.read_reply(command)
    }

    fn read_reply(&mut self, command: &'static str) -> Result<(), Error> {
        loop {
            match self.read_message()? {
                Message::Return { .. } => return Ok(()),
                Message::Error { error } => {
                    return Err(Error::Command {
                        command,
                        class: error.class,
                        desc: error.desc,
                    });
                }
                Message::Event { .. } | Message::Greeting { .. } => {}
            }
        }
    }

    fn read_message(&mut self) -> Result<Message, Error> {
        let mut line = String::new();
        if self.reader.read_line(&mut line)? == 0 {
            return Err(Error::Closed);
        }
        serde_json::from_str(&line).map_err(|source| Error::Parse { line, source })
    }
}

fn encode<A: Serialize>(command: &'static str, arguments: Option<A>) -> Result<String, Error> {
    let message = Command {
        execute: command,
        arguments,
    };
    serde_json::to_string(&message)
        .map(|json| json + "\n")
        .map_err(|source| Error::Encode { command, source })
}
