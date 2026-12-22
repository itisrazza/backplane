//! The management VM's only program. As the VM's init it sets up the system,
//! then shows Backplane's configuration UI.

mod boot;
mod power_button;

use std::process::{self, ExitCode};

use backplane_manager::{Manager, display_chain};
use slint::ComponentHandle;
use tracing::{error, info};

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
        // Without it the VM ignores shutdown requests, but the UI still works.
        if let Err(error) = power_button::watch() {
            error!(error = %display_chain(&error), "not watching the power button");
        }
    }

    let manager = Manager::new().map_err(Error::Platform)?;
    // Only the Environments page is live so far; the others show samples.
    backplane_manager::show_sample(&manager);
    if is_init {
        backplane_manager::clear_environments(&manager);
        backplane_manager::connect_to_host(&manager);
    }
    info!("showing the management UI");
    manager.run().map_err(Error::Platform)
}
