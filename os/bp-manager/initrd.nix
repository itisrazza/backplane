# The management VM's initramfs: the UI program as init, and udev, which
# libinput needs to find input devices. Store paths come with their closures.
{
  makeInitrd,
  systemdMinimal,
  ui,
}:

makeInitrd {
  compressor = "zstd";
  contents = [
    {
      object = "${ui}/bin/backplane-manager";
      symlink = "/init";
    }
    {
      object = "${systemdMinimal}/lib/systemd/systemd-udevd";
      symlink = "/bin/udevd";
    }
    {
      object = "${systemdMinimal}/bin/udevadm";
      symlink = "/bin/udevadm";
    }
  ];
}
