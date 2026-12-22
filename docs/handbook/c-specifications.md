# Specifications

## The computer

| | |
|---|---|
| Processor | 64-bit Intel or AMD, with VT-x or AMD-V |
| Memory | The total of every environment you run at once, plus 512 MB for the manager, plus some for Backplane itself |
| Graphics | Any with a Linux kernel mode setting (KMS) driver |
| Host system | NixOS |

Backplane has so far been tested on one laptop. If it works on yours, or does not, please [let us know](10-troubleshooting.md#getting-help).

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
