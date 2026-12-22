//! Messages between Backplane's host services and the management VM, and the
//! framing that carries them over Unix and vsock sockets.

mod connection;
pub mod control;
pub mod display;
pub mod vm;
pub mod vsock;

use std::{
    env,
    path::{Path, PathBuf},
};

pub use connection::{Connection, Error, Received};

/// The services' sockets live under `$XDG_RUNTIME_DIR/backplane`.
#[must_use]
pub fn runtime_dir() -> Option<PathBuf> {
    env::var_os("XDG_RUNTIME_DIR").map(|dir| PathBuf::from(dir).join("backplane"))
}

/// The file inside `runtime_dir` where `backplaned` keeps the size of the
/// screen `displayd` draws on, as `WIDTHxHEIGHT`, for `vm` to give virtio-gpu
/// guests that size.
#[must_use]
pub fn screen_file(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join("screen")
}

/// The control socket of the `vm` process for VM `id`, inside `runtime_dir`.
#[must_use]
pub fn vm_socket(runtime_dir: &Path, id: &str) -> PathBuf {
    runtime_dir.join("vm").join(format!("{id}.sock"))
}

/// The socket `backplaned` serves the control API on for `backplanectl`,
/// inside `runtime_dir`.
#[must_use]
pub fn control_socket(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join("control.sock")
}

/// The socket `backplaned` listens on for `displayd`, inside `runtime_dir`.
#[must_use]
pub fn backplaned_socket(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join("backplaned.sock")
}
