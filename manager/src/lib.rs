//! Backplane's configuration UI, shown by the management VM.

mod sample;

pub use sample::{clear_environments, show_sample};

slint::include_modules!();
