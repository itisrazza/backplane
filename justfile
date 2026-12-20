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

# Run the VM in a directory such as ~/vm/xp by hand, outside systemd
vm dir *args:
    cargo run -p vm -- {{dir}} {{args}}

# Run backplaned, which starts the default VM through systemd
backplaned *args:
    cargo run -p backplaned -- {{args}}

# Link the development systemd user units and point them at QEMU (on the laptop)
install-units:
    mkdir -p ~/.config/backplane
    echo "PATH=$(nix --extra-experimental-features 'nix-command flakes' build ./os/nix-dev#qemu --no-link --print-out-paths)/bin" > ~/.config/backplane/dev.env
    systemctl --user link {{justfile_directory()}}/os/nix-dev/systemd/*.service
    systemctl --user daemon-reload
