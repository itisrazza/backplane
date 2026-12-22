# USB and other devices

## Plugging something in

Plug it in. If a primary environment is running, the device appears there, and Windows finds new hardware just as it would on any computer. If Windows asks for a driver, install the one that came with the device.

These stay with Backplane instead:

- **Keyboards and mice**, so that they work in every environment and in the interrupt menu.
- **Hubs**, though devices plugged into a hub are treated like any others.
- **Devices you have asked it to keep**. See [Keeping a device](#keeping-a-device).

> **Caution:** Before unplugging a USB drive, use **Safely Remove Hardware** in the environment that has it.

## Redirecting a device

You can send a USB device to a different environment, such as a portable one.

1. Start the environment that is to have the device.
2. In the manager, open the **Devices** page and select the device under **USB**.
3. Choose **Redirect…**, read any warnings, and choose the environment.

![The Devices page, showing where a USB flash drive goes](images/devices.png)

To send it back, select it and choose **Return**. It also goes back by itself when the environment shuts down. If you unplug the device, Backplane forgets the redirection.

> **Caution:** If you redirect a keyboard or mouse, it stops working everywhere else, the interrupt menu included. Make sure you have another one. If you get stuck, unplug it and plug it in again.

Redirecting a hub sends everything plugged into it, including anything you plug in later.

## Keeping a device

Some devices belong with the computer rather than an environment: a USB network adapter that gives Backplane its connection, for example. To keep one:

1. In the manager, open the **Devices** page and select the device under **USB**.
2. On the **Assignment** tab, choose **Always keep … on the host**. The button names the device's ID, which looks like `8087:0a2b`.

Backplane keeps every device with that ID, now and whenever one is plugged in. If an environment is using it, it loses it at once. To let the environments have it again, choose **Assignment rules**, select the device and choose **Remove**.

## USB 3 devices

Environments have USB 2 ports. A USB 3 device usually works, but at USB 2 speed. A few refuse to work at all.

## Bluetooth

Most laptops connect their Bluetooth adapter through USB inside the case. It goes to the primary environment like any other USB device, and you pair things with it there. The environment needs a driver for the adapter, which an older system may not have.

## Built-in hardware

The disk, screen, graphics and sound inside the computer always belong to Backplane. Each environment sees older equivalents instead. In particular, there is no 3D acceleration yet, so games that need it will run poorly or not at all.
