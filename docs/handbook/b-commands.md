# Command reference

`backplanectl` controls Backplane from a command line on the computer itself, for those who like that kind of thing. Run it as the user Backplane runs as.

Environments are given by ID, which is the name of the environment's folder. USB devices are given by port, such as `1-8`, as `backplanectl usb` shows it.

## Environments

| Command | What it does |
|---|---|
| `backplanectl vm` | Lists environments and whether each is running |
| `backplanectl vm start xp` | Starts one, without showing it |
| `backplanectl vm switch-to xp` | Shows one, starting it if necessary |
| `backplanectl vm shut-down xp` | Asks it to shut down |
| `backplanectl vm reset xp` | Resets it at once |
| `backplanectl vm power-off xp` | Stops it at once |

> **Caution:** Starting a primary environment shuts down the one that is running, without asking. `reset` and `power-off` lose unsaved work.

## USB devices

| Command | What it does |
|---|---|
| `backplanectl usb` | Lists devices and where each one is |
| `backplanectl usb redirect 1-8 xp` | Sends a device to a running environment |
| `backplanectl usb return 1-8` | Sends it back to where it would normally go |

## Watching

`backplanectl watch` prints changes as they happen. Press Ctrl+C to stop.
