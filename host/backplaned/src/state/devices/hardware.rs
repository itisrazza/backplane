//! The host's built-in hardware, read from sysfs, procfs and udev's hardware
//! database.

use std::{
    fs,
    path::{Path, PathBuf},
};

use backplane_protocol::control::devices::{
    BuiltIn, Disk, DiskBus, Graphics, Input, InputBus, Output, PciId, Sound,
};
use tracing::warn;

const SECTOR_BYTES: u64 = 512;

const BUS_USB: u16 = 0x03;
const BUS_BLUETOOTH: u16 = 0x05;
const BUS_VIRTUAL: u16 = 0x06;
const BUS_I8042: u16 = 0x11;
const BUS_I2C: u16 = 0x18;
const BUS_RMI: u16 = 0x1d;

const EV_KEY: u32 = 0x01;
const EV_ABS: u32 = 0x03;
const EV_REP: u32 = 0x14;
const INPUT_PROP_POINTER: u32 = 0x00;

/// Reads the host's built-in hardware as it is now.
pub fn read() -> BuiltIn {
    let inputs = fs::read_to_string("/proc/bus/input/devices")
        .inspect_err(|error| warn!(%error, "failed to read the input devices"))
        .map(|text| parse_inputs(&text))
        .unwrap_or_default();
    BuiltIn {
        disk: disk(),
        keyboard: inputs
            .iter()
            .find(|input| input.is_keyboard())
            .map(Into::into),
        touchpad: inputs
            .iter()
            .find(|input| input.is_touchpad())
            .map(Into::into),
        graphics: graphics(),
        sound: sound(),
    }
}

/// An entry of `/proc/bus/input/devices`.
#[derive(Debug, Default, PartialEq, Eq)]
struct InputDevice {
    bus: u16,
    name: String,
    handlers: Vec<String>,
    events: Vec<u64>,
    properties: Vec<u64>,
}

impl InputDevice {
    fn is_built_in(&self) -> bool {
        !matches!(self.bus, BUS_USB | BUS_BLUETOOTH | BUS_VIRTUAL)
    }

    fn is_keyboard(&self) -> bool {
        self.is_built_in()
            && self.handlers.iter().any(|handler| handler == "kbd")
            && has_bit(&self.events, EV_KEY)
            && has_bit(&self.events, EV_REP)
    }

    fn is_touchpad(&self) -> bool {
        self.is_built_in()
            && has_bit(&self.properties, INPUT_PROP_POINTER)
            && has_bit(&self.events, EV_ABS)
    }
}

impl From<&InputDevice> for Input {
    fn from(device: &InputDevice) -> Self {
        Self {
            name: device.name.clone(),
            bus: input_bus(device.bus),
        }
    }
}

fn input_bus(bus: u16) -> InputBus {
    match bus {
        BUS_I8042 => InputBus::Ps2,
        BUS_I2C => InputBus::I2c,
        BUS_RMI => InputBus::Rmi,
        BUS_USB => InputBus::Usb,
        BUS_BLUETOOTH => InputBus::Bluetooth,
        other => InputBus::Other(other),
    }
}

fn parse_inputs(text: &str) -> Vec<InputDevice> {
    text.split("\n\n")
        .filter(|block| !block.trim().is_empty())
        .map(parse_input)
        .collect()
}

fn parse_input(block: &str) -> InputDevice {
    block.lines().fold(InputDevice::default(), |device, line| {
        match line.split_once(": ") {
            Some(("I", ids)) => InputDevice {
                bus: field(ids, "Bus")
                    .and_then(|bus| u16::from_str_radix(bus, 16).ok())
                    .unwrap_or_default(),
                ..device
            },
            Some(("N", name)) => InputDevice {
                name: name
                    .strip_prefix("Name=")
                    .unwrap_or(name)
                    .trim_matches('"')
                    .to_owned(),
                ..device
            },
            Some(("H", handlers)) => InputDevice {
                handlers: handlers
                    .strip_prefix("Handlers=")
                    .unwrap_or(handlers)
                    .split_whitespace()
                    .map(str::to_owned)
                    .collect(),
                ..device
            },
            Some(("B", bitmap)) => match bitmap.split_once('=') {
                Some(("EV", bits)) => InputDevice {
                    events: parse_bitmap(bits),
                    ..device
                },
                Some(("PROP", bits)) => InputDevice {
                    properties: parse_bitmap(bits),
                    ..device
                },
                _ => device,
            },
            _ => device,
        }
    })
}

/// The value of `name=value` among space-separated fields.
fn field<'a>(fields: &'a str, name: &str) -> Option<&'a str> {
    fields
        .split_whitespace()
        .find_map(|field| field.strip_prefix(name)?.strip_prefix('='))
}

/// A kernel bitmap: hexadecimal words, most significant first. The words
/// come back least significant first.
fn parse_bitmap(text: &str) -> Vec<u64> {
    text.split_whitespace()
        .rev()
        .map(|word| u64::from_str_radix(word, 16).unwrap_or_default())
        .collect()
}

fn has_bit(bitmap: &[u64], bit: u32) -> bool {
    let word = usize::try_from(bit / u64::BITS).unwrap_or(usize::MAX);
    bitmap
        .get(word)
        .is_some_and(|word| word & (1 << (bit % u64::BITS)) != 0)
}

/// The internal disk: the first block device that is neither virtual,
/// removable, nor on USB.
fn disk() -> Option<Disk> {
    let mut blocks = entries(Path::new("/sys/block"));
    blocks.sort();
    blocks.into_iter().find_map(|block| {
        let real = fs::canonicalize(&block).ok()?;
        let real = real.to_string_lossy();
        let removable = attribute(&block.join("removable")).as_deref() == Some("1");
        if real.contains("/virtual/") || real.contains("/usb") || removable {
            return None;
        }
        let sectors: u64 = attribute(&block.join("size"))?.parse().ok()?;
        (sectors > 0).then(|| Disk {
            device: file_name(&block),
            model: attribute(&block.join("device/model"))
                .or_else(|| attribute(&block.join("device/name"))),
            bytes: sectors * SECTOR_BYTES,
            bus: disk_bus(&real),
        })
    })
}

fn disk_bus(real_path: &str) -> DiskBus {
    [
        ("/nvme/", DiskBus::Nvme),
        ("/ata", DiskBus::Sata),
        ("/mmc_host/", DiskBus::Mmc),
        ("/virtio", DiskBus::Virtio),
    ]
    .into_iter()
    .find(|(part, _)| real_path.contains(part))
    .map_or(DiskBus::Other, |(_, bus)| bus)
}

/// The graphics adapter the firmware drew the boot screen on, or else the
/// first one.
fn graphics() -> Option<Graphics> {
    let drm = Path::new("/sys/class/drm");
    let mut cards: Vec<PathBuf> = entries(drm)
        .into_iter()
        .filter(|path| is_numbered(&file_name(path), "card"))
        .collect();
    cards.sort();
    let boot = cards
        .iter()
        .position(|card| attribute(&card.join("device/boot_vga")).as_deref() == Some("1"))
        .unwrap_or(0);
    let card = cards.get(boot)?;
    let device = card.join("device");
    let prefix = format!("{}-", file_name(card));
    let mut outputs: Vec<Output> = entries(drm)
        .into_iter()
        .filter_map(|path| {
            let name = file_name(&path).strip_prefix(&prefix)?.to_owned();
            let connected = attribute(&path.join("status")).as_deref() == Some("connected");
            let mode = attribute(&path.join("modes"))
                .and_then(|modes| modes.lines().next().map(str::to_owned))
                .filter(|_| connected);
            Some(Output {
                name,
                connected,
                mode,
            })
        })
        .collect();
    outputs.sort_by(|a, b| a.name.cmp(&b.name));
    let pci = |name: &str| {
        attribute(&device.join(name))
            .and_then(|id| u16::from_str_radix(id.trim_start_matches("0x"), 16).ok())
    };
    Some(Graphics {
        name: hardware_name(&device),
        id: pci("vendor")
            .zip(pci("device"))
            .map(|(vendor, device)| PciId { vendor, device }),
        driver: driver(&device),
        outputs,
    })
}

/// The first sound card, and the codecs on it.
fn sound() -> Option<Sound> {
    let class = Path::new("/sys/class/sound");
    let mut cards: Vec<PathBuf> = entries(class)
        .into_iter()
        .filter(|path| is_numbered(&file_name(path), "card"))
        .collect();
    cards.sort();
    let card = cards.first()?;
    let number = file_name(card).trim_start_matches("card").to_owned();
    let device = card.join("device");
    let prefix = format!("hwC{number}D");
    let mut codecs: Vec<PathBuf> = entries(class)
        .into_iter()
        .filter(|path| file_name(path).starts_with(&prefix))
        .collect();
    codecs.sort();
    Some(Sound {
        name: hardware_name(&device)
            .or_else(|| attribute(&card.join("id")))
            .unwrap_or_else(|| file_name(card)),
        driver: driver(&device),
        codecs: codecs
            .iter()
            .filter_map(|codec| {
                codec_name(
                    attribute(&codec.join("vendor_name")),
                    attribute(&codec.join("chip_name")),
                )
            })
            .collect(),
    })
}

fn codec_name(vendor: Option<String>, chip: Option<String>) -> Option<String> {
    match (vendor, chip) {
        (Some(vendor), Some(chip)) if chip.starts_with(&vendor) => Some(chip),
        (Some(vendor), Some(chip)) => Some(format!("{vendor} {chip}")),
        (vendor, chip) => chip.or(vendor),
    }
}

/// The device's model in udev's hardware database, such as the name of a
/// PCI device.
fn hardware_name(device: &Path) -> Option<String> {
    let device = fs::canonicalize(device).ok()?;
    let device = udev::Device::from_syspath(&device)
        .inspect_err(
            |error| warn!(path = %device.display(), %error, "failed to look the device up in udev"),
        )
        .ok()?;
    device
        .property_value("ID_MODEL_FROM_DATABASE")
        .map(|name| name.to_string_lossy().into_owned())
}

fn driver(device: &Path) -> Option<String> {
    fs::read_link(device.join("driver"))
        .ok()
        .map(|driver| file_name(&driver))
}

fn is_numbered(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

/// A sysfs attribute, trimmed, if it exists and is not empty.
fn attribute(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

fn entries(directory: &Path) -> Vec<PathBuf> {
    match fs::read_dir(directory) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect(),
        Err(error) => {
            warn!(path = %directory.display(), %error, "failed to list the devices");
            Vec::new()
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Abridged from a `ThinkPad` T480.
    const INPUTS: &str = r#"I: Bus=0011 Vendor=0001 Product=0001 Version=ab83
N: Name="AT Translated Set 2 keyboard"
P: Phys=isa0060/serio0/input0
H: Handlers=sysrq kbd leds event0
B: PROP=0
B: EV=120013
B: KEY=402000007 ff803078f800d001 feffffdfffcfffff fffffffffffffffe

I: Bus=0019 Vendor=0000 Product=0003 Version=0000
N: Name="Sleep Button"
H: Handlers=kbd event1
B: PROP=0
B: EV=3

I: Bus=0019 Vendor=17aa Product=5054 Version=4101
N: Name="ThinkPad Extra Buttons"
H: Handlers=kbd event4 rfkill
B: PROP=0
B: EV=33

I: Bus=001d Vendor=06cb Product=0000 Version=0000
N: Name="Synaptics TM3276-022"
H: Handlers=event5 mouse0
B: PROP=5
B: EV=b
B: ABS=6f3800001000003

I: Bus=0011 Vendor=0002 Product=000a Version=0000
N: Name="TPPS/2 IBM TrackPoint"
H: Handlers=event7 mouse1
B: PROP=21
B: EV=7
B: REL=3

I: Bus=0003 Vendor=046d Product=c52b Version=0111
N: Name="Logitech USB Receiver"
H: Handlers=sysrq kbd leds event14
B: PROP=0
B: EV=120013
"#;

    #[test]
    fn parses_input_devices() {
        let inputs = parse_inputs(INPUTS);
        assert_eq!(inputs.len(), 6);
        assert_eq!(
            inputs[0],
            InputDevice {
                bus: BUS_I8042,
                name: "AT Translated Set 2 keyboard".to_owned(),
                handlers: ["sysrq", "kbd", "leds", "event0"]
                    .map(str::to_owned)
                    .to_vec(),
                events: vec![0x0012_0013],
                properties: vec![0],
            }
        );
    }

    type Matcher = fn(&InputDevice) -> bool;

    #[test]
    fn finds_the_built_in_keyboard_and_touchpad() {
        let inputs = parse_inputs(INPUTS);
        let cases: [(&str, Matcher, Option<Input>); 2] = [
            (
                "keyboard",
                InputDevice::is_keyboard,
                Some(Input {
                    name: "AT Translated Set 2 keyboard".to_owned(),
                    bus: InputBus::Ps2,
                }),
            ),
            (
                "touchpad",
                InputDevice::is_touchpad,
                Some(Input {
                    name: "Synaptics TM3276-022".to_owned(),
                    bus: InputBus::Rmi,
                }),
            ),
        ];
        for (name, matches, expected) in cases {
            let found = inputs.iter().find(|input| matches(input)).map(Input::from);
            assert_eq!(found, expected, "{name}");
        }
    }

    #[test]
    fn leaves_out_usb_keyboards() {
        let inputs = parse_inputs(INPUTS);
        let keyboards: Vec<&str> = inputs
            .iter()
            .filter(|input| input.is_keyboard())
            .map(|input| input.name.as_str())
            .collect();
        assert_eq!(keyboards, ["AT Translated Set 2 keyboard"]);
    }

    #[test]
    fn bitmaps() {
        let cases = [
            ("0", 0, false),
            ("5", 0, true),
            ("5", 1, false),
            ("5", 2, true),
            ("120013", EV_REP, true),
            ("1 0", 64, true),
            ("1 0", 0, false),
            ("1", 64, false),
        ];
        for (text, bit, expected) in cases {
            assert_eq!(
                has_bit(&parse_bitmap(text), bit),
                expected,
                "{text} bit {bit}"
            );
        }
    }

    #[test]
    fn disk_buses() {
        let cases = [
            (
                "/sys/devices/pci0000:00/0000:00:1d.2/0000:3d:00.0/nvme/nvme0/nvme0n1",
                DiskBus::Nvme,
            ),
            (
                "/sys/devices/pci0000:00/0000:00:17.0/ata1/host0/target0:0:0/0:0:0:0/block/sda",
                DiskBus::Sata,
            ),
            (
                "/sys/devices/pci0000:00/0000:00:1c.0/mmc_host/mmc0/mmc0:0001/block/mmcblk0",
                DiskBus::Mmc,
            ),
            (
                "/sys/devices/pci0000:00/0000:00:04.0/virtio1/block/vda",
                DiskBus::Virtio,
            ),
            ("/sys/devices/somewhere/else/block/xyz", DiskBus::Other),
        ];
        for (path, expected) in cases {
            assert_eq!(disk_bus(path), expected, "{path}");
        }
    }

    #[test]
    fn codec_names() {
        let some = |text: &str| Some(text.to_owned());
        let cases = [
            (some("Realtek"), some("ALC257"), some("Realtek ALC257")),
            (
                some("Intel"),
                some("Kabylake HDMI"),
                some("Intel Kabylake HDMI"),
            ),
            (
                some("Realtek"),
                some("Realtek ALC269"),
                some("Realtek ALC269"),
            ),
            (None, some("ALC257"), some("ALC257")),
            (some("Realtek"), None, some("Realtek")),
            (None, None, None),
        ];
        for (vendor, chip, expected) in cases {
            assert_eq!(
                codec_name(vendor.clone(), chip.clone()),
                expected,
                "{vendor:?} {chip:?}"
            );
        }
    }

    #[test]
    fn numbered_names() {
        let cases = [
            ("card0", true),
            ("card12", true),
            ("card1-eDP-1", false),
            ("card", false),
            ("renderD128", false),
        ];
        for (name, expected) in cases {
            assert_eq!(is_numbered(name, "card"), expected, "{name}");
        }
    }
}
