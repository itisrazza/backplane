# The management VM's kernel: tinyconfig plus kernel.config, with everything
# built in.
{
  stdenv,
  linux_latest,
  bc,
  bison,
  elfutils,
  flex,
  openssl,
  perl,
}:

stdenv.mkDerivation {
  pname = "backplane-manager-kernel";
  inherit (linux_latest) version src;

  nativeBuildInputs = [
    bc
    bison
    elfutils
    flex
    openssl
    perl
  ];

  postPatch = "patchShebangs scripts";

  configurePhase = ''
    runHook preConfigure
    make ARCH=x86_64 tinyconfig
    scripts/kconfig/merge_config.sh -m .config ${./kernel.config}
    make ARCH=x86_64 olddefconfig

    # Kconfig drops an option whose dependencies are not met, silently.
    missing=$(grep '^CONFIG_' ${./kernel.config} | grep -vxFf .config || true)
    if [ -n "$missing" ]; then
      echo "kernel.config options missing from the final configuration:" >&2
      echo "$missing" >&2
      exit 1
    fi
    runHook postConfigure
  '';

  buildPhase = ''
    runHook preBuild
    make ARCH=x86_64 -j"$NIX_BUILD_CORES" bzImage
    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall
    install -Dm644 arch/x86/boot/bzImage "$out/bzImage"
    install -Dm644 .config "$out/config"
    runHook postInstall
  '';
}
