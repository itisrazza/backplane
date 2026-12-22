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

Choose **primary** for the system you use every day. Choose **portable** for one you visit now and then, or want running alongside.

Because only one primary environment runs at a time, switching to another shuts down the first. The interrupt menu asks before it does so. **Start** in the manager does not, so save your work beforehand.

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

An environment's memory, disks and cards are set in the `vm.toml` file in its folder. Changes take effect the next time it starts. See [Settings reference](a-settings.md).

> **Caution:** Windows XP notices when its hardware changes. A large change, such as a different machine type, can stop it from starting or make it ask to be activated again. Back up first, and change one thing at a time.

## Adding another environment

Follow [Step 2 of Getting started](03-getting-started.md#step-2-make-an-environment) again with a different folder name. Leave `backplane.toml` as it is unless the new one should be the default. Restart Backplane to see it in the list.

## Backing up

Everything that makes up an environment is in its folder, unless you have pointed its settings at a disk somewhere else.

1. Shut the environment down.
2. Copy its whole folder to another disk.

To restore it, shut the environment down and copy the folder back.

> **Caution:** Never copy a virtual disk while its environment is running. The copy may look fine and turn out to be useless.

## Moving to another computer

Virtual disks are ordinary QEMU disk images, in the qcow2 format if you followed this handbook. Copy the folder into `vm` on another computer with Backplane, or use the disk with other QEMU software and set the rest up there by hand.
