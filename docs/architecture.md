# Architecture

## Host components

The host services live in `host/`.

```
supervisord ─── starts and restarts host services
  ├── displayd ─── KMS, libinput, splash, interrupt menu
  ├── backplaned ─ VM definitions, VM class rules, device policy, control API
  └── vm ───────── one per running VM, parent of its QEMU instance
        └── QEMU
```

### supervisord

The process manager. It starts `displayd`, `backplaned`, and `vm` processes, and restarts them if they fail. On the final host OS it may run as PID 1 in place of the distribution's init. Until the host moves off NixOS, systemd units run the services instead.

### backplaned

The main service.

- Holds the configuration: which VMs exist, their class and devices, and which start at boot: the default primary VM, and any portable VMs marked `autostart`. Each VM is a directory, `~/vm/<id>/` in the service user's home, holding a `vm.toml` definition beside its qcow2 disks.
- Enforces the [VM class](#vm-classes) rules.
- Decides where pass-through devices go (USB, serial).
- Tells `displayd` which VM is in the foreground, and acts on interrupt menu choices.
- Serves the control API to the management VM.
- Shuts down the host once every VM has shut down.

### displayd

The compositor. It owns the display and the input devices, and puts other programs' pixels on screen. It implements no Wayland protocol and accepts no Wayland clients: its only clients are QEMU instances, through QEMU's D-Bus display.

- Is DRM master and sets the panel's native mode.
- Shows the splash at boot, then the foreground VM's framebuffer.
- Reads all input through libinput, holds exclusive grabs, and routes events to the foreground VM.
- Draws the [interrupt menu](interrupt-menu.md) when the power button is pressed.

See [display](display.md) and [input](input.md).

### vm

The parent process of one QEMU instance. It launches QEMU, holds its QMP connection, and carries out lifecycle and device operations for `backplaned`. Each running VM, the management VM included, has its own `vm` process.

## VM classes

| | Primary VM | Portable VM | Management VM |
|---|---|---|---|
| Pass-through (USB, serial, Bluetooth) | Yes | Only devices redirected to it by hand | No |
| Running at once | One at a time | Any number | One, started on demand |
| Integration ([guest services](guest-platform.md#guest-services)) | Yes | No | Not applicable |
| Outside access | Through the host | Through the management VM | The [control API](management-vm.md#control-api) only |
| Shown on screen | Yes | Yes, by switching to it | Yes, through **Settings** |

Primary VMs are the dual-boot case: the machine's main OS, integrated as closely as Backplane can manage. Starting a different primary VM means the running one shuts down first.

Portable VMs are ordinary VMs, as in VirtualBox or VMware. You can switch to one and use it with the panel, keyboard, and pointer, but it gets no closer integration. Their disks are standard qcow2 images, so they can be copied to or from other QEMU/KVM hosts, such as libvirt ones, with an export or import step for the definition. They run independently of each other and of the primary VM.

The [management VM](management-vm.md) is part of Backplane itself. It is the only VM that can use the control API.

## Failure isolation

- If `displayd` crashes, VMs keep running. `supervisord` restarts it and it reattaches to each VM's D-Bus display.
- If `backplaned` crashes, VMs keep running under their `vm` processes. `backplaned` reconnects to them when it restarts, and shows the primary VM.
- `displayd` handles pixels and input events, and nothing else. Policy lives in one place, `backplaned`.

## Boot sequence

1. Firmware loads the host kernel, booting quietly with no console output.
2. `supervisord` starts `displayd`, which takes KMS and draws the splash.
3. `supervisord` starts `backplaned`, which starts the default primary VM and the autostart portable VMs.
4. `displayd` keeps the splash up until the guest produces its first frame, then cuts over.

From this point the only visible difference from native hardware is the splash in step 2.

## Switching VMs

Switching is done from the interrupt menu. `backplaned` makes the chosen VM foreground, starting it first if it is not running, and `displayd` connects to that VM's display and sends it input. Background VMs keep running unless configured otherwise.

When the foreground VM shuts down, the primary VM is shown if it is running, otherwise another running VM, otherwise the splash.

## Interfaces

| Between | Transport | Purpose |
|---|---|---|
| backplaned ↔ vm | Local socket | Lifecycle, device assignment, state reports |
| vm ↔ QEMU | QMP | Lifecycle, device hot-plug, ACPI events |
| displayd ↔ QEMU | D-Bus display (peer-to-peer) | Scanouts, damage, keyboard and pointer input |
| displayd ↔ backplaned | Local socket | Screens, VM list, foreground changes, menu actions |
| Management VM ↔ backplaned | virtio-vsock | [Control API](management-vm.md#control-api) |
| Guest agent ↔ backplaned | virtio-vsock, or an emulated serial port through QEMU | [Guest services](guest-platform.md#guest-services) |
| backplanectl ↔ backplaned | Local socket | The same control API, for development and scripting |

Every socket carries [postcard](https://docs.rs/postcard)-encoded messages, typed in a crate shared by the host services and the management VM. On the local sockets, file descriptors, such as a guest's display connection, are passed alongside them. Guest services links carry none.

The management VM's API is the main security boundary: it is small and typed, with no generic command execution or file access.
