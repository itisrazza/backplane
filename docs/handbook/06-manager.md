# The Backplane manager

The manager is Backplane's control panel. Think of it as your computer's BIOS setup screen, but one you can visit without restarting.

## Opening the manager

1. Press the power button.
2. Choose **Settings**.

The manager takes a few seconds to appear the first time. Your environment carries on running while you are there.

To go back, open the **Environments** page, select your environment and choose **Switch to desktop**.

> **Note:** The manager is an environment itself, and has to be set up like one. If **Settings** is missing from the interrupt menu, it has not been. The [development guide](https://github.com/itisrazza/backplane/blob/main/docs/development.md#running-the-management-vm) explains how.

## A tour of the window

![The manager's Environments page, with Windows XP selected](images/environments.png)

The bar along the top has a tab for each page:

| Page | What it is for |
|---|---|
| **Environments** | Starting, showing and stopping environments |
| **Media** | Disc images and virtual disks |
| **Devices** | USB devices and the computer's own hardware |
| **Network** | How the computer and its environments are connected |
| **System** | Information about the computer, what is running, and storage |

At the right of the bar are the network, sound, battery, clock and power. They show the computer's own. Choose the network to join a wireless network or turn Wi-Fi on or off, the sound to change the volume, and the power to go back to your environment, or to restart or shut down the whole computer.

Each page has a list on the left. Select something there to see it on the right.

## What works today

The manager is ahead of the rest of Backplane: many of its screens are there to show where things are going. Anything not listed here is a preview with made-up examples, and choosing it does nothing.

| Page | Working now | Preview only |
|---|---|---|
| **Environments** | Seeing each environment; starting, showing and stopping it; changing its memory, machine, display, network card and how it starts | Making and deleting environments; changing disks, discs and sound cards; snapshots |
| **Media** | | Everything |
| **Devices** | USB devices, redirecting them, assignment rules, built-in hardware | Bluetooth |
| **Network** | Connections, addresses, the topology picture, and wireless networks you have joined before | Joining new wireless networks, firewall, services and diagnostics |
| **System** | System information, activity, storage, the list of displays, volume | Events and other settings |

Until the previews are finished, other settings are changed by editing text files. See [Settings reference](a-settings.md).

## Seeing what is running

On the **System** page, choose **Activity**. It lists each environment and Backplane itself, with how much of the processor, memory, disk and network each is using. The **History** tab draws the last little while as charts.

![The Activity page, listing environments and what each is using](images/activity.png)
