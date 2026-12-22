mod control;
mod damage;
mod display;
mod frame;
mod icons;
mod input;
mod menu;
mod qemu;
mod routing;
mod screen;
mod splash;
mod surface;
mod text;
mod vt;

use std::{
    io,
    os::{fd::BorrowedFd, unix::net::UnixStream},
    path::PathBuf,
    process::ExitCode,
    time::{Duration, Instant},
};

use backplane_protocol::{
    Received,
    display::{Tray, Update, VmEntry},
};
use backplane_service::display_chain;
use clap::Parser;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};
use tracing::{debug, error, info};

use crate::{
    control::Control,
    display::Display,
    input::{Input, InputEvent},
    menu::{Menu, Outcome},
    qemu::{Guest, GuestCommand, GuestEvent},
    routing::Router,
    screen::Screen,
    surface::Surface,
};

/// Backplane's compositor: owns the display and input devices.
#[derive(Parser)]
struct Args {
    /// DRM device to drive. Defaults to the first card in /dev/dri.
    #[arg(long)]
    card: Option<PathBuf>,

    /// libinput seat to take input devices from.
    #[arg(long, default_value = "seat0")]
    seat: String,

    /// backplaned's socket. Defaults to
    /// `$XDG_RUNTIME_DIR/backplane/backplaned.sock`.
    #[arg(long)]
    backplaned: Option<PathBuf>,

    /// Exit after this many seconds. A safety net while developing.
    #[arg(long, value_parser = parse_seconds)]
    exit_after: Option<Duration>,
}

fn parse_seconds(value: &str) -> Result<Duration, std::num::ParseIntError> {
    value.parse().map(Duration::from_secs)
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("XDG_RUNTIME_DIR is not set; pass --backplaned or run in a user session")]
    NoRuntimeDir,
    #[error(transparent)]
    Vt(#[from] vt::Error),
    #[error(transparent)]
    Display(#[from] display::Error),
    #[error(transparent)]
    Input(#[from] input::Error),
    #[error(transparent)]
    Text(#[from] text::Error),
    #[error(transparent)]
    Guest(#[from] qemu::Error),
    #[error("failed to set up signal handling")]
    Signals(#[source] io::Error),
    #[error("failed to poll for events")]
    Poll(#[source] Errno),
}

fn main() -> ExitCode {
    backplane_service::init_logging();

    match run(&Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            error!(error = %display_chain(&error), "displayd failed");
            ExitCode::FAILURE
        }
    }
}

/// What displayd shows and where its input goes.
struct State {
    screen: Screen,
    router: Router,
    menu: Option<Menu>,
    guest: Option<Guest>,
    /// The id of the VM being shown, as `backplaned` named it.
    foreground: Option<String>,
    vms: Vec<VmEntry>,
    /// The host's network, sound and battery, for the menu.
    tray: Tray,
    control: Control,
}

fn run(args: &Args) -> Result<(), Error> {
    // Declared first so it is dropped last, after the display is restored.
    let _graphics_mode = vt::GraphicsMode::enter_if_vt()?;

    let card = match &args.card {
        Some(card) => card.clone(),
        None => display::first_card()?,
    };
    let mut display = Display::open(&card)?;
    display.present(splash::draw)?;

    let backplaned = match &args.backplaned {
        Some(socket) => socket.clone(),
        None => backplane_protocol::backplaned_socket(
            &backplane_protocol::runtime_dir().ok_or(Error::NoRuntimeDir)?,
        ),
    };
    let mut input = Input::open(&args.seat)?;
    let signals = backplane_service::signal_pipe().map_err(Error::Signals)?;
    let mut state = State {
        screen: Screen::new()?,
        router: Router::new(),
        menu: None,
        guest: None,
        foreground: None,
        vms: Vec::new(),
        tray: Tray::default(),
        control: Control::new(backplaned, display.screens().to_vec()),
    };
    let deadline = args.exit_after.map(|after| Instant::now() + after);

    loop {
        let timeout = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
        if timeout == Some(Duration::ZERO) {
            info!("exit-after deadline reached");
            return Ok(());
        }
        state.control.reconnect();
        // While backplaned is away, wake up to try again.
        let timeout = if state.control.is_connected() {
            timeout
        } else {
            Some(timeout.map_or(control::RETRY, |timeout| timeout.min(control::RETRY)))
        };

        let ready = wait(&display, &input, &signals, &state, timeout)?;
        if ready.signal {
            info!("signal received, exiting");
            return Ok(());
        }
        if ready.display {
            display.dispatch()?;
        }
        if ready.input {
            for event in input.dispatch()? {
                state.handle_input(&event)?;
            }
        }
        if ready.guest {
            state.handle_guest_events();
        }
        if ready.control
            && let Some(update) = state.control.receive()
        {
            state.handle_update(update)?;
        }
        if !display.is_flip_pending()
            && let Some(draw) = state.screen.take_frame()
        {
            display.present(draw)?;
        }
    }
}

#[allow(clippy::struct_excessive_bools)]
struct Ready {
    display: bool,
    input: bool,
    signal: bool,
    guest: bool,
    control: bool,
}

fn wait(
    display: &Display,
    input: &Input,
    signals: &UnixStream,
    state: &State,
    timeout: Option<Duration>,
) -> Result<Ready, Error> {
    let optional: [Option<BorrowedFd>; 2] = [
        state.guest.as_ref().map(std::os::fd::AsFd::as_fd),
        state.control.fd(),
    ];
    let mut fds = vec![
        PollFd::new(display, PollFlags::IN),
        PollFd::new(input, PollFlags::IN),
        PollFd::new(signals, PollFlags::IN),
    ];
    let guest_index = optional[0].map(|_| fds.len());
    fds.extend(optional[0].map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN)));
    let control_index = optional[1].map(|_| fds.len());
    fds.extend(optional[1].map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN)));
    // A timeout too large for a Timespec is as good as none.
    let timeout = timeout.and_then(|timeout| Timespec::try_from(timeout).ok());

    match poll(&mut fds, timeout.as_ref()) {
        Ok(_) | Err(Errno::INTR) => {}
        Err(errno) => return Err(Error::Poll(errno)),
    }

    let readable = |index: Option<usize>| {
        index.and_then(|index| fds.get(index)).is_some_and(|fd| {
            fd.revents()
                .intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR)
        })
    };
    Ok(Ready {
        display: readable(Some(0)),
        input: readable(Some(1)),
        signal: readable(Some(2)),
        guest: readable(guest_index),
        control: readable(control_index),
    })
}

impl State {
    fn handle_input(&mut self, event: &InputEvent) -> Result<(), Error> {
        match event {
            InputEvent::Key {
                code: input::KEY_POWER,
                pressed,
            } => {
                if *pressed {
                    self.toggle_menu()?;
                }
                Ok(())
            }
            InputEvent::DeviceAdded { name } => {
                info!(name, "input device added");
                Ok(())
            }
            InputEvent::DeviceRemoved { name } => {
                info!(name, "input device removed");
                Ok(())
            }
            event if self.menu.is_some() => {
                self.menu_input(event);
                Ok(())
            }
            event => {
                debug!(?event, "input event");
                let commands = self.router.route(event);
                self.send_to_guest(commands)
            }
        }
    }

    /// Opening the menu takes input from the guest, so anything it holds
    /// pressed is released first.
    fn toggle_menu(&mut self) -> Result<(), Error> {
        if self.menu.is_some() {
            self.close_menu();
            return Ok(());
        }

        info!("interrupt menu opened");
        let opened = Menu::new(self.foreground.as_deref(), &self.vms, &self.tray);
        self.screen.set_menu(Some(opened.view()));
        self.menu = Some(opened);
        let commands = self.router.release_all();
        self.send_to_guest(commands)
    }

    fn close_menu(&mut self) {
        info!("interrupt menu closed");
        self.menu = None;
        self.screen.set_menu(None);
    }

    /// Key presses drive the menu. Releases and pointer input are dropped.
    fn menu_input(&mut self, event: &InputEvent) {
        let (
            Some(open),
            InputEvent::Key {
                code,
                pressed: true,
            },
        ) = (self.menu.as_mut(), event)
        else {
            return;
        };
        match open.press(*code) {
            Outcome::Stay => self.screen.set_menu(Some(open.view())),
            Outcome::Close => self.close_menu(),
            Outcome::Run(action) => {
                self.close_menu();
                self.control.send(&action);
            }
            Outcome::Apply(action) => {
                self.screen.set_menu(Some(open.view()));
                self.control.send(&action);
            }
        }
    }

    fn send_to_guest(&self, commands: Vec<GuestCommand>) -> Result<(), Error> {
        let Some(guest) = &self.guest else {
            return Ok(());
        };
        commands
            .into_iter()
            .try_for_each(|command| guest.send(command))
            .map_err(Error::from)
    }

    fn handle_update(&mut self, update: Received<Update>) -> Result<(), Error> {
        match (update.message, update.fds.into_iter().next()) {
            (Update::Foreground { vm }, Some(fd)) => {
                info!(vm, "showing VM");
                self.switch_guest(Some(Guest::start(UnixStream::from(fd))?));
                self.foreground = Some(vm);
            }
            (Update::Foreground { vm }, None) => {
                error!(vm, "backplaned sent a foreground VM without its display");
                self.switch_guest(None);
            }
            (Update::NoForeground, _) => {
                info!("no VM to show");
                self.switch_guest(None);
            }
            (Update::Vms { vms }, _) => {
                info!(count = vms.len(), "VM list updated");
                self.vms = vms;
            }
            (Update::Tray(tray), _) => {
                debug!(?tray, "tray updated");
                self.tray = tray;
            }
        }
        Ok(())
    }

    /// Replaces the guest being shown, starting from the splash until the new
    /// one draws. Input state belonged to the old guest, so it starts afresh.
    fn switch_guest(&mut self, guest: Option<Guest>) {
        self.guest = guest;
        self.foreground = None;
        self.router = Router::new();
        self.screen.replace(None);
    }

    fn handle_guest_events(&mut self) {
        let events = self.guest.as_ref().map(Guest::drain).unwrap_or_default();
        for event in events {
            if !self.handle_guest_event(event) {
                self.switch_guest(None);
                return;
            }
        }
    }

    /// Returns whether the guest's display session is still open.
    fn handle_guest_event(&mut self, event: GuestEvent) -> bool {
        match event {
            GuestEvent::Connected { absolute_pointer } => {
                self.router.set_absolute(absolute_pointer);
                info!(absolute_pointer, "guest display connected");
            }
            GuestEvent::PointerMode { absolute } => {
                self.router.set_absolute(absolute);
                info!(absolute, "guest pointer mode changed");
            }
            GuestEvent::Scanout(scanout) => self.show(Surface::from_owned(scanout)),
            GuestEvent::ScanoutMap(scanout) => self.show(Surface::from_map(&scanout)),
            GuestEvent::Update(update) => {
                if let Some(surface) = self.screen.surface_mut()
                    && let Err(error) = surface.apply(&update)
                {
                    error!(error = %display_chain(&error), "failed to apply guest update");
                }
                self.screen
                    .damage_guest(update.x, update.y, update.width, update.height);
            }
            GuestEvent::UpdateMap {
                x,
                y,
                width,
                height,
            } => self.screen.damage_guest(x, y, width, height),
            GuestEvent::Disabled => info!("guest display disabled"),
            GuestEvent::Disconnected { reason: None } => {
                info!("guest display disconnected");
                return false;
            }
            GuestEvent::Disconnected {
                reason: Some(reason),
            } => {
                error!(reason, "guest display session failed");
                return false;
            }
        }
        true
    }

    /// Shows a new guest surface. A surface displayd cannot use is logged, and
    /// the splash is shown until the guest changes mode again.
    fn show(&mut self, surface: Result<Surface, surface::Error>) {
        match surface {
            Ok(surface) => {
                info!(
                    width = surface.width(),
                    height = surface.height(),
                    "guest scanout"
                );
                self.router
                    .set_guest_size(surface.width(), surface.height());
                self.screen.replace(Some(surface));
            }
            Err(error) => {
                error!(error = %display_chain(&error), "cannot show guest scanout");
                self.screen.replace(None);
            }
        }
    }
}
