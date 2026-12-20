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

# Run the VM in a directory such as ~/vm/xp, for displayd to show (`just displayd --vm ...`)
vm dir *args:
    cargo run -p vm -- {{dir}} {{args}}
