//! Messages between Backplane's host services, the management VM and the
//! guests' agents, and the framing that carries them over Unix, vsock and
//! serial links.

mod connection;
pub mod control;
pub mod display;
pub mod guest;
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

/// The socket QEMU serves the guest's [guest services](guest) serial port on,
/// for the VM `id`, inside `runtime_dir`. It sits beside the VM's control
/// socket, as its QMP socket does.
#[must_use]
pub fn guest_socket(runtime_dir: &Path, id: &str) -> PathBuf {
    vm_socket(runtime_dir, id).with_extension("guest")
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
