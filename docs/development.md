# Development

## Repository layout

| Path | Contents |
|---|---|
| `docs/` | Design documents |
| `host/backplaned/` | Main service |
| `host/displayd/` | Compositor |
| `host/lib/backplane-config/` | VM definitions, shared by the host services |
| `host/lib/backplane-qmp/` | QMP client for talking to QEMU |
| `host/protocol/` | Messages between the host services |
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

- `os/nix-dev/flake.nix` provides the dev shell: the Rust toolchain, QEMU, libdrm, libinput, and libudev. Enter it with `just shell`.
- `just` runs the common tasks: `just fmt`, `just lint`, `just check`, `just build`.
- Check that the QEMU build has D-Bus display support (`-display dbus`) before depending on it.

## Running `displayd`

`displayd` needs DRM master and the input devices, so it cannot run inside a desktop session.

1. Stop the display manager.
2. Set logind's power key handling to ignore, through the NixOS logind settings, so the power button reaches `displayd`.
3. Make sure your user can open `/dev/dri/card*` and `/dev/input/event*` (the `video` and `input` groups), or run as root.
4. Start `displayd` from a TTY, for example with `just displayd --exit-after 30`.

Started from a TTY, `displayd` switches the VT to graphics mode and restores it on exit. Started over SSH, it leaves the console alone. It drives the first DRM card in `/dev/dri`; use `--card` to pick a different one.

### Showing a guest

Until `backplaned` exists, `displayd` is pointed at one `vm` process by hand. It asks `vm` for a display connection; `vm` gets one from QEMU over QMP (`add_client` with `@dbus-display`) and passes the socket on, so no D-Bus daemon is needed.

1. Put the VM's `vm.toml` and disks in `~/vm/<id>/`. Its `extra_args` go to QEMU, for example `["-cdrom", "xp.iso", "-boot", "d"]` to install.
2. Start the VM over SSH or from another TTY: `just vm ~/vm/xp`.
3. Start `displayd` with that VM's control socket: `just displayd --vm "$XDG_RUNTIME_DIR/backplane/vm/xp.sock" --exit-after 120`.

`vm` exits when QEMU does. Sending it SIGTERM presses the guest's power button.

`displayd` keeps the splash up until the guest's first frame, then shows the guest centred at its own resolution. Input goes to the guest, except the power button. `displayd` exits when the guest's display connection closes.

Run `vm` and `displayd` as the same user, so both use the same `$XDG_RUNTIME_DIR`.

## Staying in control

`displayd` takes exclusive grabs on every input device (see [input](input.md#development-safety)). Keep SSH access to the laptop at all times while developing.

- Grabs are released by the kernel when `displayd` exits for any reason, crashes included, so killing it over SSH always returns the keyboard.
- `--exit-after <seconds>` makes `displayd` exit on its own. Use it until the grab watchdog exists.
