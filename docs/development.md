# Development

## Repository layout

| Path | Contents |
|---|---|
| `docs/` | Design documents |
| `host/backplanectl/` | Command-line client of the control API the management VM uses |
| `host/backplaned/` | Main service |
| `host/displayd/` | Compositor |
| `host/lib/backplane-config/` | VM definitions, shared by the host services |
| `host/lib/backplane-qmp/` | QMP client for talking to QEMU |
| `host/lib/backplane-service/` | Plumbing shared by the host services: signals, sockets, error reporting |
| `host/protocol/` | Messages between the host services |
| `host/vm/` | QEMU parent process |
| `manager/` | The management VM's UI program |
| `guest/linux/agent/` | Reference guest services agent for Linux guests |
| `guest/win-9x/` | Guest drivers for Windows 9x |
| `guest/win-nt/` | Guest drivers for Windows NT (2000, XP) |
| `guest/win-vista/` | Guest drivers for Windows Vista and 7 |
| `os/bp-host/` | Build definition for the host OS |
| `os/bp-manager/` | Build definition for the management VM OS |
| `os/nix-dev/` | Build definition for the NixOS development environment |
| `website/` | The [website](../website/README.md), including the web edition of the handbook |

See [architecture](architecture.md) for what each host service does.

## Machine

Development happens on the target laptop, running NixOS. The published host image will be NixOS too; see [host OS](host-os.md).

## Environment

- `os/nix-dev/flake.nix` provides the dev shell: the Rust toolchain, QEMU, libdrm, libinput, and libudev. Enter it with `just shell`.
- `just` runs the common tasks: `just fmt`, `just lint`, `just check`, `just build`.
- Check that the QEMU build has D-Bus display support (`-display dbus`) before depending on it.

## CI

GitHub Actions runs on pushes to main and on pull requests. All but the website build inside the same Nix dev shell:

- `just check` and `cargo test --workspace`.
- `reuse lint`.
- `just manager-image`'s build, when the management VM's flake, `host/`, `manager/` or the Cargo files change. The run's summary gives the image's size.
- `just website`, when the website, the handbook, or the fonts and images they use change. On main, it also publishes the site.

The Nix store is kept in GitHub's Actions cache, so the management VM's kernel is only rebuilt when its configuration or nixpkgs changes. Nothing that needs KMS, input hardware or KVM runs in CI; try those on the test laptop.

## Running `displayd`

`displayd` needs DRM master and the input devices, so it cannot run inside a desktop session.

1. Stop the display manager.
2. Set logind's power key handling to ignore, through the NixOS logind settings, so the power button reaches `displayd`.
3. Make sure your user can open `/dev/dri/card*` and `/dev/input/event*` (the `video` and `input` groups), or run as root.
4. Start `displayd` from a TTY, for example with `just displayd --exit-after 30`.

Started from a TTY, `displayd` switches the VT to graphics mode and restores it on exit. Started over SSH, it leaves the console alone. It drives the first DRM card in `/dev/dri`; use `--card` to pick a different one.

### Showing a guest

The services run as systemd user units of your user, so they share `~/vm` and `$XDG_RUNTIME_DIR`.

1. Put the VM's `vm.toml` and disks in `~/vm/<id>/`. Its `extra_args` go to QEMU, for example `["-cdrom", "xp.iso", "-boot", "d"]` to install.
2. Name the VM to start in `~/backplane.toml`: `default_vm = "xp"`.
3. Build with `cargo build --release`, then run `just install-units` from the dev shell. It links the units in `os/nix-dev/systemd/` and points them at the dev shell's QEMU. Nothing is enabled at boot.
4. Start `backplaned`: `systemctl --user start backplaned`. It starts `backplane-vm@<id>.service` for the default VM, and for each portable VM with `autostart = true`.
5. Start `displayd` by hand, with a safety net: `target/release/displayd --exit-after 120`.

`displayd` keeps the splash up until it reaches `backplaned` and the guest draws its first frame. `backplaned` and `displayd` can each be restarted while the VMs keep running; they reconnect. `backplaned` starts the boot VMs only once: it leaves `backplaned.started` in `$XDG_RUNTIME_DIR/backplane` and removes it once every VM has shut down, so the next start counts as a fresh boot. Stopping `backplane-vm@<id>.service` presses the guest's power button, and kills QEMU if the guest has not shut down within two minutes.

To run a VM without systemd, use `just vm ~/vm/<id>`.

### USB pass-through

QEMU runs as your user, so it needs read and write access to the device nodes under `/dev/bus/usb`, which udev normally gives to root alone. On NixOS, a rule such as this gives them to a group your user is in:

```nix
services.udev.extraRules = ''
  SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", GROUP="backplane", MODE="0660"
'';
users.groups.backplane.members = [ "your-user" ];
```

A device QEMU cannot open stays on the host, and `backplaned` logs why.

To keep a device on the host, list it in `~/backplane.toml`:

```toml
[usb]
keep = ["8087:0a2b"]
```

`target/release/backplanectl usb` lists the devices and where each one is. `backplanectl usb redirect <port> <vm>` moves one to a running VM, and `backplanectl usb return <port>` sends it back to where the rules put it.

`backplanectl` speaks the same [control API](management-vm.md#control-api) as the management VM, over the control socket. `backplanectl vm` lists the VMs, and its subcommands start, show and power them. `backplanectl watch` prints the updates the management VM would get, as they happen.

### Trying guest services

`guest/linux/agent` builds `backplane-agent`, a reference [guest services](guest-platform.md#guest-services) agent for Linux guests. It says hello, answers heartbeats and logs what it receives.

1. Set the primary VM's transport in its `vm.toml`, `guest_services = "vsock"` or `"serial"`, and start it.
2. Build `backplane-agent` for the guest and copy it in. A binary built in the Nix dev shell looks for its loader in the Nix store, so as it is it runs only in a NixOS guest; elsewhere, build it outside the dev shell or as a static binary.
3. Run it as root, or as a user who can open the device: `backplane-agent` over vsock, or `backplane-agent --serial /dev/ttyS1` over COM2. `RUST_LOG=debug` shows each heartbeat.
4. `backplanectl vm` shows whether the guest is responsive, and `backplanectl watch` prints the change when it starts or stops answering. The management VM's Environments page shows it as **Integration**.

`backplane-agent switch-to <vm>` and `backplane-agent settings` link, ask Backplane to switch VMs or open Settings, and leave. Over a serial port they share the port with a running agent, so stop that first. Backplane acts on them only while the guest is foreground.

For vsock, QEMU needs `/dev/vhost-vsock`, as for the [management VM](#running-the-management-vm), and the guest kernel needs `vmw_vsock_virtio_transport`.

## Running the management VM

`os/bp-manager` builds the [management VM](management-vm.md)'s kernel and initramfs with Nix. `just manager-run` builds them into `target/bp-manager` and boots them in QEMU. It does not use KVM, so it also runs in WSL, slowly; pass `-enable-kvm` on the laptop. Kernel messages and the UI's log go to the terminal through the serial console.

To run it under Backplane, copy `bzImage` and `initrd` to the laptop and give it a VM directory:

```toml
name = "Backplane Setup"
class = "management"
memory = 512
machine = "q35"
display = "virtio_gpu"

[kernel]
image = "bzImage"
initrd = "initrd"
```

It then appears under **Switch to…** in the interrupt menu. `vm` gives it virtio input devices, the only ones its kernel drives, and its Environments page shows `backplaned`'s VMs over vsock. QEMU needs access to `/dev/vhost-vsock` for that, which usually means membership of the `kvm` group. `just manager-run` leaves vsock out, so it runs anywhere; add `-device vhost-vsock-pci,guest-cid=3` to connect it to a `backplaned` on the same machine. WSL has `/dev/vhost-vsock` too, behind the same group.

The UI can also be looked at without a VM: `cargo run -p backplane-manager --example screenshot -- out.png [scene [width height]]` renders it with sample data to a PNG; scenes are named after the design canvas's artboards, and `--list` prints them. The design it follows is laid out for 800×600 and stretches to larger screens. `manager/scripts/make-fonts.sh` regenerates its Nunito Sans fonts from the upstream variable font.

The kernel is `tinyconfig` with the options in `os/bp-manager/kernel.config`, all built in. The build fails if one of them does not make it into the final configuration, as happens when its dependencies are missing.

## Staying in control

`displayd` takes exclusive grabs on every input device (see [input](input.md#development-safety)). Keep SSH access to the laptop at all times while developing.

- Grabs are released by the kernel when `displayd` exits for any reason, crashes included, so killing it over SSH always returns the keyboard.
- `--exit-after <seconds>` makes `displayd` exit on its own. Use it until the grab watchdog exists.
