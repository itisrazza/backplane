//! The management VM's only program. As the VM's init it sets up the system,
//! then shows Backplane's configuration UI.

mod boot;

use std::process::{self, ExitCode};

use slint::ComponentHandle;
use tracing::{error, info};

slint::include_modules!();

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error(transparent)]
    Boot(#[from] boot::Error),
    #[error("failed to start the UI")]
    Platform(#[source] slint::PlatformError),
}

fn main() -> ExitCode {
    let is_init = process::id() == 1;
    let result = run(is_init);
    if let Err(error) = &result {
        error!(error = %display_chain(error), "backplane-manager failed");
    }
    if is_init {
        // Init must not exit, or the kernel panics.
        boot::power_off();
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn run(is_init: bool) -> Result<(), Error> {
    if is_init {
        boot::prepare_console()?;
    }
    tracing_subscriber::fmt().without_time().init();
    if is_init {
        boot::prepare()?;
    }

    let setup = Setup::new().map_err(Error::Platform)?;
    setup.set_status("Connecting to the host…".into());
    info!("showing the setup UI");
    setup.run().map_err(Error::Platform)
}

fn display_chain(error: &dyn std::error::Error) -> String {
    std::iter::successors(Some(error), |error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}
