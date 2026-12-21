# Interrupt menu

The interrupt menu is a fallback for when the guest cannot help: a stuck guest, or one without [guest services](guest-platform.md#guest-services). Ideally it is never seen, and nothing shows that there is anything beneath the VMs (see [the goal](overview.md#the-goal)). It is drawn by `displayd` on the host, not by the management VM, so it opens instantly and works even if every VM is stuck.

## Opening and closing

- A short press of the power button opens it.
- Pressing the power button again, pressing Escape, or choosing **Resume** closes it.
- While it is open, input goes to the menu instead of the foreground VM. Keys and buttons the guest was holding are released when it opens.
- Up and Down move between items, Enter chooses one, and Escape goes back. Pointer input is ignored for now.

### Later: responsive guests get the power button

Once guest services run inside the VM, the power button goes to a healthy guest the way it would on real hardware, and the menu becomes the fallback:

1. If guest services have not started in the foreground VM, show the menu.
2. Otherwise, send them a heartbeat.
3. If they do not reply before a timeout, show the menu.
4. If they reply, send the guest an ACPI power-button event (as **Shut down guest** does) and show no menu.

While the guest is responsive, **Switch to…** and **Settings** are offered by [guest services](guest-platform.md#guest-services) instead, and Backplane [shuts down by itself](architecture.md#backplaned) once every VM has shut down.

## Items

| Item | Action |
|---|---|
| Resume | Close the menu and return to the foreground VM |
| Switch to… | Make another VM foreground, other than the management VM, which has **Settings**. Choosing a different [primary VM](architecture.md#vm-classes) shuts down the running one first, after confirmation |
| Shut down guest | Send an ACPI power-button event to the guest (QMP `system_powerdown`), so the guest shuts down the way it would on real hardware |
| Reset guest | Hard reset the foreground VM |
| Power off guest | Stop the foreground VM immediately, after confirmation |
| Settings | Switch to the management VM, starting it if needed |
| Shut down Backplane | Shut down all guests, then the host |

Pressing the power button inside a guest used to shut it down. That behaviour now lives in **Shut down guest**.

## Appearance

The menu is drawn over the foreground VM, which stays visible behind it. It should be small and quick to dismiss: it is an interruption, not a place to stay.

## Guest state while open

The foreground VM keeps running while the menu is open. Whether it should be paused instead is an [open question](roadmap.md#open-questions).
