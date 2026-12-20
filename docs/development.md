# Development

## Repository layout

| Path | Contents |
|---|---|
| `docs/` | Design documents |
| `host/backplaned/` | Main service |
| `host/displayd/` | Compositor |
| `host/supervisord/` | Process manager |
| `host/vm/` | QEMU parent process |
| `guest/win-9x/` | Guest drivers for Windows 9x |
| `guest/win-nt/` | Guest drivers for Windows NT (2000, XP) |
| `guest/win-vista/` | Guest drivers for Windows Vista and 7 |
| `os/bp-host/` | Build definition for the host OS |
| `os/bp-manager/` | Build definition for the management VM OS |
| `os/nix-dev/` | Build definition for the NixOS development environment |

See [architecture](architecture.md) for what each host service does.

## Machine

Development happens on the target laptop, running NixOS. Once the shape of the host is settled, the host image moves to Alpine or Debian for wider driver support.

## Environment

- A Nix flake provides the dev shell: QEMU, libdrm, libinput, and D-Bus libraries.
- Check that the QEMU build has D-Bus display support (`-display dbus`) before depending on it.

## Running `displayd`

`displayd` needs DRM master and the input devices, so it cannot run inside a desktop session.

1. Stop the display manager.
2. Set logind's power key handling to ignore, through the NixOS logind settings, so the power button reaches `displayd`.
3. Start `displayd` from a TTY or over SSH.

## Staying in control

`displayd` takes exclusive grabs on every input device (see [input](input.md#development-safety)). Keep SSH access to the laptop at all times while developing, and keep the grab watchdog enabled.
