//! Backplane's configuration, shared by the host services.
//!
//! Everything lives in the service user's home: host settings in
//! `~/backplane.toml`, and each VM in its own directory, `~/vm/<id>/`, holding
//! a `vm.toml` definition beside the VM's disks.

pub mod edit;

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
    str::FromStr,
};

use serde::{Deserialize, Serialize};

/// The definition's file name inside a VM's directory.
pub const DEFINITION_FILE: &str = "vm.toml";

/// Host settings, relative to the service user's home.
pub const SETTINGS_FILE: &str = "backplane.toml";

/// The directory holding the VMs, relative to the service user's home.
pub const VMS_DIR: &str = "vm";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to read VM definition {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to read host settings {path}")]
    ReadSettings {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid host settings {path}")]
    ParseSettings {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("invalid VM definition {path}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("failed to list the VMs in {path}")]
    List {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("VM directory {path} has no usable name to serve as its id")]
    NoId { path: PathBuf },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Class {
    Primary,
    Portable,
    Management,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Machine {
    /// i440FX with PIIX, 32-bit.
    #[default]
    Pc,
    /// Q35 with ICH9, 64-bit.
    Q35,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Display {
    #[default]
    Std,
    Cirrus,
    Bochs,
    VirtioGpu,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rtc {
    #[default]
    Localtime,
    Utc,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiskInterface {
    #[default]
    Ide,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Disk {
    /// Relative paths are resolved against the VM's directory when loaded.
    pub path: PathBuf,
    #[serde(default)]
    pub interface: DiskInterface,
}

/// A Linux kernel that QEMU boots directly, without firmware loading it from
/// a disk.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kernel {
    /// Relative paths are resolved against the VM's directory when loaded.
    pub image: PathBuf,
    pub initrd: Option<PathBuf>,
    pub command_line: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NicModel {
    Rtl8139,
    Ne2kIsa,
    E1000,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Network {
    pub model: NicModel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioModel {
    Sb16,
    Ac97,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Audio {
    pub model: AudioModel,
}

/// How guest services inside a primary VM reach Backplane.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GuestServices {
    #[default]
    None,
    /// virtio-vsock, for guests with a driver for it, such as Linux.
    Vsock,
    /// An emulated serial port, COM2, for guests with no vsock driver, such
    /// as Windows XP.
    Serial,
}

/// A VM's `vm.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    pub name: String,
    pub class: Class,
    /// Start this VM when Backplane starts. Only portable VMs may autostart;
    /// the primary VM that starts is `default_vm` in the host settings.
    #[serde(default)]
    pub autostart: bool,
    /// Guest memory in MiB.
    pub memory: u32,
    #[serde(default)]
    pub machine: Machine,
    #[serde(default)]
    pub display: Display,
    #[serde(default)]
    pub rtc: Rtc,
    #[serde(default)]
    pub disks: Vec<Disk>,
    pub kernel: Option<Kernel>,
    pub network: Option<Network>,
    pub audio: Option<Audio>,
    /// How guest services inside the VM reach Backplane. Only primary VMs
    /// have them; see [`Definition::guest_link`].
    #[serde(default)]
    pub guest_services: GuestServices,
    /// Passed to QEMU as they are, after everything Backplane generates.
    #[serde(default)]
    pub extra_args: Vec<String>,
}

impl Definition {
    /// How guest services reach Backplane: as set for a primary VM, and none
    /// for any other.
    #[must_use]
    pub fn guest_link(&self) -> GuestServices {
        match self.class {
            Class::Primary => self.guest_services,
            Class::Portable | Class::Management => GuestServices::None,
        }
    }
}

/// A VM as found on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vm {
    /// The name of the VM's directory.
    pub id: String,
    pub dir: PathBuf,
    pub definition: Definition,
}

impl Vm {
    /// Loads the VM in `dir`, resolving its disk paths against that directory.
    ///
    /// # Errors
    ///
    /// Fails if the directory has no name, or its definition cannot be read
    /// or parsed.
    pub fn load(dir: &Path) -> Result<Self, Error> {
        let id = dir
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(|| Error::NoId {
                path: dir.to_owned(),
            })?
            .to_owned();
        let path = dir.join(DEFINITION_FILE);
        let text = fs::read_to_string(&path).map_err(|source| Error::Read {
            path: path.clone(),
            source,
        })?;
        let definition: Definition =
            toml::from_str(&text).map_err(|source| Error::Parse { path, source })?;

        let disks = definition
            .disks
            .into_iter()
            .map(|disk| Disk {
                path: dir.join(disk.path),
                ..disk
            })
            .collect();
        let kernel = definition.kernel.map(|kernel| Kernel {
            image: dir.join(kernel.image),
            initrd: kernel.initrd.map(|initrd| dir.join(initrd)),
            ..kernel
        });
        Ok(Self {
            id,
            dir: dir.to_owned(),
            definition: Definition {
                disks,
                kernel,
                ..definition
            },
        })
    }
}

/// Host settings: `~/backplane.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// The id of the VM started at boot.
    pub default_vm: String,
    #[serde(default)]
    pub usb: UsbSettings,
}

/// USB pass-through policy. The running primary VM gets every USB device
/// except hubs, keyboards, mice, and the devices listed here.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UsbSettings {
    /// Devices the host keeps, such as a USB network adapter it relies on.
    #[serde(default)]
    pub keep: Vec<UsbId>,
}

/// A USB vendor and product id, written `vvvv:pppp` in hexadecimal as `lsusb`
/// shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct UsbId {
    pub vendor: u16,
    pub product: u16,
}

#[derive(Debug, thiserror::Error)]
#[error("{value:?} is not a USB id; write it as vvvv:pppp in hexadecimal")]
pub struct InvalidUsbId {
    value: String,
}

impl FromStr for UsbId {
    type Err = InvalidUsbId;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let invalid = || InvalidUsbId {
            value: value.to_owned(),
        };
        // from_str_radix alone would also take a sign, as in "+087".
        let parse = |part: &str| {
            (part.len() == 4 && part.chars().all(|digit| digit.is_ascii_hexdigit()))
                .then(|| u16::from_str_radix(part, 16).ok())
                .flatten()
        };
        let (vendor, product) = value.split_once(':').ok_or_else(invalid)?;
        Ok(Self {
            vendor: parse(vendor).ok_or_else(invalid)?,
            product: parse(product).ok_or_else(invalid)?,
        })
    }
}

impl TryFrom<String> for UsbId {
    type Error = InvalidUsbId;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        value.parse()
    }
}

impl From<UsbId> for String {
    fn from(id: UsbId) -> Self {
        id.to_string()
    }
}

impl fmt::Display for UsbId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:04x}:{:04x}", self.vendor, self.product)
    }
}

impl Settings {
    /// Loads the settings from the service user's `home`.
    ///
    /// # Errors
    ///
    /// Fails if the settings file cannot be read or parsed.
    pub fn load(home: &Path) -> Result<Self, Error> {
        let path = home.join(SETTINGS_FILE);
        let text = fs::read_to_string(&path).map_err(|source| Error::ReadSettings {
            path: path.clone(),
            source,
        })?;
        toml::from_str(&text).map_err(|source| Error::ParseSettings { path, source })
    }
}

/// The directory of the VM `id`, under the service user's `home`.
#[must_use]
pub fn vm_dir(home: &Path, id: &str) -> PathBuf {
    home.join(VMS_DIR).join(id)
}

/// Loads every VM under the service user's `home`: each directory in `vm/`
/// holding a definition. Each VM's result stands alone, so one broken
/// definition does not hide the others.
///
/// # Errors
///
/// Fails if the VMs directory cannot be listed.
pub fn load_vms(home: &Path) -> Result<Vec<Result<Vm, Error>>, Error> {
    let path = home.join(VMS_DIR);
    let list_error = |source| Error::List {
        path: path.clone(),
        source,
    };
    let mut dirs = fs::read_dir(&path)
        .map_err(list_error)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(list_error)?;
    dirs.sort();
    Ok(dirs
        .iter()
        .filter(|dir| dir.join(DEFINITION_FILE).is_file())
        .map(|dir| Vm::load(dir))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usb_ids() {
        let id = |vendor, product| Some(UsbId { vendor, product });
        let cases = [
            ("8087:0a2b", id(0x8087, 0x0a2b)),
            ("8087:0A2B", id(0x8087, 0x0a2b)),
            ("0000:ffff", id(0x0000, 0xffff)),
            ("8087", None),
            ("8087:", None),
            (":0a2b", None),
            ("8087:a2b", None),
            ("08087:0a2b", None),
            ("8087:0a2b:01", None),
            ("zzzz:0a2b", None),
            ("+087:0a2b", None),
            ("8087:-a2b", None),
            (" 8087:0a2b", None),
            ("", None),
        ];
        for (text, expected) in cases {
            assert_eq!(text.parse::<UsbId>().ok(), expected, "{text:?}");
        }
    }

    #[test]
    fn usb_ids_print_as_written() {
        let id = UsbId {
            vendor: 0x0bda,
            product: 0x0316,
        };
        assert_eq!(id.to_string(), "0bda:0316");
        assert_eq!(id.to_string().parse::<UsbId>().ok(), Some(id));
    }

    #[test]
    fn guest_links() {
        let cases = [
            ("primary", "", GuestServices::None),
            (
                "primary",
                "guest_services = \"vsock\"",
                GuestServices::Vsock,
            ),
            (
                "primary",
                "guest_services = \"serial\"",
                GuestServices::Serial,
            ),
            ("primary", "guest_services = \"none\"", GuestServices::None),
            (
                "portable",
                "guest_services = \"vsock\"",
                GuestServices::None,
            ),
            (
                "management",
                "guest_services = \"serial\"",
                GuestServices::None,
            ),
        ];
        for (class, line, expected) in cases {
            let text = format!("name = \"VM\"\nclass = \"{class}\"\nmemory = 512\n{line}");
            let definition: Definition = toml::from_str(&text).expect("a definition");
            assert_eq!(definition.guest_link(), expected, "{text}");
        }
        let text = "name = \"VM\"\nclass = \"primary\"\nmemory = 512\nguest_services = \"com\"";
        assert!(toml::from_str::<Definition>(text).is_err());
    }

    #[test]
    fn settings() {
        let keep = |ids: &[&str]| {
            ids.iter()
                .map(|id| id.parse::<UsbId>().ok())
                .collect::<Option<Vec<_>>>()
        };
        let cases = [
            ("default_vm = \"xp\"", keep(&[])),
            ("default_vm = \"xp\"\n[usb]\n", keep(&[])),
            (
                "default_vm = \"xp\"\n[usb]\nkeep = [\"8087:0a2b\", \"0bda:0316\"]",
                keep(&["8087:0a2b", "0bda:0316"]),
            ),
            ("default_vm = \"xp\"\n[usb]\nkeep = [\"8087\"]", None),
            ("default_vm = \"xp\"\n[usb]\nkept = []", None),
            ("[usb]\nkeep = []", None),
        ];
        for (text, expected) in cases {
            let parsed = toml::from_str::<Settings>(text)
                .ok()
                .map(|settings| settings.usb.keep);
            assert_eq!(parsed, expected, "{text:?}");
        }
    }
}
