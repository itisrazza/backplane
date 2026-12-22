# Before you begin

A few minutes here can save an evening later.

## What you need

- **A computer with a 64-bit Intel or AMD processor** that supports virtualisation (Intel VT-x or AMD-V). It must be turned on in the computer's own BIOS or UEFI setup, where it is sometimes off to begin with. Backplane is designed for laptops from around 2018.
- **Enough memory** for every environment you want to run at once, with some to spare. The manager uses 512 MB while it is open.
- **Enough disk space** for each environment's virtual disk.
- **The operating system you want to run**, with its installation disc or disc image and its licence or product key. Backplane does not include one.

[Specifications](c-specifications.md) has the details.

> **Caution:** Back up anything you care about on the computer first. Backplane is meant to have the whole machine, not to share it with another desktop.

## Choosing an operating system

Backplane is designed first for **Windows XP**, and that is what it is tested with. Use Service Pack 2 or later if the virtual disk is to be larger than 137 GB: earlier versions cannot use the rest of it safely.

Windows 7 is next. Backplane is built on QEMU, and anything that works there should work here at some point: older Linux and UNIX systems, even classic Mac OS and Mac OS X. Some may run already, but they have had little or no testing.

## Checklist

- [ ] My files are backed up somewhere else.
- [ ] Virtualisation is turned on in the BIOS or UEFI setup.
- [ ] I have an installation disc image for my operating system.
- [ ] I have its product key.
- [ ] I have another computer nearby, to read this handbook on.
