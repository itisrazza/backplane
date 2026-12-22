# Getting started

This chapter takes you from an ordinary computer to a working Windows XP environment.

## Step 1: Install Backplane

> **Note:** Backplane does not have an installer yet. For now it is built from source on a computer running NixOS, which takes some experience with Linux. The [development guide](https://github.com/itisrazza/backplane/blob/main/docs/development.md) has the instructions. Come back here when Backplane is built and its services are set up.

Backplane keeps everything in the home folder of the user it runs as:

| Place | What is there |
|---|---|
| `backplane.toml` | Settings for the whole computer |
| `vm` | One folder for each environment |

## Step 2: Make an environment

The manager will do this for you one day. Until then, you make a folder and a short text file.

1. Make a folder for the environment inside `vm`. Its name is the environment's **ID**, so keep it short, with no spaces. This example uses `xp`:

   ```bash
   mkdir -p ~/vm/xp
   ```

2. Make a virtual disk in it. This one can grow to 40 GB, but takes up only what is used:

   ```bash
   qemu-img create -f qcow2 ~/vm/xp/disk.qcow2 40G
   ```

3. Copy your installation disc image into the folder as `install.iso`.

4. In the same folder, make a text file called `vm.toml`, containing:

   ```toml
   name = "Windows XP"
   class = "primary"
   memory = 1024
   extra_args = ["-cdrom", "/home/you/vm/xp/install.iso", "-boot", "d"]

   [[disks]]
   path = "disk.qcow2"

   [network]
   model = "rtl8139"

   [audio]
   model = "ac97"
   ```

   This is a computer with 1024 MB of memory, a hard disk, a network card and a sound card. The `extra_args` line puts the disc in the drive and starts from it. It needs the disc image's full path, so put your own user name in place of `you`. [Settings reference](a-settings.md) explains every line.

5. In your home folder, make a text file called `backplane.toml`, containing the ID of the environment to start:

   ```toml
   default_vm = "xp"
   ```

## Step 3: Install the operating system

1. Start Backplane. The splash screen appears, followed by Windows Setup.
2. Install Windows as you would on any computer. When Setup asks where to install, choose the empty disk and let Setup format it.
3. Setup restarts the environment part-way through. Because the disc is still first in line, you may be invited to press a key to start from it again. Do not press anything, and Setup carries on from the hard disk.

## Step 4: Finish up

1. When you reach the Windows desktop, shut Windows down from its Start menu.
2. Open `vm.toml` again and delete the `extra_args` line, which takes the disc out.
3. Start Backplane again.

From now on, the environment starts whenever Backplane does.

> **Tip:** This is a good moment to copy the environment's folder somewhere safe. If you ever need a fresh start, you can put the copy back instead of installing again. See [Backing up](07-environments.md#backing-up).

## If Windows has no sound

Windows XP may not have a driver for the AC'97 sound card on its disc. If there is an **Audio** device with a question mark in Device Manager, install a Windows XP driver for the Realtek AC'97 audio family.
