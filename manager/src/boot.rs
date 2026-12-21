//! Bringing up the VM as its init: filesystems, the console, and udev, which
//! libinput needs to find the keyboard and pointer.

use std::{
    io,
    path::{Path, PathBuf},
    process::{Command, ExitStatus},
};

use rustix::{
    fs::{Mode, OFlags},
    mount::{MountFlags, mount},
};
use tracing::{error, info};

/// Where the initramfs puts udev's programs.
const UDEVD: &str = "/bin/udevd";
const UDEVADM: &str = "/bin/udevadm";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("failed to create {path}")]
    CreateDir {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to mount {fstype} on {path}")]
    Mount {
        fstype: &'static str,
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to attach to the console")]
    Console(#[source] io::Error),
    #[error("failed to run {program}")]
    Spawn {
        program: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("{program} {args:?} failed ({status})")]
    Failed {
        program: &'static str,
        args: &'static [&'static str],
        status: ExitStatus,
    },
}

/// Mounts `/dev` and makes the kernel console the standard streams. The
/// initramfs has no device nodes of its own, so init starts with none.
pub fn prepare_console() -> Result<(), Error> {
    mount_fs("devtmpfs", "/dev")?;
    let console = rustix::fs::open("/dev/console", OFlags::RDWR | OFlags::NOCTTY, Mode::empty())
        .map_err(|errno| Error::Console(errno.into()))?;
    [
        rustix::stdio::dup2_stdin,
        rustix::stdio::dup2_stdout,
        rustix::stdio::dup2_stderr,
    ]
    .into_iter()
    .try_for_each(|dup| dup(&console))
    .map_err(|errno| Error::Console(errno.into()))
}

/// Mounts the remaining filesystems and starts udev.
pub fn prepare() -> Result<(), Error> {
    mount_fs("proc", "/proc")?;
    mount_fs("sysfs", "/sys")?;
    mount_fs("tmpfs", "/run")?;
    mount_fs("tmpfs", "/tmp")?;

    run(UDEVD, &["--daemon"])?;
    run(UDEVADM, &["trigger", "--action=add", "--type=subsystems"])?;
    run(UDEVADM, &["trigger", "--action=add", "--type=devices"])?;
    run(UDEVADM, &["settle"])?;
    info!("udev has settled");
    Ok(())
}

fn mount_fs(fstype: &'static str, path: &str) -> Result<(), Error> {
    let path = Path::new(path);
    match std::fs::create_dir(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(source) => {
            return Err(Error::CreateDir {
                path: path.to_owned(),
                source,
            });
        }
    }
    mount(fstype, path, fstype, MountFlags::NOSUID, None).map_err(|errno| Error::Mount {
        fstype,
        path: path.to_owned(),
        source: errno.into(),
    })
}

fn run(program: &'static str, args: &'static [&'static str]) -> Result<(), Error> {
    let status = Command::new(program)
        .args(args)
        .status()
        .map_err(|source| Error::Spawn { program, source })?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::Failed {
            program,
            args,
            status,
        })
    }
}

/// Powers the VM off. Init calls this rather than exiting.
pub fn power_off() -> ! {
    rustix::fs::sync();
    if let Err(errno) = rustix::system::reboot(rustix::system::RebootCommand::PowerOff) {
        error!(%errno, "failed to power off");
    }
    loop {
        std::thread::park();
    }
}
