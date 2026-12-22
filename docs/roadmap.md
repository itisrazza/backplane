# Roadmap

## Milestones

### 1. XP boots and is usable

- XP SP3 installed and booting under QEMU with a hand-written command line.
- Networking (NAT), sound, touchpad, and one USB device passed through.
- Shown through QEMU's own display for now.

### 2. displayd

- Takes KMS, shows the splash, and switches to the guest's first frame.
- Reads input through libinput with exclusive grabs, and forwards it to the guest.
- Power button opens a basic interrupt menu: Resume, Shut down guest, Power off guest.
- Shows a QEMU guest through its D-Bus display and forwards input. Working on venus with Windows XP.
- Follow-ups from testing:
  - Guests larger than the panel are cropped to the top-left, and the pointer can move into the hidden area. Fine for now.
  - Scrolling is untested, and not needed yet.
  - Pick the DRM device by its connected panel, or from configuration. displayd uses the first card for now. Deferred until the management VM runs.

### 3. backplaned and vm

- `vm` launches and parents QEMU; systemd units keep the services running.
- `backplaned` owns configuration and the VM class rules.
- One primary VM plus portable VMs running at once, switchable from the interrupt menu.
- USB pass-through policy for the primary VM, and redirecting a device to a portable VM by hand.
- Switching, autostart, and USB pass-through, redirection and hot-plug are working on venus, with Windows XP and a diskless portable VM.
- Follow-ups from testing:
  - Switching shows the splash for a moment while `displayd` connects to the next VM's display. Holding a display connection to every running VM would make it instant.
  - After `backplaned` restarts, it shows the primary VM rather than whichever VM was in front.
  - venus needs a udev rule giving QEMU the USB device nodes (see [development](development.md#usb-pass-through)).

### 4. Management VM

- Fast-booting VM with the configuration UI.
- vsock control API.
- Outside access for portable VMs.
- The image boots in QEMU and shows the Slint UI. Under KVM on the test laptop, the UI is up 1.4 s after QEMU starts, firmware included.
- The control API serves VM and USB state, with pushed updates, over vsock and to `backplanectl`. The Environments, Devices, Network and System pages show the host's state (see [management VM](management-vm.md#control-api)); the Environments page starts, shows and powers VMs, and the Devices page redirects USB devices. Tried on the test laptop: the manager connects about 2.5 s after QEMU starts, reconnects when `backplaned` restarts, and starts and powers off VMs from the page.
- Follow-ups:
  - The initramfs unpacks to 143 MB, mostly whole packages it carries for a few files (glibc, systemd, glib through libinput, keyboard maps), so the VM needs 512 MB to boot. It should fit in far less.
  - Slint links fontconfig to look for system fonts, though the VM has none and its fonts are built in.

### 5. Native feel

- XP display driver offering the panel's native resolution.
- [Guest services](guest-platform.md#guest-services) inside the VM, answering a heartbeat. A responsive guest gets the power button directly; see [interrupt menu](interrupt-menu.md#later-responsive-guests-get-the-power-button).
  - Done: the protocol over vsock and serial, `backplaned`'s side with heartbeats, **Switch to…** and **Settings** from the guest, the guest's state on the Environments page, and a reference agent for Linux.
  - Next: the XP agent, a Win32 service on COM2 with a tray icon and Control Panel entry; the display list; and sending the power button to a responsive guest.
- Battery, lid, and suspend forwarding.

### 6. Beyond

- Host-handled hardware keys (brightness, radio kill), after the MVP.
- Network shim driver for XP.
- Graphics acceleration.
- Windows 7 guests.
- Published NixOS host image, with updates.
  - Works on most hardware as shipped, with the stock kernel and redistributable firmware. A larger image is an acceptable cost.
  - Owners can add packages, drivers and firmware for more exotic hardware, without risking a machine that no longer boots.
  - Secure Boot support is not a goal.

## Open questions

- **Host updates and added packages:** how updates are delivered, and how an owner's additions carry across them.
- **MVP scope:** which milestones it covers.
- **Guest state while the interrupt menu is open:** keep running, or pause?
- **Audio with several running VMs:** only the foreground VM audible, or mixed?
- **Outside access for portable VMs:** what it covers (network, files, devices) and how the management VM provides it.
- **Background VMs:** keep running, or pause when not in the foreground?
