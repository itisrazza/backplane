<h1 align="center">Backplane</h1>
<div align="center">
  <img alt="Licence: GPL-2.0-or-later" src="https://img.shields.io/badge/licence-GPL--2.0--or--later-blue">
</div>

Backplane is a hardware compatibility platform. It runs old operating systems in virtual machines on modern hardware and hides the fact that they are virtualised: other than a splash screen at boot, using Windows XP on Backplane should feel like running it natively.

A minimal Linux host drives the real hardware. Guests see devices from their own era, and Backplane's own compositor puts them on screen and hands them the keyboard and pointer, with no desktop in between.

## Status

Early development. `displayd`, the compositor, drives the display and input devices directly and shows a Windows XP guest running in QEMU on real hardware, with keyboard and pointer input.

## Documentation

Start with the [overview](docs/overview.md). [Development](docs/development.md) covers building and running, and the [roadmap](docs/roadmap.md) lists what comes next.

## Licence

Backplane is licensed under the [GNU General Public License v2.0 or later](LICENSES/GPL-2.0-or-later.txt).

The management VM's UI program links [Slint](https://slint.dev), which is licensed under the GPL v3.0 only, so that program as built is covered by the GPL v3.0.

The protocol crate, [`backplane-protocol`](host/protocol/), and [`backplane-config`](host/lib/backplane-config/), which it depends on, are under the [MIT licence](LICENSES/MIT.txt), so guest agents and other programs that talk to Backplane can use any licence.

Some files come from other projects and keep their own licences. The repository follows the [REUSE](https://reuse.software/) specification: [REUSE.toml](REUSE.toml) records which licence covers which files, and the licence texts are in [LICENSES](LICENSES/).
