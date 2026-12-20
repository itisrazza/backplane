qmp := env("XDG_RUNTIME_DIR", "/tmp") / "backplane-qmp.sock"

default:
    @just --list

# Enter the NixOS development shell
shell:
    nix develop ./os/nix-dev

fmt:
    cargo fmt --all

lint:
    cargo clippy --all-targets

check:
    cargo fmt --all --check
    cargo clippy --all-targets -- -D warnings

build:
    cargo build

# Run displayd; needs DRM master and access to input devices
displayd *args:
    cargo run -p displayd -- {{args}}

# Start a development guest for displayd to show (`just displayd --qmp ...`)
guest disk *args:
    qemu-system-i386 -enable-kvm -M pc -m 2048 \
        -vga std \
        -display dbus,p2p=yes \
        -qmp unix:{{qmp}},server=on,wait=off \
        -usb -device usb-tablet \
        -nic user,model=rtl8139 \
        -drive file={{disk}},if=ide \
        {{args}}
