# Settings reference

Settings are kept in text files that you can open in any text editor. Text goes in quotation marks, and numbers do not. A line starting with `#` is a comment, and is ignored.

Spelling counts: a setting Backplane does not recognise makes it reject the whole file.

## The computer: `backplane.toml`

This file is in the home folder of the user Backplane runs as. Restart Backplane after changing it.

| Setting | What it is |
|---|---|
| `default_vm` | The ID of the environment that starts with Backplane. Required |
| `keep`, under `[usb]` | IDs of USB devices that stay with Backplane. See [Keeping a device](08-devices.md#keeping-a-device) |

```toml
default_vm = "xp"

[usb]
keep = ["8087:0a2b"]
```

## Shutdown settings

These decide what happens when the primary environment shuts down. See [Blocking and non-blocking](07-environments.md#blocking-and-non-blocking).

> **Caution:** Do not use these yet. They are planned, their names may change, and this version rejects any file that contains them.

The first two go in a portable environment's `vm.toml`, and the last in `backplane.toml`.

| Setting | Values | If left out |
|---|---|---|
| `blocks_shutdown` | `true` to hold the computer open, or `false` to close by itself | `true` |
| `shut_down_on` | `"request"` to close as soon as the primary environment is asked to shut down, or `"exit"` to wait until it has. Either way, it waits for blocking environments. Non-blocking environments only | `"exit"` |
| `follow_primary`, under `[shutdown]` | `false` to leave the computer on when the primary environment shuts down | `true` |

`"request"` works only when Backplane knows about the request, as when you choose **Shut down** in the interrupt menu. If you shut down from inside Windows, it acts like `"exit"`.

## An environment: `vm.toml`

Each environment has one in its folder. Changes take effect the next time the environment starts.

### Main settings

| Setting | Values | If left out |
|---|---|---|
| `name` | The name shown in menus | Required |
| `class` | `"primary"` or `"portable"`. `"management"` is only for the manager | Required |
| `memory` | Memory, in MB (strictly, MiB) | Required |
| `autostart` | `true` to start it with Backplane. Portable environments only | `false` |
| `machine` | `"pc"`, a late-1990s design that older systems know, or `"q35"`, a newer one | `"pc"` |
| `display` | `"std"`, `"cirrus"`, `"bochs"` or `"virtio_gpu"` | `"std"` |
| `rtc` | How the clock is set: `"localtime"`, as Windows expects, or `"utc"`, for most other systems | `"localtime"` |
| `guest_services` | `"none"`, `"serial"` or `"vsock"`. Primary environments only | `"none"` |
| `extra_args` | Options passed straight to QEMU, for experts | None |

These settings must come before any of the sections below.

> **Note:** `guest_services` connects a helper program inside the environment to Backplane. There is one only for Linux so far, so leave this out for Windows.

### Disks: `[[disks]]`

Repeat this section for each hard disk, first disk first. The double brackets are correct.

| Setting | Values | If left out |
|---|---|---|
| `path` | The disk image, in the environment's folder unless you give a full path | Required |
| `interface` | `"ide"` | `"ide"` |

### Network card: `[network]`

Leave the section out for no network card.

| `model` | Card |
|---|---|
| `"rtl8139"` | Realtek RTL8139. Windows XP has a driver for it |
| `"ne2k_isa"` | NE2000, for much older systems |
| `"e1000"` | Intel PRO/1000 |

### Sound card: `[audio]`

Leave the section out for no sound card.

| `model` | Card |
|---|---|
| `"ac97"` | AC'97 |
| `"sb16"` | Sound Blaster 16, for much older systems |

### Example

```toml
name = "Windows XP"
class = "primary"
memory = 1024

[[disks]]
path = "disk.qcow2"

[[disks]]
path = "games.qcow2"

[network]
model = "rtl8139"

[audio]
model = "ac97"
```
