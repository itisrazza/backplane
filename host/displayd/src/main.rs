mod display;
mod frame;
mod input;
mod splash;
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
use tracing::{debug, error, info};
use tracing_subscriber::EnvFilter;

use crate::{display::Display, input::Input, input::InputEvent};

/// Backplane's compositor: owns the display and input devices.
#[derive(Parser)]
struct Args {
    /// DRM device to drive.
    #[arg(long, default_value = "/dev/dri/card0")]
    card: PathBuf,

    /// libinput seat to take input devices from.
    #[arg(long, default_value = "seat0")]
    seat: String,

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

fn display_chain(error: &dyn std::error::Error) -> String {
    std::iter::successors(Some(error), |error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}

fn run(args: &Args) -> Result<(), Error> {
    // Declared first so it is dropped last, after the display is restored.
    let _graphics_mode = vt::GraphicsMode::enter_if_vt()?;

    let mut display = Display::open(&args.card)?;
    display.present(splash::draw)?;

    let mut input = Input::open(&args.seat)?;
    let signals = signal_pipe().map_err(Error::Signals)?;
    let deadline = args.exit_after.map(|after| Instant::now() + after);

    loop {
        let timeout = deadline.map(|deadline| deadline.saturating_duration_since(Instant::now()));
        if timeout == Some(Duration::ZERO) {
            info!("exit-after deadline reached");
            return Ok(());
        }

        let ready = wait(&display, &input, &signals, timeout)?;
        if ready.signal {
            info!("signal received, exiting");
            return Ok(());
        }
        if ready.display {
            display.dispatch()?;
        }
        if ready.input {
            input.dispatch()?.into_iter().for_each(handle_input);
        }
    }
}

struct Ready {
    display: bool,
    input: bool,
    signal: bool,
}

fn wait(
    display: &Display,
    input: &Input,
    signals: &UnixStream,
    timeout: Option<Duration>,
) -> Result<Ready, Error> {
    let mut fds = [
        PollFd::new(display, PollFlags::IN),
        PollFd::new(input, PollFlags::IN),
        PollFd::new(signals, PollFlags::IN),
    ];
    // A timeout too large for a Timespec is as good as none.
    let timeout = timeout.and_then(|timeout| Timespec::try_from(timeout).ok());

    match poll(&mut fds, timeout.as_ref()) {
        Ok(_) | Err(Errno::INTR) => {}
        Err(errno) => return Err(Error::Poll(errno)),
    }

    let [display, input, signal] = fds.map(|fd| fd.revents().contains(PollFlags::IN));
    Ok(Ready {
        display,
        input,
        signal,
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

fn handle_input(event: InputEvent) {
    match event {
        InputEvent::Key {
            code: input::KEY_POWER,
            pressed: true,
        } => info!("power button pressed; interrupt menu requested"),
        InputEvent::DeviceAdded { name } => info!(name, "input device added"),
        InputEvent::DeviceRemoved { name } => info!(name, "input device removed"),
        event => debug!(?event, "input event"),
    }
}
