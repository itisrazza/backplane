# Backplane

Backplane is a hardware compatibility platform. It runs old operating systems in virtual machines on hardware they were never written for, and hides the fact that they are virtualised.

The intended hardware is a laptop that is too old to be pleasant with a current OS (around 2018), but which would have been an exceptional machine in the 2000s. The first guest is Windows XP; Windows 7 follows later. Neither is the limit: anything that works under QEMU should run here at some point, including legacy Linux, UNIX, and Mac OS, both classic and X. The handbook lists [where each one is up to](handbook/c-specifications.md#operating-systems).

## The goal

Other than an extra splash screen at boot, using Windows XP on Backplane should be indistinguishable from running it natively. If something gives away that XP is running in a VM, it is a bug.

## Principles

- **The guest owns the keyboard.** Every key reaches the guest untouched, except the power button (see [input](input.md)).
- **The host owns the hardware.** A minimal Linux host drives the real devices. Guests see devices from their own era, emulated or shimmed, and pass-through is used where it is safe and useful (USB, serial).
- **The host stays small.** No desktop, no Wayland clients, no general-purpose services. The host runs a handful of Backplane services and the VMs.
- **Configuration lives in a VM.** The configuration UI runs in a small management VM and talks to the host over a narrow, typed API.

## Terms

| Term | Meaning |
|---|---|
| Guest VM | A VM running a user-facing OS, such as Windows XP |
| Primary VM | The main guest VM: pass-through hardware and full integration. Only one runs at a time |
| Portable VM | An ordinary VM that can be switched to and moved to other QEMU/KVM hosts, without integration. Any number can run at once |
| Management VM | A small VM that provides the configuration UI, like a BIOS setup screen |
| Foreground VM | The VM currently shown on screen and receiving input |
| Interrupt menu | The host-drawn menu that opens when the power button is pressed |
| `backplaned` | Main host service: configuration, VM class rules, device policy |
| `displayd` | Host compositor: display, input, interrupt menu |
| `vm` | Parent process of one QEMU instance |

See [architecture](architecture.md) for how these fit together.

## Documents

- [User handbook](handbook/README.md): the manual for people using Backplane
- [Architecture](architecture.md): components, boundaries, and how they talk
- [Display](display.md): driving KMS directly and showing guest framebuffers
- [Input](input.md): keyboard, pointer, and the power button
- [Interrupt menu](interrupt-menu.md): the host menu behind the power button
- [Management VM](management-vm.md): the configuration UI
- [Guest platform](guest-platform.md): the virtual hardware guests see
- [Host OS](host-os.md): building, updating, and extending the host system
- [Development](development.md): working on Backplane
- [Roadmap](roadmap.md): milestones and open questions
