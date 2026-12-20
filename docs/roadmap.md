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
  - Guests larger than the panel are cropped to the top-left, and the pointer can move into the hidden area.
  - Scrolling is untested.
  - Copy only damaged regions instead of the whole frame.
  - Pick the DRM device automatically; venus has its panel on `card1`.

### 3. backplaned, supervisord, and vm

- `vm` launches and parents QEMU; `supervisord` keeps the services running.
- `backplaned` owns configuration and the VM class rules.
- One hardware VM plus portable VMs running at once, switchable from the interrupt menu.
- USB pass-through policy for the hardware VM.

### 4. Management VM

- Fast-booting VM with the configuration UI.
- vsock control API.
- Outside access for portable VMs.

### 5. Native feel

- XP display driver offering the panel's native resolution.
- Guest services inside the VM, answering a heartbeat. A responsive guest gets the power button directly; see [interrupt menu](interrupt-menu.md#later-responsive-guests-get-the-power-button).
- Battery, lid, and suspend forwarding.

### 6. Beyond

- Host-handled hardware keys (brightness, radio kill), after the MVP.
- Network shim driver for XP.
- Graphics acceleration.
- Windows 7 guests.
- Host image on Alpine or Debian, with `supervisord` possibly as PID 1.

## Open questions

- **Implementation language** for the host services.
- **Testing approach.**
- **MVP scope:** which milestones it covers.
- **Guest state while the interrupt menu is open:** keep running, or pause?
- **Reaching the interrupt menu with a responsive guest:** once the guest takes the power button, what opens the menu (double press, a press of 1–2 seconds, something else)? Holding the button for about 4 seconds is taken by the firmware's hard power-off.
- **Audio with several running VMs:** only the foreground VM audible, or mixed?
- **Management VM UI toolkit:** what the single UI program draws with.
- **Management VM network access:** local only, or reachable over the network like ESXi?
- **Outside access for portable VMs:** what it covers (network, files, devices) and how the management VM provides it.
- **Background VMs:** keep running, or pause when not in the foreground?
