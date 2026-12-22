//! Changing the configuration files, keeping their comments and layout.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value, value};

use crate::{
    DEFINITION_FILE, Definition, Display, Machine, NicModel, SETTINGS_FILE, Settings, UsbId,
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("cannot change {path}")]
    Edit {
        path: PathBuf,
        #[source]
        source: EditError,
    },
    #[error("failed to write {path}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
}

/// Why a file's text cannot be changed.
#[derive(Debug, thiserror::Error)]
pub enum EditError {
    #[error("it is not valid TOML")]
    Syntax(#[from] toml_edit::TomlError),
    #[error("{key} is not a table")]
    NotATable { key: &'static str },
    #[error("{key} is not a list")]
    NotAList { key: &'static str },
    #[error("the result would not be valid")]
    Invalid(#[from] toml::de::Error),
}

/// Changes to a VM's definition; what is `None` stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// Guest memory in MiB.
    pub memory: Option<u32>,
    pub machine: Option<Machine>,
    pub display: Option<Display>,
    /// The new network adapter, or `Some(None)` to take it out.
    pub network: Option<Option<NicModel>>,
    pub autostart: Option<bool>,
}

/// Changes the definition of the VM in `dir`.
///
/// # Errors
///
/// Fails if the definition cannot be read or written, or would no longer be
/// valid. The file is then left as it was.
pub fn change_definition(dir: &Path, changes: &Changes) -> Result<(), Error> {
    edit_file(&dir.join(DEFINITION_FILE), |text| definition(text, changes))
}

/// Makes the VM `id` the one that starts at boot, in the settings in `home`.
///
/// # Errors
///
/// Fails if the settings cannot be read or written, or would no longer be
/// valid. The file is then left as it was.
pub fn set_default_vm(home: &Path, id: &str) -> Result<(), Error> {
    edit_file(&home.join(SETTINGS_FILE), |text| default_vm(text, id))
}

/// Lists the USB device `id` under `[usb] keep` in the settings in `home`, or
/// takes it off that list.
///
/// # Errors
///
/// Fails if the settings cannot be read or written, or would no longer be
/// valid. The file is then left as it was.
pub fn set_usb_kept(home: &Path, id: UsbId, kept: bool) -> Result<(), Error> {
    edit_file(&home.join(SETTINGS_FILE), |text| usb_kept(text, id, kept))
}

fn edit_file(
    path: &Path,
    edit: impl FnOnce(&str) -> Result<String, EditError>,
) -> Result<(), Error> {
    let read_error = |source| Error::Read {
        path: path.to_owned(),
        source,
    };
    // Following links first keeps a linked file linked.
    let target = fs::canonicalize(path).map_err(read_error)?;
    let text = fs::read_to_string(&target).map_err(read_error)?;
    let edited = edit(&text).map_err(|source| Error::Edit {
        path: path.to_owned(),
        source,
    })?;
    if edited == text {
        return Ok(());
    }
    replace(&target, &edited).map_err(|source| Error::Write {
        path: path.to_owned(),
        source,
    })
}

/// Replaces the file at `path` in one step, so that a crash leaves either the
/// old text or the new.
fn replace(path: &Path, text: &str) -> io::Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".new");
    let new = path.with_file_name(name);
    let written = fs::File::create(&new).and_then(|mut file| {
        io::Write::write_all(&mut file, text.as_bytes())?;
        file.set_permissions(fs::metadata(path)?.permissions())?;
        file.sync_all()
    });
    written
        .and_then(|()| fs::rename(&new, path))
        .inspect_err(|_| {
            // The error being returned matters more than a leftover file.
            let _ = fs::remove_file(&new);
        })
}

fn definition(text: &str, changes: &Changes) -> Result<String, EditError> {
    let mut document: DocumentMut = text.parse()?;
    if let Some(memory) = changes.memory {
        set(document.as_table_mut(), "memory", i64::from(memory));
    }
    if let Some(machine) = changes.machine {
        set(document.as_table_mut(), "machine", machine_key(machine));
    }
    if let Some(display) = changes.display {
        set(document.as_table_mut(), "display", display_key(display));
    }
    if let Some(autostart) = changes.autostart {
        set(document.as_table_mut(), "autostart", autostart);
    }
    match changes.network {
        None => {}
        Some(None) => {
            document.remove("network");
        }
        Some(Some(model)) => set(table(&mut document, "network")?, "model", nic_key(model)),
    }
    let edited = document.to_string();
    toml::from_str::<Definition>(&edited)?;
    Ok(edited)
}

fn default_vm(text: &str, id: &str) -> Result<String, EditError> {
    let mut document: DocumentMut = text.parse()?;
    set(document.as_table_mut(), "default_vm", id);
    let edited = document.to_string();
    toml::from_str::<Settings>(&edited)?;
    Ok(edited)
}

fn usb_kept(text: &str, id: UsbId, kept: bool) -> Result<String, EditError> {
    let is_listed = |item: &Value| {
        item.as_str()
            .and_then(|item| item.parse::<UsbId>().ok())
            .is_some_and(|item| item == id)
    };
    let mut document: DocumentMut = text.parse()?;
    let keep = table(&mut document, "usb")?
        .entry("keep")
        .or_insert_with(|| value(Array::new()))
        .as_array_mut()
        .ok_or(EditError::NotAList { key: "usb.keep" })?;
    if !kept {
        keep.retain(|item| !is_listed(item));
    } else if !keep.iter().any(is_listed) {
        keep.push(id.to_string());
    }
    let edited = document.to_string();
    toml::from_str::<Settings>(&edited)?;
    Ok(edited)
}

/// Sets `key`, keeping the spacing and comment around a value already there.
fn set(table: &mut dyn TableLike, key: &str, new: impl Into<Value>) {
    let mut new = new.into();
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
        None => {
            table.insert(key, value(new));
        }
    }
}

/// The table `key`, added if it is missing.
fn table<'a>(
    document: &'a mut DocumentMut,
    key: &'static str,
) -> Result<&'a mut dyn TableLike, EditError> {
    document
        .entry(key)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or(EditError::NotATable { key })
}

fn machine_key(machine: Machine) -> &'static str {
    match machine {
        Machine::Pc => "pc",
        Machine::Q35 => "q35",
    }
}

fn display_key(display: Display) -> &'static str {
    match display {
        Display::Std => "std",
        Display::Cirrus => "cirrus",
        Display::Bochs => "bochs",
        Display::VirtioGpu => "virtio_gpu",
    }
}

fn nic_key(model: NicModel) -> &'static str {
    match model {
        NicModel::Rtl8139 => "rtl8139",
        NicModel::Ne2kIsa => "ne2k_isa",
        NicModel::E1000 => "e1000",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XP: &str = "\
# The family's old computer.
name = \"Windows XP\"
class = \"primary\"
memory = 512  # as it had
display = \"cirrus\"

[[disks]]
path = \"disk.qcow2\"

[network]
model = \"rtl8139\" # built into XP
";

    #[test]
    fn definitions_keep_their_comments() {
        let cases = [
            ("nothing", Changes::default(), XP.to_owned()),
            (
                "values in place",
                Changes {
                    memory: Some(1024),
                    display: Some(Display::Std),
                    network: Some(Some(NicModel::E1000)),
                    ..Changes::default()
                },
                XP.replace("512", "1024")
                    .replace("cirrus", "std")
                    .replace("rtl8139", "e1000"),
            ),
            (
                "a value that was left out",
                Changes {
                    machine: Some(Machine::Q35),
                    ..Changes::default()
                },
                XP.replace("\"cirrus\"\n", "\"cirrus\"\nmachine = \"q35\"\n"),
            ),
            (
                "no network adapter",
                Changes {
                    network: Some(None),
                    ..Changes::default()
                },
                XP.replace("\n[network]\nmodel = \"rtl8139\" # built into XP\n", ""),
            ),
        ];
        for (what, changes, expected) in cases {
            let edited = definition(XP, &changes).expect(what);
            assert_eq!(edited, expected, "{what}");
        }
    }

    #[test]
    fn definitions_take_every_choice() {
        let base = "name = \"VM\"\nclass = \"portable\"\nmemory = 64\n";
        let machines = [Machine::Pc, Machine::Q35];
        let displays = [
            Display::Std,
            Display::Cirrus,
            Display::Bochs,
            Display::VirtioGpu,
        ];
        let adapters = [
            None,
            Some(NicModel::Rtl8139),
            Some(NicModel::Ne2kIsa),
            Some(NicModel::E1000),
        ];
        for machine in machines {
            for display in displays {
                for network in adapters {
                    let changes = Changes {
                        memory: Some(128),
                        machine: Some(machine),
                        display: Some(display),
                        network: Some(network),
                        autostart: Some(true),
                    };
                    let edited = definition(base, &changes).expect("a valid definition");
                    let read: Definition = toml::from_str(&edited).expect("a definition");
                    let model = read.network.map(|network| network.model);
                    assert_eq!(
                        (
                            read.memory,
                            read.machine,
                            read.display,
                            model,
                            read.autostart
                        ),
                        (128, machine, display, network, true),
                        "{edited}"
                    );
                }
            }
        }
    }

    #[test]
    fn settings_keep_their_comments() {
        let id: UsbId = "0bda:8153".parse().expect("an id");
        let bare = "default_vm = \"xp\" # for now\n";
        let listed = "default_vm = \"xp\"\n[usb]\n# Bluetooth\nkeep = [\"8087:0a2b\"]\n";
        let cases = [
            (
                bare,
                true,
                "default_vm = \"xp\" # for now\n\n[usb]\nkeep = [\"0bda:8153\"]\n",
            ),
            (
                listed,
                true,
                "default_vm = \"xp\"\n[usb]\n# Bluetooth\nkeep = [\"8087:0a2b\", \"0bda:8153\"]\n",
            ),
            (listed, false, listed),
            (
                "default_vm = \"xp\"\n[usb]\nkeep = [\"8087:0a2b\", \"0BDA:8153\"]\n",
                false,
                "default_vm = \"xp\"\n[usb]\nkeep = [\"8087:0a2b\"]\n",
            ),
            (
                "default_vm = \"xp\"\n[usb]\nkeep = [\"0BDA:8153\"]\n",
                true,
                "default_vm = \"xp\"\n[usb]\nkeep = [\"0BDA:8153\"]\n",
            ),
        ];
        for (text, kept, expected) in cases {
            assert_eq!(
                usb_kept(text, id, kept).expect("valid settings"),
                expected,
                "{kept} {text}"
            );
        }
        assert_eq!(
            default_vm(bare, "win7").expect("valid settings"),
            "default_vm = \"win7\" # for now\n"
        );
    }

    #[test]
    fn broken_files_are_refused() {
        let memory = Changes {
            memory: Some(64),
            ..Changes::default()
        };
        let cases = ["name = ", "name = \"VM\"\n", "network = 3\n"];
        for text in cases {
            assert!(definition(text, &memory).is_err(), "{text:?}");
        }
        let id: UsbId = "0bda:8153".parse().expect("an id");
        for text in ["default_vm = \"xp\"\nusb = 3", "[usb]\nkeep = []"] {
            assert!(usb_kept(text, id, true).is_err(), "{text:?}");
        }
    }

    #[test]
    fn files_are_replaced_and_links_kept() {
        let dir = std::env::temp_dir().join(format!("backplane-edit-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("a directory");
        let real = dir.join("real.toml");
        fs::write(&real, "default_vm = \"xp\"\n").expect("settings");
        std::os::unix::fs::symlink(&real, dir.join(SETTINGS_FILE)).expect("a link");

        set_default_vm(&dir, "win7").expect("the settings change");

        let linked = fs::symlink_metadata(dir.join(SETTINGS_FILE)).expect("the link");
        assert!(linked.is_symlink());
        assert_eq!(
            fs::read_to_string(&real).expect("settings"),
            "default_vm = \"win7\"\n"
        );
        assert_eq!(fs::read_dir(&dir).expect("the directory").count(), 2);
        fs::remove_dir_all(&dir).expect("cleaned up");
    }
}
