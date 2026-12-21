{
  description = "Backplane management VM image";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      system = "x86_64-linux";
      pkgs = nixpkgs.legacyPackages.${system};
    in
    {
      packages.${system} = rec {
        kernel = pkgs.callPackage ./kernel.nix { };
        ui = pkgs.callPackage ./ui.nix { };
        initrd = pkgs.callPackage ./initrd.nix { inherit ui; };
        # The kernel and initramfs together, as QEMU boots them.
        default = pkgs.linkFarm "backplane-manager-image" [
          {
            name = "bzImage";
            path = "${kernel}/bzImage";
          }
          {
            name = "initrd";
            path = "${initrd}/initrd";
          }
        ];
      };
    };
}
