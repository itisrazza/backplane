# Architecture

## Components

```
┌──────────────────────────── host (minimal Linux) ────────────────────────────┐
│                                                                              │
│   supervisor ─────── VM lifecycle, device policy, configuration store        │
│     │   ▲                                                                    │
│     │   │ local control socket                                               │
│     │   ▼                                                                    │
│     │  compositor ── KMS, libinput, splash, interrupt menu                   │
│     │     ▲   │                                                              │
│     │     │   │  QEMU D-Bus display (scanouts in, input out)                 │
│     │     │   ▼                                                              │
│     ├──► QEMU: guest VM (Windows XP)                                         │
│     ├──► QEMU: guest VM (…)                                                  │
│     └──► QEMU: management VM ──── vsock control API ────► supervisor         │
│                                                                              │
└──────────────────────────────────────────────────────────────────────────────┘
```

### Supervisor

- Starts, stops, and monitors QEMU processes.
- Holds the configuration: which VMs exist, their devices, which one starts at boot.
- Decides where pass-through devices go (USB, serial) and applies the decision through QMP.
- Serves the control API to the management VM.

### Compositor

A compositor in the sense that it owns the display and the input devices, and puts other programs' pixels on screen. It implements no Wayland protocol and accepts no Wayland clients: its only clients are QEMU instances, through QEMU's D-Bus display.

- Is DRM master and sets the panel's native mode.
- Shows the splash at boot, then the foreground VM's framebuffer.
- Reads all input through libinput, holds exclusive grabs, and routes events to the foreground VM.
- Draws the [interrupt menu](interrupt-menu.md) when the power button is pressed.

See [display](display.md) and [input](input.md).

### QEMU instances

One per running VM, guest or management. Each exposes:

- QMP, used by the supervisor.
- A D-Bus display, used by the compositor.

### Management VM

See [management VM](management-vm.md).

## Why the supervisor and compositor are separate

- A crash in the compositor must not take running VMs with it. The supervisor restarts the compositor, which reattaches to each VM's D-Bus display.
- The compositor deals with untrusted-shaped input (pixels and input events) and stays focused on that. Policy lives in one place, the supervisor.

## Boot sequence

1. Firmware loads the host kernel, booting quietly with no console output.
2. The compositor starts, takes KMS, and draws the splash.
3. The supervisor starts and launches the default guest VM.
4. The compositor keeps the splash up until the guest produces its first frame, then cuts over.

From this point the only visible difference from native hardware is the splash in step 2.

## Switching VMs

Switching is done from the interrupt menu. The supervisor makes the chosen VM foreground. The compositor then flips that VM's framebuffer and sends it input. Background VMs keep running unless configured otherwise.

## Interfaces

| Between | Transport | Purpose |
|---|---|---|
| Supervisor ↔ QEMU | QMP | Lifecycle, device hot-plug, ACPI events |
| Compositor ↔ QEMU | D-Bus display (peer-to-peer) | Scanouts, damage, keyboard and pointer input |
| Compositor ↔ supervisor | Local socket | VM list, foreground changes, menu actions |
| Management VM ↔ supervisor | virtio-vsock | Configuration API |

The management VM's API is the main security boundary: it is small and typed, with no generic command execution or file access.
