//! The `org.qemu.Display1` interfaces displayd uses: proxies for the
//! console's input, and the listener object QEMU sends display updates to.

// The interface macro reads every argument, including ones the methods ignore.
#![allow(clippy::used_underscore_binding)]

use zbus::{fdo, interface, proxy};

use super::session::{GuestEvent, Notifier, ScanoutMap, ScanoutOwned, Update};

pub const LISTENER_PATH: &str = "/org/qemu/Display1/Listener";

#[proxy(
    interface = "org.qemu.Display1.Console",
    default_service = "org.qemu",
    default_path = "/org/qemu/Display1/Console_0"
)]
pub trait Console {
    fn register_listener(&self, listener: zbus::Fd<'_>) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.qemu.Display1.Keyboard",
    default_service = "org.qemu",
    default_path = "/org/qemu/Display1/Console_0"
)]
pub trait Keyboard {
    #[zbus(no_reply)]
    fn press(&self, keycode: u32) -> zbus::Result<()>;

    #[zbus(no_reply)]
    fn release(&self, keycode: u32) -> zbus::Result<()>;
}

#[proxy(
    interface = "org.qemu.Display1.Mouse",
    default_service = "org.qemu",
    default_path = "/org/qemu/Display1/Console_0"
)]
pub trait Mouse {
    #[zbus(no_reply)]
    fn press(&self, button: u32) -> zbus::Result<()>;

    #[zbus(no_reply)]
    fn release(&self, button: u32) -> zbus::Result<()>;

    #[zbus(no_reply)]
    fn set_abs_position(&self, x: u32, y: u32) -> zbus::Result<()>;

    #[zbus(no_reply)]
    fn rel_motion(&self, dx: i32, dy: i32) -> zbus::Result<()>;

    #[zbus(property)]
    fn is_absolute(&self) -> zbus::Result<bool>;
}

fn forward(notifier: &Notifier, event: GuestEvent) -> fdo::Result<()> {
    notifier
        .send(event)
        .map_err(|_| fdo::Error::Failed("displayd is shutting down".into()))
}

/// Receives display updates with the pixels inline.
pub struct Listener {
    pub notifier: Notifier,
}

// Method signatures are fixed by the D-Bus interface, used or not.
#[allow(clippy::unused_self)]
#[interface(name = "org.qemu.Display1.Listener", spawn = false)]
impl Listener {
    fn scanout(
        &self,
        width: u32,
        height: u32,
        stride: u32,
        pixman_format: u32,
        data: Vec<u8>,
    ) -> fdo::Result<()> {
        forward(
            &self.notifier,
            GuestEvent::Scanout(ScanoutOwned {
                width,
                height,
                stride,
                pixman_format,
                data,
            }),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn update(
        &self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        stride: u32,
        pixman_format: u32,
        data: Vec<u8>,
    ) -> fdo::Result<()> {
        forward(
            &self.notifier,
            GuestEvent::Update(Update {
                x,
                y,
                width,
                height,
                stride,
                pixman_format,
                data,
            }),
        )
    }

    fn disable(&self) -> fdo::Result<()> {
        forward(&self.notifier, GuestEvent::Disabled)
    }

    // The guest draws its own pointer while QEMU uses an absolute pointing
    // device, so cursor updates are not used yet.
    fn mouse_set(&self, _x: i32, _y: i32, _on: i32) {}

    fn cursor_define(&self, _width: i32, _height: i32, _hot_x: i32, _hot_y: i32, _data: Vec<u8>) {}

    #[zbus(property)]
    fn interfaces(&self) -> Vec<String> {
        vec!["org.qemu.Display1.Listener.Unix.Map".to_owned()]
    }
}

/// Receives display updates as shared memory, avoiding a copy per update.
pub struct UnixMap {
    pub notifier: Notifier,
}

#[interface(name = "org.qemu.Display1.Listener.Unix.Map", spawn = false)]
impl UnixMap {
    fn scanout_map(
        &self,
        handle: zbus::OwnedFd,
        offset: u32,
        width: u32,
        height: u32,
        stride: u32,
        pixman_format: u32,
    ) -> fdo::Result<()> {
        forward(
            &self.notifier,
            GuestEvent::ScanoutMap(ScanoutMap {
                fd: handle.into(),
                offset,
                width,
                height,
                stride,
                pixman_format,
            }),
        )
    }

    fn update_map(&self, _x: i32, _y: i32, _width: i32, _height: i32) -> fdo::Result<()> {
        forward(&self.notifier, GuestEvent::UpdateMap)
    }
}
