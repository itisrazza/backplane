# Input

`displayd` reads all input through libinput, using its udev backend, and forwards events to the foreground VM through QEMU's D-Bus display.

## Exclusive grabs

`displayd` opens every input device itself (libinput's `open_restricted` callback) and issues `EVIOCGRAB` on each one. While a grab is held, no other kernel input handler sees the events. That means no VT switching and no SysRq: every key combination reaches the guest.

## Keyboard

- Keys are forwarded as scancodes, untouched. Ctrl+Alt+Del, the Windows key, and function keys all reach the guest.
- Volume and media keys go to the guest too; XP understands them.

### Host-handled keys

Until the MVP is done, the power button is the only key the host handles. It opens the [interrupt menu](interrupt-menu.md). Every other key belongs to the guest.

After the MVP, a short allowlist of keys the guest has no way to act on may be handled by the host:

| Key | Host action |
|---|---|
| Brightness up/down | Adjusts the panel backlight |
| Radio kill (where present) | Toggles host wireless |

## Pointer

- Touchpad processing (tap-to-click, palm rejection, acceleration, scrolling) is done by libinput on the host.
- The guest receives the result through an emulated `usb-tablet`, which gives absolute positioning and needs no driver on XP.

## USB keyboards and mice

USB HID keyboards and mice stay on the host by default. They are handled by libinput like built-in devices, so they behave the same and follow the foreground VM when it changes. One can be [redirected by hand](guest-platform.md#usb-pass-through) to a single VM, such as a mouse with buttons only its guest driver understands; while it is, the host cannot read it.

## Power button

- On the host, logind must not handle the power key (`HandlePowerKey=ignore`), or must not run at all.
- `displayd` reads the ACPI power button from its evdev device. A short press opens the interrupt menu.
- Holding the button forces a hard power-off in firmware. This stays as the last-resort escape and needs no work from Backplane.

## Development safety

An exclusive grab with a bug in it locks you out of the machine. During development:

- Keep SSH access to the host.
- Run a watchdog that releases the grabs and restores the console if `displayd` stops responding.
