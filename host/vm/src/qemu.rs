use std::{
    ffi::{OsStr, OsString},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::Path,
};

use backplane_config::{
    Audio, AudioModel, Class, Definition, Disk, DiskInterface, Display, Kernel, Machine, Network,
    NicModel, Rtc,
};
use backplane_protocol::vsock::MANAGER_CID;

/// The guest's USB 2 bus, where passed-through devices go. Full and low speed
/// devices on it are served by its USB 1 companion controllers.
pub const USB_BUS: &str = "ehci.0";

pub fn program(machine: Machine) -> &'static str {
    match machine {
        Machine::Pc => "qemu-system-i386",
        Machine::Q35 => "qemu-system-x86_64",
    }
}

/// The size of the host's screen, which virtio-gpu guests are offered as
/// their preferred mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Screen {
    pub width: u16,
    pub height: u16,
}

impl Screen {
    /// Reads `WIDTHxHEIGHT`, as `backplaned` writes it.
    pub fn parse(text: &str) -> Option<Self> {
        let (width, height) = text.trim().split_once('x')?;
        Some(Self {
            width: width.parse().ok().filter(|&width| width > 0)?,
            height: height.parse().ok().filter(|&height| height > 0)?,
        })
    }
}

/// How the guest's agent reaches `backplaned`, resolved from the VM's
/// definition and id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestLink<'a> {
    None,
    Vsock {
        cid: u32,
    },
    /// A serial port whose other end is a socket QEMU serves at `socket`.
    Serial {
        socket: &'a Path,
    },
}

/// QEMU's arguments for `definition`, with its QMP server at `qmp`.
pub fn args(
    definition: &Definition,
    qmp: &Path,
    screen: Option<Screen>,
    guest: GuestLink,
) -> Vec<OsString> {
    [
        vec![os("-name"), escape(OsStr::new(&definition.name))],
        strings(&["-enable-kvm", "-M", machine(definition.machine)]),
        vec![os("-m"), OsString::from(definition.memory.to_string())],
        display(definition.display, screen),
        strings(&["-display", "dbus,p2p=yes"]),
        vec![os("-qmp"), qmp_server(qmp)],
        usb(),
        strings(&["-rtc", rtc(definition.rtc)]),
        definition.disks.iter().flat_map(disk).collect(),
        definition.kernel.as_ref().map(kernel).unwrap_or_default(),
        network(definition.network.as_ref()),
        definition
            .audio
            .as_ref()
            .map(|settings| audio(settings, &definition.name))
            .unwrap_or_default(),
        management(definition.class),
        guest_services(guest),
        definition.extra_args.iter().map(OsString::from).collect(),
    ]
    .concat()
}

fn os(value: &str) -> OsString {
    OsString::from(value)
}

fn strings(values: &[&str]) -> Vec<OsString> {
    values.iter().copied().map(os).collect()
}

/// QEMU splits option values on commas; a literal comma is written twice.
fn escape(value: &OsStr) -> OsString {
    let escaped = value
        .as_bytes()
        .iter()
        .fold(Vec::new(), |mut bytes, &byte| {
            bytes.push(byte);
            if byte == b',' {
                bytes.push(b',');
            }
            bytes
        });
    OsString::from_vec(escaped)
}

fn joined(parts: &[&OsStr]) -> OsString {
    parts.iter().fold(OsString::new(), |mut joined, part| {
        joined.push(part);
        joined
    })
}

fn machine(machine: Machine) -> &'static str {
    match machine {
        Machine::Pc => "pc",
        Machine::Q35 => "q35",
    }
}

fn display(display: Display, screen: Option<Screen>) -> Vec<OsString> {
    match display {
        Display::Std => strings(&["-vga", "std"]),
        Display::Cirrus => strings(&["-vga", "cirrus"]),
        Display::Bochs => strings(&["-vga", "none", "-device", "bochs-display"]),
        Display::VirtioGpu => {
            let device = screen.map_or_else(
                || "virtio-gpu-pci".to_owned(),
                |screen| {
                    format!(
                        "virtio-gpu-pci,xres={},yres={}",
                        screen.width, screen.height
                    )
                },
            );
            [strings(&["-vga", "none", "-device"]), vec![os(&device)]].concat()
        }
    }
}

fn qmp_server(path: &Path) -> OsString {
    joined(&[
        OsStr::new("unix:"),
        &escape(path.as_os_str()),
        OsStr::new(",server=on,wait=off"),
    ])
}

/// EHCI with UHCI companions in one PCI slot, as on ICH9. XP has no xHCI
/// driver, and its USB 2 driver needs the companions for USB 1 devices.
fn usb() -> Vec<OsString> {
    strings(&[
        "-device",
        "ich9-usb-ehci1,id=ehci,addr=1d.7,multifunction=on",
        "-device",
        "ich9-usb-uhci1,masterbus=ehci.0,firstport=0,addr=1d.0,multifunction=on",
        "-device",
        "ich9-usb-uhci2,masterbus=ehci.0,firstport=2,addr=1d.1,multifunction=on",
        "-device",
        "ich9-usb-uhci3,masterbus=ehci.0,firstport=4,addr=1d.2,multifunction=on",
        "-device",
        "usb-tablet,bus=ehci.0",
    ])
}

/// The management VM reaches `backplaned`'s control API over vsock, and its
/// kernel drives only virtio input devices, not USB or PS/2 ones. No other VM
/// gets these devices.
fn management(class: Class) -> Vec<OsString> {
    match class {
        Class::Management => [
            "-device",
            &format!("vhost-vsock-pci,guest-cid={MANAGER_CID}"),
            "-device",
            "virtio-keyboard-pci",
            "-device",
            "virtio-tablet-pci",
        ]
        .map(os)
        .to_vec(),
        Class::Primary | Class::Portable => Vec::new(),
    }
}

/// The serial port is COM2, leaving COM1 for whatever else the guest uses it
/// for.
fn guest_services(guest: GuestLink) -> Vec<OsString> {
    match guest {
        GuestLink::None => Vec::new(),
        GuestLink::Vsock { cid } => vec![
            os("-device"),
            OsString::from(format!("vhost-vsock-pci,guest-cid={cid}")),
        ],
        GuestLink::Serial { socket } => vec![
            os("-chardev"),
            joined(&[
                OsStr::new("socket,id=guest,path="),
                &escape(socket.as_os_str()),
                OsStr::new(",server=on,wait=off"),
            ]),
            os("-device"),
            os("isa-serial,chardev=guest,index=1"),
        ],
    }
}

fn rtc(rtc: Rtc) -> &'static str {
    match rtc {
        Rtc::Localtime => "base=localtime",
        Rtc::Utc => "base=utc",
    }
}

fn disk(disk: &Disk) -> Vec<OsString> {
    let interface = match disk.interface {
        DiskInterface::Ide => ",if=ide",
    };
    vec![
        os("-drive"),
        joined(&[
            OsStr::new("file="),
            &escape(disk.path.as_os_str()),
            OsStr::new(interface),
        ]),
    ]
}

/// QEMU takes these options' values whole, so commas are not escaped.
fn kernel(kernel: &Kernel) -> Vec<OsString> {
    let initrd = kernel
        .initrd
        .iter()
        .flat_map(|initrd| [os("-initrd"), initrd.clone().into_os_string()]);
    let command_line = kernel
        .command_line
        .iter()
        .flat_map(|command_line| [os("-append"), OsString::from(command_line)]);
    [os("-kernel"), kernel.image.clone().into_os_string()]
        .into_iter()
        .chain(initrd)
        .chain(command_line)
        .collect()
}

fn network(network: Option<&Network>) -> Vec<OsString> {
    let Some(network) = network else {
        return strings(&["-nic", "none"]);
    };
    let model = match network.model {
        NicModel::Rtl8139 => "user,model=rtl8139",
        NicModel::Ne2kIsa => "user,model=ne2k_isa",
        NicModel::E1000 => "user,model=e1000",
    };
    strings(&["-nic", model])
}

// TODO: send guest audio to the host's sound device. How several VMs share it
// is an open question, so for now the guest gets a sound card and silence.
/// The guest's sound goes to the host's `PipeWire`, as a stream named after
/// the VM, so the host's volume applies to it.
fn audio(audio: &Audio, name: &str) -> Vec<OsString> {
    let device = match audio.model {
        AudioModel::Sb16 => "sb16,audiodev=snd",
        AudioModel::Ac97 => "AC97,audiodev=snd",
    };
    let backend = joined(&[
        OsStr::new("pipewire,id=snd,out.stream-name="),
        &escape(OsStr::new(name)),
    ]);
    [
        vec![os("-audiodev"), backend],
        strings(&["-device", device]),
    ]
    .concat()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use backplane_config::{Class, Display};

    use super::{Audio, AudioModel, GuestLink, Screen, audio, display, guest_services, management};

    #[test]
    fn screen_sizes() {
        let cases = [
            ("1366x768", Some((1366, 768))),
            ("1920x1080\n", Some((1920, 1080))),
            ("0x768", None),
            ("1366", None),
            ("1366x", None),
            ("wide x tall", None),
            ("", None),
        ];
        for (text, expected) in cases {
            let parsed = Screen::parse(text).map(|screen| (screen.width, screen.height));
            assert_eq!(parsed, expected, "{text:?}");
        }
    }

    #[test]
    fn only_virtio_gpu_takes_the_screen_size() {
        let screen = Some(Screen {
            width: 1366,
            height: 768,
        });
        let cases = [
            (
                Display::VirtioGpu,
                screen,
                "virtio-gpu-pci,xres=1366,yres=768",
            ),
            (Display::VirtioGpu, None, "virtio-gpu-pci"),
            (Display::Bochs, screen, "bochs-display"),
        ];
        for (kind, screen, device) in cases {
            let args = display(kind, screen);
            assert_eq!(args.last().unwrap(), device, "{kind:?}");
        }
    }

    #[test]
    fn audio_goes_to_pipewire() {
        let settings = Audio {
            model: AudioModel::Ac97,
        };
        assert_eq!(
            audio(&settings, "Windows XP, SP3"),
            [
                "-audiodev",
                "pipewire,id=snd,out.stream-name=Windows XP,, SP3",
                "-device",
                "AC97,audiodev=snd",
            ]
        );
    }

    #[test]
    fn guest_services_devices() {
        let cases = [
            (GuestLink::None, vec![]),
            (
                GuestLink::Vsock { cid: 70000 },
                vec!["-device", "vhost-vsock-pci,guest-cid=70000"],
            ),
            (
                GuestLink::Serial {
                    socket: Path::new("/run/user/1000/backplane/vm/a,b.guest"),
                },
                vec![
                    "-chardev",
                    "socket,id=guest,path=/run/user/1000/backplane/vm/a,,b.guest,server=on,wait=off",
                    "-device",
                    "isa-serial,chardev=guest,index=1",
                ],
            ),
        ];
        for (guest, expected) in cases {
            assert_eq!(guest_services(guest), expected, "{guest:?}");
        }
    }

    #[test]
    fn only_the_management_vm_gets_vsock_and_virtio_input() {
        let cases = [
            (
                Class::Management,
                vec![
                    "-device",
                    "vhost-vsock-pci,guest-cid=3",
                    "-device",
                    "virtio-keyboard-pci",
                    "-device",
                    "virtio-tablet-pci",
                ],
            ),
            (Class::Primary, vec![]),
            (Class::Portable, vec![]),
        ];
        for (class, expected) in cases {
            assert_eq!(management(class), expected, "{class:?}");
        }
    }
}
