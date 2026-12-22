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

- Next: [shutdown follows the primary VM](#shutdown-follows-the-primary-vm).

#### Shutdown follows the primary VM

Today the host powers off only once every VM has shut down, so a portable VM running a service in the background, such as a proxy or VPN, keeps it on after the primary VM shuts down. Instead, the primary VM's shutdown should bring the rest down with it.

- Each portable VM is marked blocking, the default, or non-blocking. When the primary VM has shut down, what happens depends on the blocking VMs still running:
  - None: the non-blocking VMs and the management VM shut down, then the host powers off.
  - One: switch to it.
  - Several: switch to the management VM.
- While a blocking VM runs, the non-blocking VMs stay up, as it may be using one of them, such as a proxy. They shut down once the last blocking VM has.
- This is decided again each time a blocking VM stops. Replacing one primary VM with another does not count as a shutdown.
- With no blocking VM running, each non-blocking VM's own setting says when it is asked to shut down: when the primary VM's shutdown is requested, or once the primary VM has exited.
- A non-blocking VM that has not shut down two minutes after being asked is powered off. A blocking VM is never forced.
- A host setting turns all of this off, for when the primary VM is causing trouble: the other VMs then keep running, and the management VM is shown.
- Only an expected shutdown counts. If the primary VM crashes or is stopped with **Power off**, the management VM is shown instead.
- If the default primary VM fails to start, the host boots into the management VM, with the error message showing.
- `vm` needs to report how its guest ended, or why it did not start. QEMU's QMP `SHUTDOWN` event gives a reason, but `backplane-qmp` skips events for now.
- Goal for [guest services](guest-platform.md#guest-services): tell the host in advance that a shutdown is expected. Until then, `backplaned` cannot see a shutdown requested inside the guest, such as from XP's Start menu, before the guest exits, so non-blocking VMs set to shut down on request are asked at exit instead.
- Bug to fix along the way: a VM whose QEMU fails as it starts can look the same as one that shut down. If `backplaned` connects to `vm` before QEMU fails, and no other VM is running, a host with `--power-off-when-idle` powers off, and may do so again at the next boot. Otherwise the host stays at the splash, with the error only in the log.
- The [handbook](handbook/04-everyday-use.md#turning-the-computer-off) already describes this, with notes where it is not finished, and [names the settings](handbook/a-settings.md#shutdown-settings). Remove those notes once it is built.

### 4. Management VM

- Fast-booting VM with the configuration UI.
- vsock control API.
- Outside access for portable VMs.
- The image boots in QEMU and shows the Slint UI. Under KVM on the test laptop, the UI is up 1.4 s after QEMU starts, firmware included.
- The control API serves VM and USB state, with pushed updates, over vsock and to `backplanectl`. The Environments, Devices, Network and System pages show the host's state (see [management VM](management-vm.md#control-api)); the Environments page starts, shows and powers VMs, and the Devices page redirects USB devices. Tried on the test laptop: the manager connects about 2.5 s after QEMU starts, reconnects when `backplaned` restarts, and starts and powers off VMs from the page.
- The UI also changes VMs' settings, the default VM, the USB devices the host keeps, the volume and Wi-Fi, and restarts or shuts down the host. This has run only against stand-ins for NetworkManager and PipeWire, not yet on the test laptop.
- Follow-ups:
  - The initramfs unpacks to 143 MB, mostly whole packages it carries for a few files (glibc, systemd, glib through libinput, keyboard maps), so the VM needs 512 MB to boot. It should fit in far less.
  - Slint links fontconfig to look for system fonts, though the VM has none and its fonts are built in.

### 5. Native feel

- XP display driver offering the panel's native resolution.
- [Guest services](guest-platform.md#guest-services) inside the VM, answering a heartbeat. A responsive guest gets the power button directly; see [interrupt menu](interrupt-menu.md#later-responsive-guests-get-the-power-button).
  - Done: the protocol over vsock and serial, `backplaned`'s side with heartbeats, **Switch to…** and **Settings** from the guest, the guest's state on the Environments page, and a reference agent for Linux.
  - Next: the XP agent, a Win32 service on COM2 with a tray icon and Control Panel entry; the display list; sending the power button to a responsive guest; and telling the host when the guest begins to [shut down](#shutdown-follows-the-primary-vm).
- Battery, lid, and suspend forwarding.

### 6. Beyond

- Host-handled hardware keys (brightness, radio kill), after the MVP.
- Network shim driver for XP.
- Graphics acceleration.
- Windows 7 guests.
- Published NixOS [host OS](host-os.md), with updates and room for owners to add packages and drivers.
  - Start with a USB image that boots to `displayd` on venus, then on a couple of unrelated laptops.
  - A larger image is an acceptable cost of wide hardware support.
  - Secure Boot support is not a goal.

## Open questions

- **Host updates:** hosting, signing, and how owners start them; see [host OS](host-os.md#still-to-settle).
- **MVP scope:** which milestones it covers.
- **Guest state while the interrupt menu is open:** keep running, or pause?
- **Audio with several running VMs:** only the foreground VM audible, or mixed?
- **Outside access for portable VMs:** what it covers (network, files, devices) and how the management VM provides it.
- **Background VMs:** keep running, or pause when not in the foreground?
