# Agent guidance

Backplane runs old operating systems in VMs on modern hardware, aiming to be indistinguishable from running them natively. Read [docs/overview.md](docs/overview.md) first; [docs/architecture.md](docs/architecture.md) and [docs/development.md](docs/development.md) cover the components, repository layout, and how to build and run.

## Working on the code

- Host services live in `host/` and are written in Rust, in one Cargo workspace.
- Run `just check` (rustfmt and clippy pedantic, warnings as errors) before committing. `just build` builds the workspace.
- Run `uvx reuse lint` after adding or vendoring files.
- Prefer returned errors with specific `thiserror` types; never ignore an error silently. Log with `tracing` fields rather than interpolated strings.
- Tests come after the initial buildout of each component. Prefer table-driven tests of behaviour, starting with pure logic (input routing, surface updates, frame clipping).

## Writing

- Prose and documentation use New Zealand English; code identifiers use US English.
- Keep each fact in one document and link to it rather than repeating it.
- Commits follow [Conventional Commits](https://www.conventionalcommits.org/), with the component as scope where it applies, such as `feat(displayd): …`.

## Licensing

- Backplane's own code is GPL-2.0-or-later. The repository follows [REUSE](https://reuse.software/).
- The management VM's UI links Slint (GPL-3.0-only), so the built program is GPLv3; see the [README](README.md#licence). Its source files stay GPL-2.0-or-later.
- `host/protocol` and `host/lib/backplane-config` are MIT, so anyone can write a guest agent under any licence. Don't make them depend on Backplane's GPL crates, or move GPL code from other projects into them.
- Vendored or derived files keep their own licence: add the licence text to `LICENSES/` (download it from an authoritative source; never write licence text by hand) and an override in `REUSE.toml`.
- `host/displayd/src/qemu/keymap.rs` is generated from keycodemapdb data (BSD-3-Clause) by `host/displayd/scripts/gen-keymap.py`. Regenerate it rather than editing it.
- displayd's interrupt menu draws with generated assets: `host/displayd/fonts/*.psfu` from the PxPlus fonts (CC-BY-SA-4.0) by `scripts/gen-psf.py`, and `host/displayd/src/icons.rs` from Bootstrap Icons (MIT) by `scripts/gen-icons.py`. Regenerate them rather than editing them.
- The management UI's cursors in `manager/cursors/` are Razza Cursors, Rareș's own, under MIT. Slint draws them through its experimental `custom-mouse-cursor` feature, which `manager/build.rs` enables; give every new `TouchArea` a cursor from `Cursors` in `manager/ui/cursors.slint`, or it shows Slint's stock arrow.
- The management UI's `manager/ui/icons.slint` and the 64 px icons in `manager/icons/bootstrap/64/` are generated from the Bootstrap Icons beside them by `manager/scripts/gen-icons.py`. Regenerate them rather than editing them.

## displayd

- It takes exclusive grabs on every input device and becomes DRM master. Running it locks the keyboard to it, so during development always pass `--exit-after <seconds>` and keep another way into the machine, such as SSH.
- It needs real KMS and input hardware; most development environments, containers and WSL included, can build it but not usefully run it.
- zbus 6 is async-only. The QEMU D-Bus display connection runs on its own thread inside `zbus::block_on`, and talks to the main poll loop through channels and a wake socket. Don't block that thread or call `block_on` from inside a zbus task.
- QEMU runs with `-display dbus,p2p=yes`. `displayd` gets its D-Bus connection through QMP (`getfd`, then `add_client` with `@dbus-display`); there is no D-Bus daemon. QEMU's interface definitions are in its `ui/dbus-display1.xml`, which is the reference for any new method or property.
- QEMU rejects relative motion while its pointer is absolute and vice versa; follow the `IsAbsolute` property rather than assuming a mode.
