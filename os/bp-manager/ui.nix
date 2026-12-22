# The management VM's UI program, built from the repository's Cargo workspace.
{
  lib,
  rustPlatform,
  pkg-config,
  fontconfig,
  libinput,
  libxkbcommon,
  systemdLibs,
}:

let
  root = ../..;
in
rustPlatform.buildRustPackage {
  pname = "backplane-manager";
  version = "0.1.0";

  src = lib.fileset.toSource {
    inherit root;
    fileset = lib.fileset.unions [
      (root + "/Cargo.toml")
      (root + "/Cargo.lock")
      (root + "/host")
      (root + "/manager")
      # A workspace member: Cargo reads its manifest to load the workspace.
      (root + "/guest/linux/agent")
    ];
  };
  cargoLock.lockFile = root + "/Cargo.lock";

  cargoBuildFlags = [
    "-p"
    "backplane-manager"
  ];
  doCheck = false;

  nativeBuildInputs = [ pkg-config ];
  buildInputs = [
    # Slint looks for system fonts through it, though the VM has none.
    fontconfig
    libinput
    libxkbcommon
    systemdLibs
  ];
}
