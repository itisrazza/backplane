//! Powering the VM off when its ACPI power button is pressed, which is how
//! `vm` asks a guest to shut down. The kernel reports the button as a key on
//! an input device of its own.

use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    thread,
};

use tracing::{error, info};

use crate::boot;

const INPUT_CLASS: &str = "/sys/class/input";
const DEVICE_NAME: &str = "Power Button";

/// `struct input_event` on 64-bit Linux: a 16-byte timestamp, then type, code
/// and value.
const EVENT_BYTES: usize = 24;
const EV_KEY: u16 = 1;
const KEY_POWER: u16 = 116;
const PRESSED: i32 = 1;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to list the input devices in {INPUT_CLASS}")]
    List(#[source] io::Error),
    #[error("the kernel has no {DEVICE_NAME:?} input device")]
    NotFound,
    #[error("failed to open {path}")]
    Open {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Watches every power button device, each on its own thread.
pub fn watch() -> Result<(), Error> {
    let devices = find()?;
    if devices.is_empty() {
        return Err(Error::NotFound);
    }
    for path in devices {
        let device = File::open(&path).map_err(|source| Error::Open {
            path: path.clone(),
            source,
        })?;
        info!(path = %path.display(), "watching the power button");
        thread::spawn(move || wait_for_press(device, &path));
    }
    Ok(())
}

/// The event device nodes whose device the kernel calls "Power Button".
fn find() -> Result<Vec<PathBuf>, Error> {
    let entries = fs::read_dir(INPUT_CLASS).map_err(Error::List)?;
    Ok(entries
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("event"))
        .filter(|name| {
            fs::read_to_string(Path::new(INPUT_CLASS).join(name).join("device/name"))
                .is_ok_and(|device| device.trim() == DEVICE_NAME)
        })
        .map(|name| Path::new("/dev/input").join(name))
        .collect())
}

fn wait_for_press(mut device: File, path: &Path) {
    let mut event = [0; EVENT_BYTES];
    loop {
        if let Err(error) = device.read_exact(&mut event) {
            error!(path = %path.display(), %error, "stopped watching the power button");
            return;
        }
        if is_power_press(&event) {
            info!("power button pressed; powering off");
            boot::power_off();
        }
    }
}

fn is_power_press(event: &[u8; EVENT_BYTES]) -> bool {
    let kind = u16::from_ne_bytes([event[16], event[17]]);
    let code = u16::from_ne_bytes([event[18], event[19]]);
    let value = i32::from_ne_bytes([event[20], event[21], event[22], event[23]]);
    kind == EV_KEY && code == KEY_POWER && value == PRESSED
}

#[cfg(test)]
mod tests {
    use super::{EVENT_BYTES, is_power_press};

    fn event(kind: u16, code: u16, value: i32) -> [u8; EVENT_BYTES] {
        let mut event = [0xAA; EVENT_BYTES];
        event[16..18].copy_from_slice(&kind.to_ne_bytes());
        event[18..20].copy_from_slice(&code.to_ne_bytes());
        event[20..24].copy_from_slice(&value.to_ne_bytes());
        event
    }

    #[test]
    fn only_a_power_key_press_counts() {
        let cases = [
            (event(1, 116, 1), true),
            (event(1, 116, 0), false),
            (event(1, 116, 2), false),
            (event(1, 28, 1), false),
            (event(0, 0, 0), false),
        ];
        for (event, expected) in cases {
            assert_eq!(is_power_press(&event), expected, "{event:?}");
        }
    }
}
