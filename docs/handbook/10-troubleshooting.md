# Troubleshooting

Find what is happening below, and try the suggestions in order.

## Starting up

### The splash screen never goes away

- **The environment may still be starting.** Give it a minute, particularly the first time.
- **It may not have started at all.** Press the power button. If the menu's title is **Backplane** rather than an environment's name, nothing is running: choose **Switch to…** and pick one.
- **Its settings may have a mistake in them.** Backplane cannot start if `backplane.toml` has an error, or if the default environment's `vm.toml` does. Compare both files with the [Settings reference](a-settings.md).
- **Virtualisation may be turned off** in the computer's BIOS or UEFI setup.

### The manager opens instead of my environment

The default environment could not start, and the manager shows an error message saying why. Correct the problem, then start the environment from the **Environments** page.

> **Note:** This is not finished. In this version, an environment that cannot start leaves you at the splash screen, or turns the computer off if nothing else is running.

### The computer turns off as soon as it starts

The default environment may have failed to start, with nothing else running. Check that the files named in its `vm.toml` are where it says, starting with its virtual disk.

If the computer turns off too soon for you to do anything, you need to reach its files another way, such as over the network if you have set that up.

### An environment is missing from the list

Check that its folder is inside `vm`, that the folder has a file named exactly `vm.toml`, and that the file has no mistakes. Then restart Backplane.

### Windows Setup starts again every time

The installation disc is still in the drive. Delete the `extra_args` line from `vm.toml`, as in [Step 4 of Getting started](03-getting-started.md#step-4-finish-up).

## Shutting down

### The computer does not turn off when I shut down Windows

Another environment is still open. Backplane shows it, or opens the manager if there are several. Shut each one down, or [turn off everything at once](04-everyday-use.md#turning-off-everything-at-once).

## While you are working

### The environment has stopped responding

1. Wait a minute. It may be busy.
2. Press the power button and choose **Shut down**. Give it another minute.
3. Press the power button, choose **Power options…**, then **Reboot**. Unsaved work is lost.

### I chose Shut down and nothing happened

Windows may be waiting for an answer: look for a program asking you to save. Some systems also ignore the power button, or are set to do something else when it is pressed. Shut down from the Start menu instead.

### The power button does nothing

Press it firmly, but briefly. If the menu still does not open, hold the button until the computer turns off, wait ten seconds and turn it on again.

### Part of the desktop is off the screen

The environment is set to a size larger than your screen. See [The screen](04-everyday-use.md#the-screen).

### There is no sound

- Press the power button and check that the volume is not **Muted** or very low.
- Check the volume inside the environment.
- Check that Windows has a driver for its sound card. See [If Windows has no sound](03-getting-started.md#if-windows-has-no-sound).
- Check that `vm.toml` has an `[audio]` section.

## Devices

### A USB device does not appear

- Check on the manager's **Devices** page which environment has it, if any.
- Is a primary environment running? Portable ones only get devices you redirect.
- If the page says it **could not be given** to the environment, Backplane is not allowed to open it. The [development guide](https://github.com/itisrazza/backplane/blob/main/docs/development.md#usb-pass-through) explains the permission it needs.
- If the environment has it but it does not work, look in Windows' Device Manager. A question mark means it needs a driver.

### My keyboard or mouse stopped working

It may have been redirected to another environment. Unplug it and plug it in again.

## Network

### There is no internet

- Press the power button and look at the network item. If it says **Not connected**, join a network first.
- Check that `vm.toml` has a `[network]` section.

### Web pages will not open, but the network works

Many websites no longer accept the kind of secure connection an old browser makes. Nothing is broken. Try a newer browser that still supports your operating system, or [use one that runs in Linux](09-networking.md#using-a-modern-web-browser). Some proxies can also make the secure connection on the old browser's behalf; see [Utility environments](07-environments.md#utility-environments).

### A program cannot reach the proxy

- Check in the manager that the environment running the proxy is started.
- Check that the program uses the address `10.0.2.2`, not `localhost`.
- Check that the proxy accepts connections from outside its own system, and that no firewall there blocks its port.

## Getting help

Look through the known problems, or report a new one, at <https://github.com/itisrazza/backplane/issues>. Please include:

- the make and model of the computer
- the operating system in the environment
- what you did, what you expected, and what happened instead
- the environment's `vm.toml`.

> **Caution:** Reports are public. Leave out product keys, passwords and anything else private.
