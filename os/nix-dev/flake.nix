{
  description = "Backplane development environment";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
    in
    {
      # For the development systemd units, which run outside the dev shell.
      packages.${system}.qemu = pkgs.qemu;

      devShells.${system}.default = pkgs.mkShell {
        packages = with pkgs; [
          cargo
          rustc
          clippy
          rustfmt
          rust-analyzer
          pkg-config
          just
          libdrm
          libinput
          libxkbcommon
          fontconfig
          systemdLibs
          qemu
        ];
      };
    };
}
