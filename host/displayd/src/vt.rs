use std::{
    io::Stdin,
    os::fd::{AsFd, BorrowedFd},
};

use rustix::{
    ffi::c_int,
    io::Errno,
    ioctl::{Getter, IntegerSetter, Opcode, ioctl},
};
use tracing::{error, info};

// From <linux/kd.h>. These predate the direction-encoded ioctl numbers.
const KDSETMODE: Opcode = 0x4B3A;
const KDGETMODE: Opcode = 0x4B3B;
const KD_GRAPHICS: usize = 0x01;

#[derive(Debug, thiserror::Error)]
#[error("failed to switch the VT to graphics mode")]
pub struct Error(#[source] Errno);

/// Keeps the VT on stdin in graphics mode, so the kernel console never draws
/// over the display. Restores the previous mode when dropped.
pub struct GraphicsMode {
    tty: Stdin,
    previous: c_int,
}

impl GraphicsMode {
    /// Returns `None` when stdin is not a VT, such as when started over SSH.
    pub fn enter_if_vt() -> Result<Option<Self>, Error> {
        let tty = std::io::stdin();

        // SAFETY: KDGETMODE writes the current mode into a c_int.
        let previous = match unsafe { ioctl(&tty, Getter::<KDGETMODE, c_int>::new()) } {
            Ok(mode) => mode,
            Err(Errno::NOTTY | Errno::INVAL) => {
                info!("stdin is not a VT; leaving the console alone");
                return Ok(None);
            }
            Err(errno) => return Err(Error(errno)),
        };

        set_mode(tty.as_fd(), KD_GRAPHICS).map_err(Error)?;
        info!("VT switched to graphics mode");
        Ok(Some(Self { tty, previous }))
    }
}

impl Drop for GraphicsMode {
    fn drop(&mut self) {
        let previous = usize::try_from(self.previous).unwrap_or_default();
        if let Err(errno) = set_mode(self.tty.as_fd(), previous) {
            error!(%errno, "failed to restore VT mode");
        }
    }
}

fn set_mode(tty: BorrowedFd, mode: usize) -> Result<(), Errno> {
    // SAFETY: KDSETMODE takes the mode as an integer argument.
    unsafe { ioctl(tty, IntegerSetter::<KDSETMODE>::new_usize(mode)) }
}
