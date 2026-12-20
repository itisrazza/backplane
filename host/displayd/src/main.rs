mod damage;
mod display;
mod frame;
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
    os::unix::net::UnixStream,
    path::PathBuf,
    process::ExitCode,
    time::{Duration, Instant},
};

use clap::Parser;
use rustix::{
    event::{PollFd, PollFlags, Timespec, poll},
    io::Errno,
};
use signal_hook::consts::{SIGINT, SIGTERM};
use tracing::{debug, error, info, warn};
use tracing_subscriber::EnvFilter;

use crate::{
    display::Display,
    input::{Input, InputEvent},
    menu::{Action, Menu, Outcome},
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

    /// QMP socket of a QEMU started with `-display dbus,p2p=yes` to show.
    #[arg(long)]
    qmp: Option<PathBuf>,

    /// Exit after this many seconds. A safety net while developing.
    #[arg(long, value_parser = parse_seconds)]
    exit_after: Option<Duration>,
}

fn parse_seconds(value: &str) -> Result<Duration, std::num::ParseIntError> {
    value.parse().map(Duration::from_secs)
}

#[derive(Debug, thiserror::Error)]
enum Error {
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
    #[error("guest display session failed: {reason}")]
    GuestFailed { reason: String },
    #[error("failed to set up signal handling")]
    Signals(#[source] io::Error),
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
            error!(error = %display_chain(&error), "displayd failed");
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

enum Flow {
    Continue,
    Stop,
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

    let mut input = Input::open(&args.seat)?;
    let signals = signal_pipe().map_err(Error::Signals)?;
    let guest = args.qmp.as_deref().map(Guest::connect).transpose()?;
    let mut screen = Screen::new()?;
    let mut router = Router::new();
    let mut menu: Option<Menu> = None;
    let deadline = args.exit_after.map(|after| Instant::now() + after);

    loop {
        let timeout = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
        if timeout == Some(Duration::ZERO) {
            info!("exit-after deadline reached");
            return Ok(());
        }

        let ready = wait(&display, &input, &signals, guest.as_ref(), timeout)?;
        if ready.signal {
            info!("signal received, exiting");
            return Ok(());
        }
        if ready.display {
            display.dispatch()?;
        }
        if ready.input {
            for event in input.dispatch()? {
                handle_input(&event, &mut menu, &mut screen, &mut router, guest.as_ref())?;
            }
        }
        if let Some(guest) = guest.as_ref().filter(|_| ready.guest) {
            for event in guest.drain() {
                if let Flow::Stop = handle_guest_event(event, &mut screen, &mut router)? {
                    return Ok(());
                }
            }
        }
        if !display.is_flip_pending()
            && let Some(draw) = screen.take_frame()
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
}

fn wait(
    display: &Display,
    input: &Input,
    signals: &UnixStream,
    guest: Option<&Guest>,
    timeout: Option<Duration>,
) -> Result<Ready, Error> {
    let mut fds = vec![
        PollFd::new(display, PollFlags::IN),
        PollFd::new(input, PollFlags::IN),
        PollFd::new(signals, PollFlags::IN),
    ];
    fds.extend(guest.map(|guest| PollFd::new(guest, PollFlags::IN)));
    // A timeout too large for a Timespec is as good as none.
    let timeout = timeout.and_then(|timeout| Timespec::try_from(timeout).ok());

    match poll(&mut fds, timeout.as_ref()) {
        Ok(_) | Err(Errno::INTR) => {}
        Err(errno) => return Err(Error::Poll(errno)),
    }

    let readable = |index: usize| {
        fds.get(index)
            .is_some_and(|fd| fd.revents().contains(PollFlags::IN))
    };
    Ok(Ready {
        display: readable(0),
        input: readable(1),
        signal: readable(2),
        guest: readable(3),
    })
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

fn handle_input(
    event: &InputEvent,
    menu: &mut Option<Menu>,
    screen: &mut Screen,
    router: &mut Router,
    guest: Option<&Guest>,
) -> Result<(), Error> {
    match event {
        InputEvent::Key {
            code: input::KEY_POWER,
            pressed,
        } => {
            if *pressed {
                toggle_menu(menu, screen, router, guest)?;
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
        event if menu.is_some() => {
            menu_input(event, menu, screen, guest);
            Ok(())
        }
        event => forward_input(event, router, guest),
    }
}

/// Opening the menu takes input from the guest, so anything it holds pressed
/// is released first.
fn toggle_menu(
    menu: &mut Option<Menu>,
    screen: &mut Screen,
    router: &mut Router,
    guest: Option<&Guest>,
) -> Result<(), Error> {
    if menu.is_some() {
        close_menu(menu, screen);
        return Ok(());
    }

    info!("interrupt menu opened");
    let opened = Menu::new();
    screen.set_menu(Some(opened.view()));
    *menu = Some(opened);
    send_to_guest(router.release_all(), guest)
}

fn close_menu(menu: &mut Option<Menu>, screen: &mut Screen) {
    info!("interrupt menu closed");
    *menu = None;
    screen.set_menu(None);
}

/// Key presses drive the menu. Releases and pointer input are dropped.
fn menu_input(
    event: &InputEvent,
    menu: &mut Option<Menu>,
    screen: &mut Screen,
    guest: Option<&Guest>,
) {
    let (
        Some(open),
        InputEvent::Key {
            code,
            pressed: true,
        },
    ) = (menu.as_mut(), event)
    else {
        return;
    };
    match open.press(*code) {
        Outcome::Stay => screen.set_menu(Some(open.view())),
        Outcome::Close => close_menu(menu, screen),
        Outcome::Run(action) => {
            close_menu(menu, screen);
            run_action(action, guest);
        }
    }
}

/// A failed action is logged rather than fatal: the menu has to keep working
/// when the guest is misbehaving.
fn run_action(action: Action, guest: Option<&Guest>) {
    let Some(guest) = guest else {
        warn!(?action, "no guest to act on");
        return;
    };
    let result = match action {
        Action::ShutDownGuest => guest.power_down(),
        Action::PowerOffGuest => guest.power_off(),
    };
    match result {
        Ok(()) => info!(?action, "interrupt menu action sent to guest"),
        Err(error) => {
            error!(?action, error = %display_chain(&error), "interrupt menu action failed");
        }
    }
}

fn forward_input(
    event: &InputEvent,
    router: &mut Router,
    guest: Option<&Guest>,
) -> Result<(), Error> {
    debug!(?event, "input event");
    let commands = router.route(event);
    send_to_guest(commands, guest)
}

fn send_to_guest(commands: Vec<GuestCommand>, guest: Option<&Guest>) -> Result<(), Error> {
    let Some(guest) = guest else {
        return Ok(());
    };
    commands
        .into_iter()
        .try_for_each(|command| guest.send(command))
        .map_err(Error::from)
}

fn handle_guest_event(
    event: GuestEvent,
    screen: &mut Screen,
    router: &mut Router,
) -> Result<Flow, Error> {
    match event {
        GuestEvent::Connected { absolute_pointer } => {
            router.set_absolute(absolute_pointer);
            info!(absolute_pointer, "guest display connected");
        }
        GuestEvent::PointerMode { absolute } => {
            router.set_absolute(absolute);
            info!(absolute, "guest pointer mode changed");
        }
        GuestEvent::Scanout(scanout) => show(Surface::from_owned(scanout), screen, router),
        GuestEvent::ScanoutMap(scanout) => show(Surface::from_map(&scanout), screen, router),
        GuestEvent::Update(update) => {
            if let Some(surface) = screen.surface_mut()
                && let Err(error) = surface.apply(&update)
            {
                error!(error = %display_chain(&error), "failed to apply guest update");
            }
            screen.damage_guest(update.x, update.y, update.width, update.height);
        }
        GuestEvent::UpdateMap {
            x,
            y,
            width,
            height,
        } => screen.damage_guest(x, y, width, height),
        GuestEvent::Disabled => info!("guest display disabled"),
        GuestEvent::Disconnected { reason: None } => {
            info!("guest display disconnected");
            return Ok(Flow::Stop);
        }
        GuestEvent::Disconnected {
            reason: Some(reason),
        } => return Err(Error::GuestFailed { reason }),
    }
    Ok(Flow::Continue)
}

/// Shows a new guest surface. A surface displayd cannot use is logged, and the
/// splash is shown until the guest changes mode again.
fn show(surface: Result<Surface, surface::Error>, screen: &mut Screen, router: &mut Router) {
    match surface {
        Ok(surface) => {
            info!(
                width = surface.width(),
                height = surface.height(),
                "guest scanout"
            );
            router.set_guest_size(surface.width(), surface.height());
            screen.replace(Some(surface));
        }
        Err(error) => {
            error!(error = %display_chain(&error), "cannot show guest scanout");
            screen.replace(None);
        }
    }
}
