//! The machine, from the DMI table, procfs and the host's os-release, and
//! the space the VMs take.

use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

use backplane_protocol::control::system::{DiskFile, Firmware, Machine, Storage, VmStorage};
use tracing::debug;

use super::{Error, parse, parse_file, read};

const DMI: &str = "/sys/class/dmi/id";

pub fn read_machine() -> Result<Machine, Error> {
    let dmi = |name: &str| {
        fs::read_to_string(Path::new(DMI).join(name))
            .map(|text| text.trim().to_owned())
            .unwrap_or_default()
    };
    let (vendor, model) = parse::machine_model(
        &dmi("sys_vendor"),
        &dmi("product_name"),
        &dmi("product_version"),
    );
    let processor = parse::cpuinfo(&read(Path::new("/proc/cpuinfo"))?);
    let memory = parse_file("/proc/meminfo", parse::meminfo)?.total;
    let os = fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|text| parse::os_name(&text))
        .unwrap_or_else(|| "Linux".to_owned());
    Ok(Machine {
        vendor,
        model,
        processor: processor.model,
        cores: processor.cores,
        threads: processor.threads,
        memory,
        firmware: if Path::new("/sys/firmware/efi").exists() {
            Firmware::Uefi
        } else {
            Firmware::Bios
        },
        firmware_version: dmi("bios_version"),
        os,
        kernel: read(Path::new("/proc/sys/kernel/osrelease"))?
            .trim()
            .to_owned(),
        kvm: Path::new("/dev/kvm").exists(),
        virtualization: processor.virtualization,
        uptime: parse_file("/proc/uptime", parse::uptime)?,
    })
}

/// The filesystem holding `dir`, and the space each VM's disks take. The
/// disks may live elsewhere; each is measured where it is.
pub fn read_storage(dir: &Path, vms: &[(String, Vec<PathBuf>)]) -> Result<Storage, Error> {
    let stat = rustix::fs::statvfs(dir).map_err(|source| Error::Statvfs {
        path: dir.to_owned(),
        source,
    })?;
    Ok(Storage {
        total: stat.f_blocks * stat.f_frsize,
        used: stat.f_blocks.saturating_sub(stat.f_bfree) * stat.f_frsize,
        available: stat.f_bavail * stat.f_frsize,
        vms: vms
            .iter()
            .map(|(name, disks)| VmStorage {
                name: name.clone(),
                disks: disks.iter().map(|path| disk_file(path)).collect(),
            })
            .collect(),
    })
}

/// A disk's name and the space it takes, which for a sparse image is less
/// than its size. One that cannot be read has no size, which the page shows.
fn disk_file(path: &Path) -> DiskFile {
    let size = fs::metadata(path)
        .inspect_err(|error| debug!(path = %path.display(), %error, "disk unreadable"))
        .ok()
        .map(|metadata| metadata.blocks() * 512);
    DiskFile {
        name: path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ),
        size,
    }
}
