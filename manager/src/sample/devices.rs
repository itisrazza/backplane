//! The Devices page's sample data.

use slint::Image;

use super::{model, plain, rows};
use crate::{Data, Device, Icons};

pub fn show(data: &Data, icons: &Icons) {
    data.set_usb_devices(model(vec![
        usb_device(icons.get_usb_plug(), "[USB flash drive]", "Mass storage"),
        usb_device(icons.get_usb_plug(), "[USB serial adapter]", "Serial"),
        usb_device(icons.get_disc(), "[USB optical drive]", "Mass storage"),
    ]));
    data.set_bluetooth_devices(model(vec![Device {
        icon: icons.get_bluetooth(),
        name: "[headset]".into(),
        subtitle: "Bluetooth · audio".into(),
        first_title: "Status".into(),
        first: plain(&[
            &["State", "Connected"],
            &["Battery", "80%"],
            &["Address", "[aa:bb:cc:dd:ee:ff]"],
        ]),
        ..Device::default()
    }]));
    data.set_built_in_devices(model(built_in(icons)));
    data.set_device_rules(plain(&[
        &["Any", "Hubs", "Kept by the host"],
        &["Any", "Keyboards and mice", "Kept by the host"],
        &["0bda:8153", "USB Ethernet adapter", "Kept by the host"],
        &["1a86:7523", "[USB serial adapter]", "Kept by the host"],
        &["Any", "Everything else", "Primary environment"],
    ]));
    data.set_nearby_bluetooth(rows(&[
        (icons.get_headphones(), 0, &["[keyboard]", "Strong"]),
        (icons.get_broadcast(), 0, &["[phone]", "Fair"]),
        (icons.get_question_circle(), 0, &["Unknown device", "Weak"]),
    ]));
}

fn usb_device(icon: Image, name: &str, class: &str) -> Device {
    Device {
        icon,
        name: name.into(),
        subtitle: "vvvv:pppp · USB 2.0".into(),
        status: "In use by Windows XP".into(),
        status_note: "Given to the running primary environment when it was plugged in.".into(),
        first_title: "Device".into(),
        first: plain(&[
            &["Maker", "[manufacturer]"],
            &["Product", "[product]"],
            &["ID", "vvvv:pppp"],
            &["Class", class],
            &["Speed", "High speed (480 Mbit/s)"],
            &["Port", "Bus 1, port 3"],
        ]),
        can_redirect: true,
        home: "Goes to the running primary environment".into(),
        warning: "The environment needs its own driver for it, which older systems may not have."
            .into(),
        ..Device::default()
    }
}

fn built_in(icons: &Icons) -> Vec<Device> {
    let device = |icon, name: &str, subtitle: &str| Device {
        icon,
        name: name.into(),
        subtitle: subtitle.into(),
        first_title: "Device".into(),
        ..Device::default()
    };
    vec![
        Device {
            first: plain(&[&["Model", "[model]"], &["Size", "[size]"], &["Health", "Good"]]),
            note: "The host keeps the internal disk. Environments get virtual disks on its system volume.".into(),
            ..device(icons.get_device_hdd(), "Internal disk", "[model] · SATA")
        },
        Device {
            first: plain(&[
                &["Kind", "Keyboard"],
                &["Connection", "Internal (PS/2)"],
                &["Layout", "Set in System › Keyboard and mouse"],
            ]),
            second_title: "What environments see".into(),
            second: plain(&[
                &["Keyboard", "Emulated PS/2 keyboard"],
                &["Pointer", "Emulated USB tablet, or PS/2 mouse"],
            ]),
            note: "The host reads every input device and passes key presses on. They cannot be given to an environment.".into(),
            ..device(icons.get_keyboard(), "Keyboard", "Built-in · i8042")
        },
        Device {
            first: plain(&[&["Kind", "Touchpad"], &["Connection", "Internal (I²C)"]]),
            note: "The host reads every input device and passes key presses on. They cannot be given to an environment.".into(),
            ..device(icons.get_mouse(), "Touchpad", "Built-in · I²C HID")
        },
        Device {
            first_title: "Adapter".into(),
            first: plain(&[
                &["Driver", "i915"],
                &["Memory", "Shared"],
                &["Outputs", "eDP-1 (panel), HDMI-A-1"],
            ]),
            second_title: "Panel".into(),
            second: plain(&[&["Mode", "1366×768, 60 Hz"], &["Size", "[size]"]]),
            note: "The host draws the screen. Environments get an emulated adapter, set on their Hardware tab.".into(),
            ..device(icons.get_gpu_card(), "Graphics", "Intel HD Graphics 520 · i915")
        },
        Device {
            first: plain(&[&["Codec", "[codec]"], &["Outputs", "Speakers, headphone jack"]]),
            note: "The host mixes every environment's sound. Set each one's card on its Hardware tab.".into(),
            ..device(icons.get_speaker(), "Speakers", "Built-in · HDA Intel")
        },
    ]
}
