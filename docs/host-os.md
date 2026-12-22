# Host OS

How the published host system is built, updated, and extended by its owner. This is a design; none of it is built yet.

The host is NixOS, installed as ordinary NixOS generations. A generation is a complete version of the system: kernel, firmware, services, and configuration. Updates and an owner's additions both work by building a new generation and booting into it, leaving the earlier ones in place.

## What ships

- A NixOS module holding Backplane's services and host settings.
- A stock system built from it, for hardware most people have: NixOS's stock kernel, redistributable firmware, and storage drivers for booting on machines we have never seen.
- A signed binary cache holding the stock system, so installing or updating it compiles nothing.
- A USB image, for installing and for recovery.

The host uses the stock kernel rather than a cut-down one like the management VM's, whose hardware never varies.

## Adding packages and drivers

Owners put their additions in `/etc/backplane/local.nix`, an ordinary NixOS module. Backplane creates it empty and never changes it afterwards. For example, to add a driver for a USB Wi-Fi adapter:

```nix
{ config, ... }:
{
  boot.extraModulePackages = [ config.boot.kernelPackages.rtl8812au ];
}
```

Anything the binary caches don't hold is downloaded and built on the machine, which needs a network connection. When the missing driver is the network one, use Ethernet or phone tethering, or build the system on another machine and copy it over by USB.

Drivers and firmware we may not redistribute stay out of the stock system and the binary cache. Owners can fetch them themselves through this file.

## Updates

1. The machine fetches the new release's definition.
2. It builds a generation from the release and `local.nix`. With no additions, everything comes from the binary cache.
3. If the build fails, nothing changes and the current generation stays in use.
4. The new generation is used from the next boot. Updating never restarts the host by itself, as that would take the running VMs down with it.

VM disks and definitions are not part of a generation, so neither updating nor going back changes them. Newer services must therefore keep `vm.toml` files readable by the version before.

## When a generation does not boot

- **Boot counting:** systemd-boot gives a new generation three attempts. It is marked good once `displayd` and `backplaned` are up; if that never happens, an older generation is booted instead.
- **Stock generation:** one generation without the owner's additions is always kept in the boot menu, and is never garbage collected.
- **USB image:** repairs or reinstalls the host without touching the VMs.

Boot counting only catches failures before a generation is marked good. For a driver that crashes later, the owner picks an earlier generation from the boot menu.

## Why not A/B images

Two read-only system slots, replaced whole by each update, were the alternative. They withstand disk corruption better, since generations share one Nix store and damage to it can break them all; the USB image is the answer to that. But every added package would need its own image, which the next update would replace.

## Still to settle

- Where the binary cache is hosted, and how its signing key is kept.
- How an owner starts an update: from the management VM, a command, or both.
- How many generations to keep.
- How an owner reaches a shell on the host to edit `local.nix`.
- How the boot menu is reached without showing it on every boot.
