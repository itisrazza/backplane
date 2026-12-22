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

# Build the management VM's kernel and initramfs with Nix, into target/bp-manager
manager-image:
    nix build ./os/bp-manager -o target/bp-manager

# Boot the management VM in QEMU, without KVM unless given -enable-kvm
manager-run *args: manager-image
    qemu-system-x86_64 -M q35 -m 512 \
        -kernel target/bp-manager/bzImage -initrd target/bp-manager/initrd \
        -append "console=ttyS0" -serial stdio -nic none \
        -vga none -device virtio-gpu-pci -device virtio-keyboard-pci -device virtio-tablet-pci \
        {{args}}

# Build the user handbook's PDF into target/handbook; needs Pandoc and TeX Live
handbook-pdf:
    mkdir -p target/handbook
    cd docs/handbook && pandoc --file-scope --from gfm+smart --to latex --top-level-division=chapter \
        --lua-filter pdf/filter.lua --template pdf/template.tex \
        --metadata title=Backplane --metadata subtitle="User Handbook" --metadata author="Rareș Nistor" \
        --metadata date="$(git log -1 --date=format:'%B %Y' --format=%cd -- .)" \
        --variable logo=../../manager/images/logo.png \
        --output {{justfile_directory()}}/target/handbook/backplane-handbook.tex \
        [0-9]*.md [a-z]-*.md
    TEXINPUTS=docs/handbook: latexmk -pdf -interaction=nonstopmode -halt-on-error -quiet \
        -outdir=target/handbook target/handbook/backplane-handbook.tex

# Build the website into target/website; needs Python and Poppler as well as the PDF's tools
website: handbook-pdf
    website/build.py
