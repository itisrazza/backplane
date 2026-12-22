//! Sample data for the dialogues any page opens, and for the first run.

use super::{plain, rows};
use crate::{Data, Icons};

pub fn show(data: &Data, icons: &Icons) {
    data.set_files(rows(&[
        (icons.get_folder(), 0, &["Disc images", "", ""]),
        (icons.get_folder(), 0, &["Virtual disks", "", ""]),
        (icons.get_folder(), 0, &["Floppy images", "", ""]),
        (icons.get_folder(), 0, &["Incoming", "", ""]),
        (icons.get_disc(), 0, &["Drivers.iso", "72 MB", "[date]"]),
    ]));
    data.set_environment_choices(rows(&[
        (icons.get_display(), 0, &["Windows XP", "Primary · Running"]),
        (
            icons.get_display(),
            0,
            &["Windows 2000", "Primary · Stopped"],
        ),
        (icons.get_display(), 0, &["Windows 7", "Primary · Stopped"]),
        (
            icons.get_display(),
            0,
            &["Ubuntu 10.04", "Portable · Stopped"],
        ),
        (icons.get_display(), 0, &["Proxy VM", "Portable · Running"]),
    ]));
    data.set_error_title("Could not start Windows 2000".into());
    data.set_error_heading("Windows 2000 did not start".into());
    data.set_error_text("QEMU stopped as it started. Nothing else was changed.".into());
    data.set_error_details(
        "qemu-system-i386: -drive file=win2k.qcow2:\n  Could not open 'win2k.qcow2':\n  Permission denied"
            .into(),
    );
    data.set_languages(plain(&[
        &["English (New Zealand)"],
        &["English (United Kingdom)"],
        &["English (United States)"],
        &["Română"],
        &["Te reo Māori"],
    ]));
    data.set_first_run_summary(plain(&[
        &["Language", "English (New Zealand)"],
        &["Network", "[Nistor]"],
        &["Time zone", "Pacific/Auckland"],
        &["Name", "strategic-lemon"],
        &["Password", "Not set"],
        &["Default", "Windows XP, installing"],
    ]));
}
