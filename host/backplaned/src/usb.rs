//! The host's USB devices, found and watched through udev, and the policy for
//! which VM gets each one.

use std::{
    ffi::OsStr,
    fs, io,
    os::fd::{AsFd, BorrowedFd},
    path::Path,
};

use backplane_config::UsbId;
use backplane_protocol::control::Assignment;
use tracing::warn;

const CLASS_HID: u8 = 0x03;
const CLASS_HUB: u8 = 0x09;
const PROTOCOL_KEYBOARD: u8 = 0x01;
const PROTOCOL_MOUSE: u8 = 0x02;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to watch udev for USB devices")]
    Monitor(#[source] io::Error),
    #[error("failed to list the USB devices")]
    Enumerate(#[source] io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Hub,
    /// Has a keyboard or mouse interface.
    Input,
    Other,
}

/// A USB device plugged into the host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// The port path, such as `1-8`: its sysfs name.
    pub port: String,
    pub bus: u8,
    pub address: u8,
    pub id: UsbId,
    pub name: Option<String>,
    pub kind: Kind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Added(Device),
    Removed { port: String },
}

/// Watches udev for USB devices coming and going.
pub struct Watcher {
    socket: udev::MonitorSocket,
}

impl Watcher {
    /// Starts watching, and lists the devices already plugged in. Watching
    /// starts first so a device plugged in meanwhile is not missed.
    pub fn open() -> Result<(Self, Vec<Device>), Error> {
        let socket = udev::MonitorBuilder::new()
            .and_then(|builder| builder.match_subsystem_devtype("usb", "usb_device"))
            .and_then(udev::MonitorBuilder::listen)
            .map_err(Error::Monitor)?;
        let mut enumerator = udev::Enumerator::new().map_err(Error::Enumerate)?;
        enumerator
            .match_subsystem("usb")
            .and_then(|()| enumerator.match_property("DEVTYPE", "usb_device"))
            .map_err(Error::Enumerate)?;
        let devices = enumerator
            .scan_devices()
            .map_err(Error::Enumerate)?
            .filter_map(|device| read(&device))
            .collect();
        Ok((Self { socket }, devices))
    }

    /// The events that have arrived. A device is reported once its driver has
    /// bound, when its interfaces exist and can be read.
    pub fn events(&self) -> Vec<Event> {
        self.socket
            .iter()
            .filter_map(|event| match event.event_type() {
                udev::EventType::Bind => read(&event).map(Event::Added),
                udev::EventType::Remove => Some(Event::Removed {
                    port: event.sysname().to_string_lossy().into_owned(),
                }),
                _ => None,
            })
            .collect()
    }
}

impl AsFd for Watcher {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.socket.as_fd()
    }
}

/// Reads a device's details. A device missing them is reported and left out.
fn read(device: &udev::Device) -> Option<Device> {
    let port = device.sysname().to_string_lossy().into_owned();
    let decimal = |name| attribute(device, name).and_then(|value| value.parse().ok());
    let hex = |name| attribute(device, name).and_then(|value| u16::from_str_radix(&value, 16).ok());
    let read = || {
        Some(Device {
            bus: decimal("busnum")?,
            address: decimal("devnum")?,
            id: UsbId {
                vendor: hex("idVendor")?,
                product: hex("idProduct")?,
            },
            name: attribute(device, "product"),
            kind: kind(device.syspath(), &port, hex("bDeviceClass")?),
            port: port.clone(),
        })
    };
    let read = read();
    if read.is_none() {
        warn!(
            port,
            "leaving out a USB device whose details could not be read"
        );
    }
    read
}

fn attribute(device: &udev::Device, name: &str) -> Option<String> {
    device
        .attribute_value(name)
        .map(OsStr::to_string_lossy)
        .map(|value| value.trim().to_owned())
}

/// Tells hubs, keyboards and mice from other devices. Keyboards and mice are
/// found by their interfaces, `<port>:<config>.<interface>` beside the
/// device's attributes in sysfs.
fn kind(syspath: &Path, port: &str, device_class: u16) -> Kind {
    if device_class == u16::from(CLASS_HUB) {
        return Kind::Hub;
    }
    let prefix = format!("{port}:");
    let interfaces = fs::read_dir(syspath)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .map(|entry| entry.path());
    let is_input = interfaces
        .filter_map(|interface| {
            Some((
                hex_file(&interface.join("bInterfaceClass"))?,
                hex_file(&interface.join("bInterfaceProtocol"))?,
            ))
        })
        .any(|(class, protocol)| {
            class == CLASS_HID && matches!(protocol, PROTOCOL_KEYBOARD | PROTOCOL_MOUSE)
        });
    if is_input { Kind::Input } else { Kind::Other }
}

fn hex_file(path: &Path) -> Option<u8> {
    let text = fs::read_to_string(path).ok()?;
    u8::from_str_radix(text.trim(), 16).ok()
}

/// Where `device` belongs by policy, given whether it was redirected by hand.
pub fn assignment(device: &Device, keep: &[UsbId], redirected: bool) -> Assignment {
    match device.kind {
        Kind::Hub => Assignment::Hub,
        Kind::Input => Assignment::Input,
        Kind::Other if keep.contains(&device.id) => Assignment::Kept,
        Kind::Other if redirected => Assignment::Redirected,
        Kind::Other => Assignment::Primary,
    }
}

/// The VM a device with `assignment` goes to, if any.
pub fn owner<'a>(
    assignment: Assignment,
    primary: Option<&'a str>,
    redirect: Option<&'a str>,
) -> Option<&'a str> {
    match assignment {
        Assignment::Primary => primary,
        Assignment::Redirected => redirect,
        Assignment::Hub | Assignment::Input | Assignment::Kept => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD_READER: UsbId = UsbId {
        vendor: 0x0bda,
        product: 0x0316,
    };
    const BLUETOOTH: UsbId = UsbId {
        vendor: 0x8087,
        product: 0x0a2b,
    };

    fn device(id: UsbId, kind: Kind) -> Device {
        Device {
            port: "2-3".to_owned(),
            bus: 2,
            address: 2,
            id,
            name: None,
            kind,
        }
    }

    #[test]
    fn assignments() {
        let cases = [
            (
                "hubs stay on the host",
                Kind::Hub,
                &[][..],
                false,
                Assignment::Hub,
            ),
            (
                "hubs stay even when redirected",
                Kind::Hub,
                &[][..],
                true,
                Assignment::Hub,
            ),
            (
                "keyboards and mice stay on the host",
                Kind::Input,
                &[][..],
                true,
                Assignment::Input,
            ),
            (
                "input stays even when listed",
                Kind::Input,
                &[CARD_READER][..],
                false,
                Assignment::Input,
            ),
            (
                "a listed device stays on the host",
                Kind::Other,
                &[BLUETOOTH, CARD_READER][..],
                false,
                Assignment::Kept,
            ),
            (
                "a listed device stays even when redirected",
                Kind::Other,
                &[CARD_READER][..],
                true,
                Assignment::Kept,
            ),
            (
                "anything else goes to the primary VM",
                Kind::Other,
                &[BLUETOOTH][..],
                false,
                Assignment::Primary,
            ),
            (
                "a redirected device goes where it was sent",
                Kind::Other,
                &[][..],
                true,
                Assignment::Redirected,
            ),
        ];
        for (name, kind, keep, redirected, expected) in cases {
            assert_eq!(
                assignment(&device(CARD_READER, kind), keep, redirected),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn owners() {
        let cases = [
            (
                "primary devices go to the primary VM",
                Assignment::Primary,
                Some("xp"),
                None,
                Some("xp"),
            ),
            (
                "primary devices wait without a primary VM",
                Assignment::Primary,
                None,
                None,
                None,
            ),
            (
                "redirected devices go to their VM",
                Assignment::Redirected,
                Some("xp"),
                Some("blank"),
                Some("blank"),
            ),
            (
                "hubs have no owner",
                Assignment::Hub,
                Some("xp"),
                Some("blank"),
                None,
            ),
            (
                "input has no owner",
                Assignment::Input,
                Some("xp"),
                None,
                None,
            ),
            (
                "kept devices have no owner",
                Assignment::Kept,
                Some("xp"),
                None,
                None,
            ),
        ];
        for (name, assignment, primary, redirect, expected) in cases {
            assert_eq!(owner(assignment, primary, redirect), expected, "{name}");
        }
    }
}
