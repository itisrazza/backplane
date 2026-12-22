# Display

`displayd` drives the display through DRM/KMS directly. There is no display server and no Wayland protocol on the host.

## Ownership

- `displayd` opens the DRM device, becomes DRM master, and sets the panel's native mode.
- No VT console is shown: `displayd` puts the VT in graphics mode so the kernel never draws over it.

## Getting guest pixels

Each QEMU instance runs with `-display dbus`. `displayd` registers as a listener and receives:

- **Scanouts**: the guest's framebuffer, as shared memory for emulated 2D devices, or a dmabuf once there is a GPU path.
- **Updates**: damage rectangles saying which parts changed.

For 2D guests `displayd` copies the damaged regions into a dumb buffer and page-flips. XP-era desktops change little per frame, so this is cheap.

## Native resolution

A guest running below the panel's native resolution looks like a VM, whether it is scaled or letterboxed. The guest must run at the panel's native mode.

- QEMU's `VGA` and `bochs-display` devices accept custom `xres` and `yres`.
- `displayd` tells `backplaned` about every display connector when it connects: whether it is the built-in panel, its modes, its physical size, and which one it draws on. `backplaned` keeps the size of that screen in `$XDG_RUNTIME_DIR/backplane/screen` (`WIDTHxHEIGHT`) and shows the screens on the management VM's Display page.
- `vm` gives virtio-gpu guests, the management VM among them, that size as `xres` and `yres`, which they see as their preferred mode, so the management VM fills the screen. A VM started before `displayd` has reported gets QEMU's default of 1280×800.
- XP needs a display driver that offers that mode. The expected end state is a small XP display miniport driver of our own, which is also the starting point for acceleration.
- Until then, scaling with a KMS plane is an acceptable stopgap.

## Switching and overlays

- Switching the foreground VM changes which buffer is flipped. No mode set is needed.
- The interrupt menu is drawn over the foreground VM, either on a KMS overlay plane where the hardware has one, or composited into the frame in software.

## Splash

- `displayd` draws the splash as soon as it has KMS.
- SeaBIOS runs with no boot menu and no POST text, so nothing from the VM's firmware appears.
- The splash stays until the guest's first real frame.

## Later: acceleration

Passing the iGPU through does not help: there are no XP drivers for 2018 Intel graphics. The plan is paravirtual API forwarding, where guest 3D calls are carried to the host and rendered there. qemu-3dfx, which does this for Glide and OpenGL on 9x and XP guests, is the reference to study first.
