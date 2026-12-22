//! Backplane's configuration UI, shown by the management VM.

mod host;
mod sample;

pub use host::{clear_live, connect as connect_to_host, load_editor};
pub use sample::show_sample;

slint::include_modules!();

/// An error and every error beneath it, for logging.
#[must_use]
pub fn display_chain(error: &dyn std::error::Error) -> String {
    std::iter::successors(Some(error), |error| error.source())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ")
}
