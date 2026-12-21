//! The Media page's sample data.

use slint::Image;

use super::{model, plain, rows};
use crate::{Data, Icons, MediaPlace, Transfer};

fn place(icon: Image, name: &str, kind: &str, used_text: &str, used: f32) -> MediaPlace {
    MediaPlace {
        icon,
        name: name.into(),
        kind: kind.into(),
        used_text: used_text.into(),
        used,
    }
}

pub fn show(data: &Data, icons: &Icons) {
    places(data, icons);
    files(data, icons);
    sharing(data);
}

fn places(data: &Data, icons: &Icons) {
    data.set_system_volume(place(icons.get_hdd(), "System volume", "", "", 0.03));
    data.set_attached_drives(model(vec![
        place(
            icons.get_usb_symbol(),
            "ARCHISO",
            "USB flash drive · FAT32",
            "1.1 of 3.7 GiB used",
            0.3,
        ),
        place(
            icons.get_sd_card(),
            "Ventoy",
            "SD card · exFAT",
            "12 of 29 GiB used",
            0.41,
        ),
    ]));
    data.set_network_locations(model(vec![
        place(
            icons.get_hdd_network(),
            "Marte (smb://marte)",
            "SMB share",
            "",
            0.0,
        ),
        place(
            icons.get_globe(),
            "Arch Linux (https://2degrees.co.nz/…)",
            "HTTP mirror",
            "",
            0.0,
        ),
    ]));
}

fn files(data: &Data, icons: &Icons) {
    let checksum = "SHA-256 1e98b80ed9de8d741e2b9d3d9c835a0f2b1a6c4";
    let image = |name, size| {
        [
            name,
            size,
            "",
            "Disc image (ISO)",
            "System volume",
            checksum,
        ]
    };
    let images = [
        image("Visual Studio 2008.iso", "3.4 GiB"),
        image("Windows XP SP3.iso", "589 MiB"),
        image("Windows 7.iso", "3.1 GB"),
        image("Ubuntu 10.04.iso", "699 MB"),
        image("Drivers.iso", "72 MB"),
    ];
    data.set_disc_images(plain(&images.each_ref().map(|cells| &cells[..])));
    data.set_usb_files(rows(&[
        (icons.get_folder(), 0, &["arch", "", "Folder"]),
        (icons.get_folder(), 0, &["boot", "", "Folder"]),
        (icons.get_folder(), 0, &["EFI", "", "Folder"]),
        (icons.get_folder(), 0, &["loader", "", "Folder"]),
        (
            icons.get_file_earmark(),
            0,
            &["shellx64.efi", "1.2 MiB", "EFI program"],
        ),
    ]));
    data.set_attach_targets(plain(&[
        &[
            "Windows XP",
            "Running · CD-ROM: Empty",
            "Windows XP is running: the disc goes in straight away.",
        ],
        &[
            "Windows 2000",
            "Stopped · CD-ROM: Empty",
            "Windows 2000 is stopped: the disc is there when it starts.",
        ],
        &[
            "Windows 7",
            "Stopped · DVD: Windows 7.iso",
            "Windows 7.iso comes out of Windows 7 when it starts.",
        ],
        &[
            "Ubuntu 10.04",
            "Stopped · CD-ROM: Empty",
            "Ubuntu 10.04 is stopped: the disc is there when it starts.",
        ],
    ]));
}

fn sharing(data: &Data) {
    data.set_localsend_name("Strategic Lemon".into());
    data.set_localsend_addresses(model(vec!["100.64.20.20".into(), "192.168.56.1".into()]));
    data.set_localsend_port("53317".into());
    data.set_localsend_sender("Razz's phone".into());
    data.set_localsend_summary("89.9 MiB in all, from 192.168.1.42.".into());
    data.set_incoming_files(plain(&[
        &["IMG_2041.jpg", "3.1 MiB"],
        &["IMG_2042.jpg", "2.8 MiB"],
        &["Driver pack.zip", "84 MiB"],
    ]));
    data.set_sftp_running(true);
    data.set_sftp_address("sftp://192.168.56.1:2222".into());
    data.set_sftp_user("backplane".into());
    data.set_sftp_host_key("SHA256:k3F0…9xQ".into());
    data.set_active_transfer(Transfer {
        name: "Visual Studio 2008.iso".into(),
        from: "Marte / Software".into(),
        to: "System volume / Disc images".into(),
        done: 0.5,
        amount: "1.7 GiB of 3.4 GiB".into(),
    });
    data.set_transfers(plain(&[
        &[
            "Visual Studio 2008.iso",
            "Marte → System volume",
            "1.7 of 3.4 GiB",
        ],
        &["Drivers.iso", "LocalSend → System volume", "Complete"],
    ]));
}
