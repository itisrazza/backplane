# Specifications

## The computer

| | |
|---|---|
| Processor | 64-bit Intel or AMD, with VT-x or AMD-V |
| Memory | The total of every environment you run at once, plus 512 MB for the manager, plus some for Backplane itself |
| Graphics | Any with a Linux kernel mode setting (KMS) driver |
| Host system | NixOS |

Backplane has so far been tested on one laptop. If it works on yours, or does not, please [let us know](10-troubleshooting.md#getting-help).

## Operating systems

Backplane is built on QEMU, and anything that works there should work here at some point.

| System | Status | Notes |
|---|---|---|
| Windows XP | **Works** | What Backplane is designed for first, and tested with |
| Windows 7 | **Next** | Not tested yet |
| Windows 95, 98, Me, NT and 2000 | Untested | May run, with the right cards chosen in [its settings](a-settings.md#an-environment-vmtoml) |
| Windows Vista | Untested | May run |
| Linux | Untested | May run. Newer versions suit [utility environments](07-environments.md#utility-environments) |
| UNIX and BSD for PCs | Untested | May run |
| Mac OS X for Intel | Not yet | Needs Mac firmware and hardware that Backplane does not provide |
| Mac OS X for PowerPC, and classic Mac OS | Not yet | Needs a different processor, and Backplane only provides PCs |

If you try one that is untested, please [tell us how it went](10-troubleshooting.md#getting-help).

## A Windows XP environment

What Windows sees, with the settings in [Getting started](03-getting-started.md):

| | |
|---|---|
| Chipset | Intel 440FX with PIIX |
| Memory | As set, up to about 3.5 GB usable by 32-bit Windows |
| Hard disks | IDE |
| Graphics | Standard VGA, without 3D acceleration |
| Sound | AC'97 |
| Network | Realtek RTL8139 |
| USB | USB 2 |
| Keyboard | PS/2 |
| Pointer | USB tablet, which needs no driver |

## Known limits

- No 3D acceleration.
- Virtual disks connect by IDE only.
- An environment larger than the screen is cut off rather than scaled down.
- The battery, screen brightness and wireless networks are not visible from inside an environment.
- No automatic updates.
- Background environments do not yet close with the primary one.
