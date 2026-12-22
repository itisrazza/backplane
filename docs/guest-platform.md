# Guest platform

The virtual hardware a guest sees. Each guest gets devices from its own era, so its built-in drivers work where possible.

## Windows XP

| Area | Device | Notes |
|---|---|---|
| Machine | i440FX/PIIX (`-M pc`) | The chipset XP knows best |
| Firmware | SeaBIOS | No boot menu, no POST text |
| Storage | IDE | XP has no built-in AHCI driver. SP2 or later is needed for disks over 137 GB |
| Display | `VGA` / `bochs-display` | See [display](display.md#native-resolution) |
| Pointer | `usb-tablet` | Absolute positioning with no driver |
| Keyboard | PS/2 | Fed by `displayd` |
| USB | EHCI with UHCI companions | XP has no xHCI driver. USB 3 devices run at USB 2 speed |
| Network | RTL8139 | Built-in driver. See [networking](#networking) |
| Audio | AC'97 | |
| Memory | Up to 3.5 GB | 32-bit XP cannot use more without PAE tricks |

## Guest services

A small program running inside a [primary VM](architecture.md#vm-classes), connecting it to Backplane. Portable VMs have none, so with one in the foreground the power button always opens the interrupt menu.

- Answers heartbeats, so Backplane knows the guest is responsive. A responsive guest gets the [power button](interrupt-menu.md#later-responsive-guests-get-the-power-button) directly.
- Offers **Switch to…** and **Settings** from inside the guest: a tray icon, like Boot Camp's on Windows, and a Control Panel entry, like Advanced Startup on Windows 8 and later.

## USB pass-through

- Host USB devices are attached to the guest's emulated EHCI controller through QEMU's `usb-host`.
- The running [primary VM](architecture.md#vm-classes) receives every USB device, as a native install would, apart from:
  - hubs;
  - keyboards and mice, which the host handles (see [input](input.md#usb-keyboards-and-mice));
  - devices the host keeps, listed by vendor and product id in the host settings, such as a USB network adapter the host relies on.
- `backplaned` watches devices come and go, and attaches each one when it is plugged in or when the primary VM starts.
- Any device but a root hub can be redirected by hand to any running VM other than the management VM, whatever the rules above say: a device bound for the primary VM to a portable one, or a keyboard, mouse or kept device to either. It goes back to where the rules put it when that VM shuts down or it is returned, and redirection is forgotten when the device is unplugged. The Devices page and `backplanectl` both do this.
- QEMU cannot pass a hub itself through, so redirecting a hub redirects every device behind it, including those plugged in later. A device behind it goes back when the hub is returned.
- Before redirecting, the Devices page warns what it costs: a keyboard or mouse stops working on the host and in Backplane's menus, a hub takes everything behind it, a kept device may be one the host needs, USB 3 devices fall back to the guest's USB 2 ports, and an older guest may have no driver.
- Bluetooth controllers on laptops are usually USB devices, so a whole controller can be passed to one guest. Only one owner at a time: a guest or the host.

## Serial

Host serial ports can be passed through as QEMU character devices.

## Networking

The host owns the network interfaces, wired and wireless.

- Wireless client interfaces cannot be bridged at layer 2, so guests are routed or NATed rather than bridged.
- The host firewalls guests by default. An unpatched XP machine should not sit directly on any network.
- The primary VM reaches the network through the host. Portable VMs reach it through the [management VM](management-vm.md#outside-access-for-portable-vms).

### Phase 1

The guest sees a wired NIC (RTL8139) with a working connection. Nothing about the real network is visible to it.

### Later: network shim driver

A paravirtual network driver for XP that shows the host's real network in XP's own UI:

- Visible network names, signal strength, and security type, through the NDIS 802.11 OIDs that Wireless Zero Configuration reads.
- Joining a network from XP asks the host to join it.

This needs an NDIS 5.1 miniport built with WDK 7.1, the last driver kit that targets XP.

## Audio

QEMU sends guest audio to the host's sound device. How several running VMs share the speakers is an [open question](roadmap.md#open-questions).

## Time and power

- The guest's clock uses local time (`-rtc base=localtime`), as Windows expects.
- After the host resumes from suspend, guest clocks are resynchronised.
- Laptop state that matters to the guest (battery level, lid) is forwarded where QEMU can emulate it.

## Windows 7

Later. Windows 7 brings built-in AHCI support and a newer driver model, so its device set will differ from XP's.
