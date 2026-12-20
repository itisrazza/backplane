use std::{
    cell::RefCell,
    io::{self, Read, Write},
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
    time::Duration,
};

use backplane_protocol::{
    self as protocol, Connection, Received,
    vm::{Reply, Request},
};
use futures_lite::{StreamExt, future};
use tracing::{info, warn};
use zbus::{MessageStream, connection};

use super::listener::{ConsoleProxy, KeyboardProxy, LISTENER_PATH, Listener, MouseProxy, UnixMap};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to connect to the vm socket {path}")]
    Connect {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("vm request failed")]
    Protocol(#[from] protocol::Error),
    #[error("vm refused {request:?}: {reason}")]
    Refused { request: Request, reason: String },
    #[error("vm answered {request:?} with {reply:?}")]
    UnexpectedReply { request: Request, reply: Reply },
    #[error("failed to set up the D-Bus display socket")]
    Socket(#[source] io::Error),
    #[error("failed to start the guest display thread")]
    Thread(#[source] io::Error),
    #[error("the guest display session has ended")]
    Closed,
}

#[derive(Debug, thiserror::Error)]
enum SessionError {
    #[error(transparent)]
    Dbus(#[from] zbus::Error),
    #[error("failed to create the listener socket")]
    Io(#[from] io::Error),
}

#[derive(Debug)]
pub struct ScanoutOwned {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub pixman_format: u32,
    pub data: Vec<u8>,
}

#[derive(Debug)]
pub struct ScanoutMap {
    pub fd: OwnedFd,
    pub offset: u32,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub pixman_format: u32,
}

#[derive(Debug)]
pub struct Update {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub stride: u32,
    pub pixman_format: u32,
    pub data: Vec<u8>,
}

#[derive(Debug)]
pub enum GuestEvent {
    Connected {
        absolute_pointer: bool,
    },
    PointerMode {
        absolute: bool,
    },
    Scanout(ScanoutOwned),
    ScanoutMap(ScanoutMap),
    Update(Update),
    /// Shared scanout memory has changed in this area.
    UpdateMap {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    },
    Disabled,
    Disconnected {
        reason: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestCommand {
    KeyPress(u32),
    KeyRelease(u32),
    ButtonPress(u32),
    ButtonRelease(u32),
    Motion { dx: i32, dy: i32 },
    Position { x: u32, y: u32 },
}

#[derive(Debug)]
pub struct Closed;

/// Sends events to the main thread and wakes its poll loop.
#[derive(Clone)]
pub struct Notifier {
    events: mpsc::Sender<GuestEvent>,
    wake: Arc<UnixStream>,
}

impl Notifier {
    pub fn send(&self, event: GuestEvent) -> Result<(), Closed> {
        self.events.send(event).map_err(|_| Closed)?;
        match (&*self.wake).write(&[0]) {
            // A full wake pipe is already readable, so the main thread will wake.
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(_) => Err(Closed),
        }
    }
}

/// A connection to one QEMU instance's D-Bus display, driven on its own thread.
pub struct Guest {
    control: RefCell<Connection>,
    commands: async_channel::Sender<GuestCommand>,
    events: mpsc::Receiver<GuestEvent>,
    wake: UnixStream,
    _thread: JoinHandle<()>,
}

impl Guest {
    /// Asks the guest's `vm` process, at `vm_socket`, for a peer-to-peer D-Bus
    /// display connection.
    pub fn connect(vm_socket: &Path) -> Result<Self, Error> {
        let connect_error = |source| Error::Connect {
            path: vm_socket.to_owned(),
            source,
        };
        let stream = UnixStream::connect(vm_socket).map_err(connect_error)?;
        stream
            .set_read_timeout(Some(REPLY_TIMEOUT))
            .map_err(connect_error)?;
        let mut control = Connection::new(stream);
        let ours = open_display(&mut control)?;
        info!(vm = %vm_socket.display(), "vm opened a guest display connection");

        let (wake, wake_writer) = UnixStream::pair().map_err(Error::Socket)?;
        wake.set_nonblocking(true).map_err(Error::Socket)?;
        wake_writer.set_nonblocking(true).map_err(Error::Socket)?;

        let (event_sender, events) = mpsc::channel();
        let (commands, command_receiver) = async_channel::unbounded();
        let notifier = Notifier {
            events: event_sender,
            wake: Arc::new(wake_writer),
        };

        let thread = thread::Builder::new()
            .name("guest-display".into())
            .spawn(move || run(ours, &notifier, &command_receiver))
            .map_err(Error::Thread)?;

        Ok(Self {
            control: RefCell::new(control),
            commands,
            events,
            wake,
            _thread: thread,
        })
    }

    pub fn send(&self, command: GuestCommand) -> Result<(), Error> {
        self.commands.try_send(command).map_err(|_| Error::Closed)
    }

    /// Asks the guest to shut down, as if its power button were pressed.
    pub fn power_down(&self) -> Result<(), Error> {
        self.expect_done(Request::PowerDown)
    }

    /// Stops the guest immediately.
    pub fn power_off(&self) -> Result<(), Error> {
        self.expect_done(Request::PowerOff)
    }

    fn expect_done(&self, request: Request) -> Result<(), Error> {
        let received = send_request(&mut self.control.borrow_mut(), request.clone())?;
        match received.message {
            Reply::Done => Ok(()),
            reply => Err(Error::UnexpectedReply { request, reply }),
        }
    }

    /// Takes the events that have arrived. Call when the guest fd is readable.
    pub fn drain(&self) -> Vec<GuestEvent> {
        let mut buffer = [0; 64];
        while matches!((&self.wake).read(&mut buffer), Ok(read) if read > 0) {}
        self.events.try_iter().collect()
    }
}

impl AsFd for Guest {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.wake.as_fd()
    }
}

/// How long to wait for `vm` to answer, so a stuck VM cannot freeze displayd.
const REPLY_TIMEOUT: Duration = Duration::from_secs(5);

fn send_request(control: &mut Connection, request: Request) -> Result<Received<Reply>, Error> {
    control.send(&request, &[])?;
    let received = control.receive::<Reply>()?;
    match received.message {
        Reply::Failed { reason } => Err(Error::Refused { request, reason }),
        _ => Ok(received),
    }
}

fn open_display(control: &mut Connection) -> Result<UnixStream, Error> {
    let received = send_request(control, Request::OpenDisplay)?;
    match (received.message, received.fds.into_iter().next()) {
        (Reply::Display, Some(fd)) => Ok(UnixStream::from(fd)),
        (reply, _) => Err(Error::UnexpectedReply {
            request: Request::OpenDisplay,
            reply,
        }),
    }
}

fn run(socket: UnixStream, notifier: &Notifier, commands: &async_channel::Receiver<GuestCommand>) {
    let result = zbus::block_on(session(socket, notifier, commands));
    let reason = result.err().map(|error| crate::display_chain(&error));
    // Nobody is left to tell if the main thread has gone.
    let _ = notifier.send(GuestEvent::Disconnected { reason });
}

async fn session(
    socket: UnixStream,
    notifier: &Notifier,
    commands: &async_channel::Receiver<GuestCommand>,
) -> Result<(), SessionError> {
    let display = connection::Builder::unix_stream(socket)
        .p2p()
        .build()
        .await?;
    let console = ConsoleProxy::new(&display).await?;
    let keyboard = KeyboardProxy::new(&display).await?;
    let mouse = MouseProxy::new(&display).await?;
    let absolute_pointer = mouse.is_absolute().await?;

    // QEMU authenticates the listener connection while handling
    // RegisterListener, so both sides have to make progress together.
    let (ours, theirs) = UnixStream::pair()?;
    let listener = connection::Builder::unix_stream(ours)
        .p2p()
        .serve_at(
            LISTENER_PATH,
            Listener {
                notifier: notifier.clone(),
            },
        )
        .serve_at(
            LISTENER_PATH,
            UnixMap {
                notifier: notifier.clone(),
            },
        )
        .build();
    let register = console.register_listener(OwnedFd::from(theirs).into());
    let (listener, registered) = future::zip(listener, register).await;
    let _listener = listener?;
    registered?;

    if notifier
        .send(GuestEvent::Connected { absolute_pointer })
        .is_err()
    {
        return Ok(());
    }

    let forward_commands = async {
        while let Ok(command) = commands.recv().await {
            forward(&keyboard, &mouse, command).await?;
        }
        Ok(())
    };
    let watch_pointer_mode = async {
        let mut changes = mouse.receive_is_absolute_changed().await;
        while let Some(change) = changes.next().await {
            let absolute = change.get().await?;
            if notifier.send(GuestEvent::PointerMode { absolute }).is_err() {
                break;
            }
        }
        Ok(())
    };
    let display_closed = async {
        let mut messages = MessageStream::from(&display);
        while messages.next().await.is_some() {}
        Ok(())
    };
    future::or(
        future::or(forward_commands, watch_pointer_mode),
        display_closed,
    )
    .await
}

async fn forward(
    keyboard: &KeyboardProxy<'_>,
    mouse: &MouseProxy<'_>,
    command: GuestCommand,
) -> Result<(), SessionError> {
    let result = match command {
        GuestCommand::KeyPress(code) => keyboard.press(code).await,
        GuestCommand::KeyRelease(code) => keyboard.release(code).await,
        GuestCommand::ButtonPress(button) => mouse.press(button).await,
        GuestCommand::ButtonRelease(button) => mouse.release(button).await,
        GuestCommand::Motion { dx, dy } => mouse.rel_motion(dx, dy).await,
        GuestCommand::Position { x, y } => mouse.set_abs_position(x, y).await,
    };
    match result {
        // QEMU refused this one event, such as motion of the wrong kind for
        // the current pointer mode. The session is still healthy.
        Err(zbus::Error::MethodError(name, message, _)) => {
            warn!(?command, error = %name, message, "QEMU rejected input");
            Ok(())
        }
        result => result.map_err(SessionError::from),
    }
}
