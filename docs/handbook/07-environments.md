# Environments

An environment is one operating system, with a computer of its own to run on. It has its own memory, disks and settings, and what happens in one does not affect another.

## Primary and portable

Every environment is one of two kinds.

| | Primary | Portable |
|---|---|---|
| Think of it as | The computer's main system, as if you had installed it directly | A spare computer in a window, though without the window |
| How many run at once | One | As many as memory allows |
| USB devices | Gets them automatically | Gets only those you redirect to it |
| Can start with Backplane | Yes, if it is the default environment | Yes, if set to start automatically |

Choose **primary** for the system you use every day. Choose **portable** for one you visit now and then, or want running alongside. A portable environment can also work quietly in the background; see [Utility environments](#utility-environments).

Because only one primary environment runs at a time, switching to another shuts down the first. The interrupt menu asks before it does so. **Start** in the manager does not, so save your work beforehand.

## Blocking and non-blocking

When your primary environment shuts down, the computer normally turns off with it. Each portable environment has a say in that:

- A **blocking** environment holds the computer open until you shut it down yourself. Backplane never closes one because the primary environment has. Every portable environment is blocking unless you say otherwise.
- A **non-blocking** environment works in the background, and Backplane closes it for you. If a blocking environment is still open, the non-blocking ones stay up too, in case it is using one of them. They close after the last blocking one.

Make an environment non-blocking only if it never holds unsaved work. If it has not shut down two minutes after being asked, Backplane powers it off.

You can turn all this off, which helps when the primary environment is giving trouble. Everything else then keeps running when it shuts down, and the manager opens.

> **Note:** This is not finished, and this version treats every environment as blocking. [Shutdown settings](a-settings.md#shutdown-settings) has the settings to come.

## Starting and showing

In the manager, on the **Environments** page:

1. Select the environment in the list.
2. Choose **Start**. If it is already running, the button reads **Switch to desktop**, and takes you to it.

You can also use **Switch to…** in the [interrupt menu](05-interrupt-menu.md).

## Stopping

The best way is from inside the environment. When you cannot, select it in the manager and choose **Power**:

| Choice | Use it when |
|---|---|
| **Shut down** | You want it to close down properly |
| **Reset** | It is stuck, and you want it to start again |
| **Power off** | It is stuck, and you want it to stop |

The other choices in that menu are [previews](06-manager.md#what-works-today).

> **Caution:** **Reset** and **Power off** act at once, and lose anything unsaved in the environment.

## Changing the hardware

In the manager, on the **Environments** page:

1. Select the environment, and choose the **Hardware** tab.
2. Choose **Memory**, **Display** or **Network**, and make your changes. The machine type is under **Display**.
3. Choose **Apply**, or **Revert** to go back to how it was.

The **Boot** tab works the same way. There you can make a primary environment the default, or have a portable one start with the computer.

Changes take effect the next time the environment starts. Everything else, disks included, is set in the `vm.toml` file in its folder. See [Settings reference](a-settings.md).

> **Caution:** Windows XP notices when its hardware changes. A large change, such as a different machine type, can stop it from starting or make it ask to be activated again. Back up first, and change one thing at a time.

## Adding another environment

Follow [Step 2 of Getting started](03-getting-started.md#step-2-make-an-environment) again with a different folder name. Leave `backplane.toml` as it is unless the new one should be the default. Restart Backplane to see it in the list.

## Utility environments

Not every environment needs to be looked at. A portable one can run a small, up-to-date system, such as Linux, that does a job for the others:

- **A VPN**, such as Tailscale, to reach computers at home or at work.
- **A proxy**, which older programs connect through to reach services on the internet that they could not reach safely, or at all, by themselves.
- **A tunnel**, such as SSH, which carries an old program's unprotected connection across the internet in a protected one.
- **A modern web browser**, which runs in Linux but shows its window on the Windows XP desktop.

The modern system does the talking to the outside world, and gets security updates. The old one only has to talk to its neighbour.

Set `autostart = true` in its `vm.toml` to have it start with Backplane. [Sharing a proxy or VPN](09-networking.md#sharing-a-proxy-or-vpn) explains how to connect the others to it, and [Using a modern web browser](09-networking.md#using-a-modern-web-browser) covers the browser.

A utility environment should be [non-blocking](#blocking-and-non-blocking), so that it closes when you have finished with the computer.

> **Note:** Non-blocking environments are not finished. In this version, shutting down Windows shows you the utility environment instead of turning the computer off. See [Turning off everything at once](04-everyday-use.md#turning-off-everything-at-once).

## Backing up

Everything that makes up an environment is in its folder, unless you have pointed its settings at a disk somewhere else.

1. Shut the environment down.
2. Copy its whole folder to another disk.

To restore it, shut the environment down and copy the folder back.

> **Caution:** Never copy a virtual disk while its environment is running. The copy may look fine and turn out to be useless.

## Moving to another computer

Virtual disks are ordinary QEMU disk images, in the qcow2 format if you followed this handbook. Copy the folder into `vm` on another computer with Backplane, or use the disk with other QEMU software and set the rest up there by hand.
