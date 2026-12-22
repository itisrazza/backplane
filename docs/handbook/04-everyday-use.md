# Everyday use

## Turning the computer on

Press the power button. You will see the Backplane splash screen while your **default environment** starts, and then the environment itself.

## Turning the computer off

Shut down from inside the environment, just as you always have. In Windows XP, choose **Start**, then **Turn Off Computer**, then **Turn Off**. When your primary environment has shut down, Backplane closes anything working in the background and turns the computer off.

If you still have work open in another environment, Backplane does not close it. What you see next depends on how many there are:

| Still open | What happens |
|---|---|
| One environment | Backplane shows it |
| Several | Backplane opens the manager, so you can visit each one |

Shut those down too, and the computer turns off after the last one. You choose which environments hold the computer open; see [Blocking and non-blocking](07-environments.md#blocking-and-non-blocking).

If your primary environment crashes, or you stop it with **Power off**, the computer stays on and the manager opens, so that you can start it again.

> **Note:** This is not finished. In this version, the computer turns off only when *nothing* is running, whichever environment you shut down, and even if it crashed. If anything else is running, Backplane shows that instead. This includes the manager, which keeps running once you have opened it.

### Turning off everything at once

1. Press the power button to open the interrupt menu, and choose **Settings**. The manager opens.
2. Press the power button again, and choose **Shut down**.

Backplane asks every environment to shut down, then turns the computer off when they have.

> **Note:** On a computer set up for development, Backplane may be told to leave the computer running after the last environment shuts down.

> **Caution:** Holding the power button down for several seconds cuts the power at once, as on any computer. Unsaved work is lost and disks can be damaged. Keep it for when nothing else works.

## The keyboard

Every key goes to the environment in front of you: Ctrl+Alt+Del, the Windows key, function keys, all of them. Backplane keeps none for itself.

The one exception is the **power button**, which opens the [interrupt menu](05-interrupt-menu.md).

## The touchpad and mouse

Backplane looks after the touchpad, so the environment needs no driver for it. External USB keyboards and mice work as soon as you plug them in, in whichever environment is on screen.

## The screen

An environment draws at the size it has chosen. If it chooses a size larger than your screen, only the top left part can be seen, and the pointer can wander out of sight.

In Windows XP, right-click the desktop, choose **Properties**, then the **Settings** tab, and pick a size that is no larger than your screen.

## Sound

Set the volume inside the environment as usual. The computer's own volume, which covers every environment, is in the [interrupt menu](05-interrupt-menu.md#network-volume-and-battery).

If several environments are running, you hear all of them.

## Switching between environments

1. Press the power button.
2. Choose **Switch to…**.
3. Choose an environment. If it is not running, Backplane starts it.

You may see the splash screen for a moment on the way. The environment you left keeps running, unless both are primary environments; see [Primary and portable](07-environments.md#primary-and-portable).
