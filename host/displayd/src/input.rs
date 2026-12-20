use std::{
    os::fd::{AsFd, BorrowedFd, OwnedFd},
    path::Path,
};

use input::{
    Event, Libinput, LibinputInterface,
    event::{
        DeviceEvent, EventTrait, KeyboardEvent, PointerEvent,
        keyboard::{KeyState, KeyboardEventTrait},
        pointer::{Axis, ButtonState, PointerScrollEvent},
    },
};
use rustix::{
    fs::{Mode, OFlags},
    io::Errno,
    ioctl::{IntegerSetter, Opcode, ioctl, opcode},
};
use tracing::{error, info};

/// evdev keycode for the power button (`KEY_POWER`).
pub const KEY_POWER: u32 = 116;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to assign libinput to seat {seat}")]
    AssignSeat { seat: String },
    #[error("failed to dispatch libinput events")]
    Dispatch(#[source] std::io::Error),
}

#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    DeviceAdded { name: String },
    DeviceRemoved { name: String },
    Key { code: u32, pressed: bool },
    PointerMotion { dx: f64, dy: f64 },
    PointerButton { code: u32, pressed: bool },
    Scroll { horizontal: f64, vertical: f64 },
}

const EVIOCGRAB: Opcode = opcode::write::<rustix::ffi::c_int>(b'E', 0x90);

/// Opens input devices for libinput and takes an exclusive grab on each one,
/// so no other kernel input handler (VT switching, `SysRq`) sees their events.
struct GrabbingInterface;

impl LibinputInterface for GrabbingInterface {
    fn open_restricted(&mut self, path: &Path, flags: i32) -> Result<OwnedFd, i32> {
        let flags = OFlags::from_bits_retain(flags.cast_unsigned());
        let fd = rustix::fs::open(path, flags, Mode::empty()).map_err(|errno| {
            error!(path = %path.display(), %errno, "failed to open input device");
            errno.raw_os_error()
        })?;

        grab(&fd).map_err(|errno| {
            error!(path = %path.display(), %errno, "failed to grab input device; refusing it");
            errno.raw_os_error()
        })?;

        Ok(fd)
    }

    fn close_restricted(&mut self, fd: OwnedFd) {
        drop(fd);
    }
}

/// The kernel releases the grab when the fd is closed, including on crash.
fn grab(fd: &OwnedFd) -> Result<(), Errno> {
    // SAFETY: EVIOCGRAB takes an integer argument; 1 requests the grab.
    unsafe { ioctl(fd, IntegerSetter::<EVIOCGRAB>::new_usize(1)) }
}

pub struct Input {
    libinput: Libinput,
}

impl Input {
    pub fn open(seat: &str) -> Result<Self, Error> {
        let mut libinput = Libinput::new_with_udev(GrabbingInterface);
        libinput
            .udev_assign_seat(seat)
            .map_err(|()| Error::AssignSeat {
                seat: seat.to_owned(),
            })?;
        info!(seat, "input opened");
        Ok(Self { libinput })
    }

    /// Reads pending events. Call when the libinput fd is readable.
    pub fn dispatch(&mut self) -> Result<Vec<InputEvent>, Error> {
        self.libinput.dispatch().map_err(Error::Dispatch)?;
        Ok(self.libinput.by_ref().filter_map(translate).collect())
    }
}

impl AsFd for Input {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.libinput.as_fd()
    }
}

fn translate(event: Event) -> Option<InputEvent> {
    match event {
        Event::Device(DeviceEvent::Added(event)) => Some(InputEvent::DeviceAdded {
            name: event.device().name().into_owned(),
        }),
        Event::Device(DeviceEvent::Removed(event)) => Some(InputEvent::DeviceRemoved {
            name: event.device().name().into_owned(),
        }),
        Event::Keyboard(KeyboardEvent::Key(event)) => Some(InputEvent::Key {
            code: event.key(),
            pressed: event.key_state() == KeyState::Pressed,
        }),
        Event::Pointer(event) => translate_pointer(event),
        _ => None,
    }
}

fn translate_pointer(event: PointerEvent) -> Option<InputEvent> {
    match event {
        PointerEvent::Motion(event) => Some(InputEvent::PointerMotion {
            dx: event.dx(),
            dy: event.dy(),
        }),
        PointerEvent::Button(event) => Some(InputEvent::PointerButton {
            code: event.button(),
            pressed: event.button_state() == ButtonState::Pressed,
        }),
        PointerEvent::ScrollWheel(event) => Some(scroll(&event)),
        PointerEvent::ScrollFinger(event) => Some(scroll(&event)),
        PointerEvent::ScrollContinuous(event) => Some(scroll(&event)),
        _ => None,
    }
}

fn scroll(event: &impl PointerScrollEvent) -> InputEvent {
    let value = |axis| {
        if event.has_axis(axis) {
            event.scroll_value(axis)
        } else {
            0.0
        }
    };
    InputEvent::Scroll {
        horizontal: value(Axis::Horizontal),
        vertical: value(Axis::Vertical),
    }
}
