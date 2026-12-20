# Roadmap

## Milestones

### 1. XP boots and is usable

- XP SP3 installed and booting under QEMU with a hand-written command line.
- Networking (NAT), sound, touchpad, and one USB device passed through.
- Shown through QEMU's own display for now.

### 2. Compositor

- Takes KMS, shows the splash, and switches to the guest's first frame.
- Reads input through libinput with exclusive grabs, and forwards it to the guest.
- Power button opens a basic interrupt menu: Resume, Shut down guest, Power off guest.

### 3. Supervisor

- Owns QEMU processes and configuration.
- Several VMs running at once, switchable from the interrupt menu.
- USB pass-through policy.

### 4. Management VM

- Fast-booting VM with the configuration UI.
- vsock control API.

### 5. Native feel

- XP display driver offering the panel's native resolution.
- Battery, lid, and suspend forwarding.

### 6. Beyond

- Network shim driver for XP.
- Graphics acceleration.
- Windows 7 guests.
- Host image on Alpine or Debian.

## Open questions

- **Implementation language** for the supervisor and compositor.
- **Testing approach.**
- **Guest state while the interrupt menu is open:** keep running, or pause?
- **Audio with several running VMs:** only the foreground VM audible, or mixed?
- **Management VM UI toolkit:** what the single UI program draws with.
- **Management VM network access:** local only, or reachable over the network like ESXi?
- **Background VMs:** keep running, or pause when not in the foreground?
