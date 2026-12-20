# Development

## Machine

Development happens on the target laptop, running NixOS. Once the shape of the host is settled, the host image moves to Alpine or Debian for wider driver support.

## Environment

- A Nix flake provides the dev shell: QEMU, libdrm, libinput, and D-Bus libraries.
- Check that the QEMU build has D-Bus display support (`-display dbus`) before depending on it.

## Running the compositor

The compositor needs DRM master and the input devices, so it cannot run inside a desktop session.

1. Stop the display manager.
2. Set logind's power key handling to ignore, through the NixOS logind settings, so the power button reaches the compositor.
3. Start the compositor from a TTY or over SSH.

## Staying in control

The compositor takes exclusive grabs on every input device (see [input](input.md#development-safety)). Keep SSH access to the laptop at all times while developing, and keep the grab watchdog enabled.
