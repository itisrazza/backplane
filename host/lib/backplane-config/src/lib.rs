//! Backplane's configuration: VM definitions, shared by the host services.
//!
//! Each VM lives in its own directory, `~/vm/<id>/` under the service user's
//! home, holding a `vm.toml` definition beside the VM's disks.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::Deserialize;

/// The definition's file name inside a VM's directory.
pub const DEFINITION_FILE: &str = "vm.toml";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to read VM definition {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("invalid VM definition {path}")]
    Parse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("VM directory {path} has no usable name to serve as its id")]
    NoId { path: PathBuf },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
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
