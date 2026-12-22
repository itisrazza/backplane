# Management VM

The management VM provides Backplane's configuration UI. Think of it as a BIOS setup screen that you can switch to from a running guest, through the [interrupt menu](interrupt-menu.md).

## Requirements

- **Light.** Small memory footprint, so it never competes with guests.
- **Fast.** It boots, connects to the host, and shows its UI in about the time it takes to open a BIOS menu.
- **Isolated.** It has no device access beyond what QEMU gives it, and changes the host only through the control API.

## Structure

- A small Linux kernel, built by Backplane with only the drivers the VM needs, and an initramfs with no general-purpose userland.
- A single UI program, which is also the VM's init. It draws with [Slint](https://slint.dev) straight to the VM's display through KMS, and reads input through libinput. There is no browser and no window system.
- `udevd`, which libinput needs to recognise the keyboard and pointer.
- No network device. It reaches the host only through the control API.
- The VM's display reaches the screen through `displayd`, like any other VM.

## Lifecycle

- It is started on demand when **Settings** is chosen from the interrupt menu.
- If boot time is not fast enough, `backplaned` can keep it running in the background, or snapshot it once booted and restore that.
- It can be stopped when not in use, to free its memory.

## Control API

The management VM talks to `backplaned` over virtio-vsock. The API is small and typed:

- List VMs and their state.
- Create, edit, and delete VM definitions.
- Start, stop, and reset VMs.
- Assign pass-through devices (USB, serial) to VMs.
- Choose the VM that starts at boot.
- Read and change host settings, such as networking.

There is no generic command execution and no file access. Anything the UI needs gets a specific operation in the API.

`vm` gives the management VM vsock address (CID) 3, and `backplaned` listens on port 7300, refusing connections from any other address. The messages are defined in `host/protocol/src/control.rs`. Each request gets one reply, in order. A client that subscribes also gets updates between replies, each carrying the whole new state of what changed, so the UI never polls.

So far the API lists VMs and USB devices, starts, shows and powers VMs, and redirects USB devices. The Environments page is live; the other pages still show sample data.

## Outside access for portable VMs

[Portable VMs](architecture.md#vm-classes) have only the devices redirected to them by hand, and no direct path to the host's network. Their access to the outside world goes through the management VM. What that covers, and how it fits with keeping the management VM light, is an [open question](roadmap.md#open-questions).

## What it configures

- VM definitions: class, memory, disks, devices, firmware options.
- Device assignment policy.
- Host networking (see [guest platform](guest-platform.md#networking)).
- Boot behaviour: default VM, splash.
