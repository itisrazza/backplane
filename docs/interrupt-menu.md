# Interrupt menu

The interrupt menu is a fallback for when the guest cannot help: a stuck guest, or one without [guest services](guest-platform.md#guest-services). Ideally it is never seen, and nothing shows that there is anything beneath the VMs (see [the goal](overview.md#the-goal)). It is drawn by `displayd` on the host, not by the management VM, so it opens instantly and works even if every VM is stuck.

## Opening and closing

- A short press of the power button opens it.
- Pressing the power button again, pressing Escape, or choosing **Resume** closes it.
- While it is open, input goes to the menu instead of the foreground VM. Keys and buttons the guest was holding are released when it opens.
- Up and Down move between items, Enter chooses one, Left and Right change the volume item, and Escape goes back. Pointer input is ignored for now.

### Later: responsive guests get the power button

Once guest services run inside the VM, the power button goes to a healthy guest the way it would on real hardware, and the menu becomes the fallback:

1. If guest services have not started in the foreground VM, show the menu.
2. Otherwise, send them a heartbeat.
3. If they do not reply before a timeout, show the menu.
4. If they reply, send the guest an ACPI power-button event (as **Shut down** does) and show no menu.

While the guest is responsive, **Switch to…** and **Settings** are offered by [guest services](guest-platform.md#guest-services) instead, and Backplane [shuts down by itself](architecture.md#backplaned) once every VM has shut down.

## Items

The title bar names the foreground VM. What the menu offers depends on that VM:

| Foreground | Items |
|---|---|
| A primary or portable VM | Resume, Shut down, Power options…, Switch to…, the tray items unless the guest's agent offers them, Settings |
| The management VM | Shut down and Restart, for the whole machine. Everything else is in its own Settings |
| None (the splash) | Resume, Switch to…, the tray items, Settings |

| Item | Action |
|---|---|
| Resume | Close the menu and return to the foreground VM |
| Shut down | Send an ACPI power-button event to the guest (QMP `system_powerdown`), so the guest shuts down the way it would on real hardware |
| Power options… | A page with **Power off**, which stops the guest immediately, and **Reboot**, which hard resets it |
| Switch to… | Make another VM foreground, other than the management VM, which has **Settings**. Choosing a different [primary VM](architecture.md#vm-classes) shuts down the running one first, after confirmation |
| Settings | Switch to the management VM, starting it if needed |
| Shut down, Restart (management VM) | Shut down every guest, then power off or restart the host. A host started without `--power-off-when-idle`, such as a development machine, is left running |

Pressing the power button inside a guest used to shut it down. That behaviour now lives in **Shut down**.

### Tray items

A guest without a linked [guest services](guest-platform.md#guest-services) agent cannot show the host's network, sound or battery, so the menu does, like a system tray. Each is left out when the host cannot tell. Anything more is in the management VM's Settings.

| Item | Shows | Action |
|---|---|---|
| Network | The Wi-Fi network joined, Wired, Wi-Fi off or Not connected | Opens a page of the saved Wi-Fi networks in range, to join one, and **Turn off Wi-Fi** or **Turn on Wi-Fi** |
| Volume | The host's output volume, or Muted | Left and Right change it in steps of 5 %, and Enter mutes or unmutes, with the menu staying open |
| Battery | The charge, and whether it is charging | None |

`backplaned` reads them every 5 seconds while `displayd` is connected: the network from NetworkManager (`nmcli`), the volume from PipeWire's default output (`wpctl`), and the battery from sysfs. Its changes run the same tools.

## Appearance

The menu is drawn over the foreground VM, which stays visible behind it. It should be small and quick to dismiss: it is an interruption, not a place to stay.

## Guest state while open

The foreground VM keeps running while the menu is open. Whether it should be paused instead is an [open question](roadmap.md#open-questions).
