//! Connection to a QEMU instance's D-Bus display.

mod keymap;
mod listener;
mod qmp;
mod session;

pub use session::{Error, Guest, GuestCommand, GuestEvent, ScanoutMap, ScanoutOwned, Update};

/// Converts a Linux evdev keycode to the QEMU key number the display expects.
pub fn qnum(linux_keycode: u32) -> Option<u32> {
    keymap::LINUX_TO_QNUM
        .binary_search_by_key(&linux_keycode, |&(keycode, _)| keycode)
        .ok()
        .map(|index| keymap::LINUX_TO_QNUM[index].1)
}
