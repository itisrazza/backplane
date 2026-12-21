//! Backplane's configuration, shared by the host services.
//!
//! Everything lives in the service user's home: host settings in
//! `~/backplane.toml`, and each VM in its own directory, `~/vm/<id>/`, holding
//! a `vm.toml` definition beside the VM's disks.

use std::{
    fs, io,
    path::{Path, PathBuf},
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
    /// i440FX with PIIX.
    #[default]
    Pc,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Display {
    #[default]
    Std,
    Cirrus,
    Bochs,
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
    pub network: Option<Network>,
    pub audio: Option<Audio>,
    /// Passed to QEMU as they are, after everything Backplane generates.
    #[serde(default)]
    pub extra_args: Vec<String>,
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
        Ok(Self {
            id,
            dir: dir.to_owned(),
            definition: Definition {
                disks,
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
