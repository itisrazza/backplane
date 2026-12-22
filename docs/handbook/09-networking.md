# Networking and security

## How environments reach the network

Backplane makes the connection, wired or wireless, and shares it. An environment sees an ordinary network card with the cable plugged in, whatever the computer is really using. There is nothing to set up inside it: leave Windows on its automatic settings.

This is why Windows XP says you have a **Local Area Connection** while you sit in a café. It is not wrong, exactly.

## Joining a wireless network

Wireless networks do not appear inside the environment. Use the interrupt menu:

1. Press the power button.
2. Choose the network item. It shows the network you are on, or **Not connected**.
3. If Wi-Fi is off, choose **Turn on Wi-Fi**.
4. Choose a network.

You can also choose the network icon at the top right of the [manager](06-manager.md).

The list has only networks that are in range and that the computer already knows. To join one for the first time, add it on the computer itself with NetworkManager, for example:

```bash
nmcli --ask device wifi connect "Network name"
```

## Sharing files

Other computers on your network cannot normally connect to an environment, so sharing a folder from inside one will not work. The other direction does: an environment can open shared folders on other computers, if they still accept connections from a system of its age.

A USB drive is often the simplest way to move files.

## Sharing a proxy or VPN

A [utility environment](07-environments.md#utility-environments) can run a VPN or proxy for the others. Each environment has a private connection of its own, so two things follow:

- A VPN covers only the environment it runs in. The others do not join it.
- To let the others use it, run a **proxy** in the same environment and open a door to that proxy.

This example opens a door to a SOCKS proxy on port 1080.

1. Make a portable environment, install Linux in it, and set up the proxy there. If you want a VPN, set that up there too, and check that the proxy uses it. The proxy must accept connections from outside its own system, not only from `localhost`.
2. In the environment's `vm.toml`, leave out the `[network]` section and set up the network card in `extra_args` instead:

   ```toml
   name = "Proxy"
   class = "portable"
   autostart = true
   memory = 512
   machine = "q35"
   rtc = "utc"
   extra_args = ["-nic", "user,model=e1000,hostfwd=tcp:127.0.0.1:1080-:1080"]

   [[disks]]
   path = "disk.qcow2"
   ```

3. Start the environment again.
4. In the other environment, set the program to use a SOCKS proxy at address `10.0.2.2`, port `1080`. That address always means the computer itself, as seen from inside an environment.

In Windows XP, some programs have proxy settings of their own. Many others follow **Control Panel**, **Internet Options**, **Connections**, **LAN Settings**.

For a tunnel to a single service, do the same with the port it uses, and point the program at `10.0.2.2`.

> **Caution:** Keep `127.0.0.1` in the `hostfwd` setting. Without it, anyone on your network may be able to use your proxy, and your VPN with it. Every environment on the computer can use the door, so think twice before opening one to a private network from a system you do not trust.

> **Caution:** A proxy or tunnel protects the connection, not what comes through it. A harmful file is just as harmful when it arrives by VPN.

## Using a modern web browser

Browsers for Windows XP cannot open much of today's web. A browser in a Linux environment can, and its window can appear on the XP desktop beside your other programs.

Two programs in Windows XP make this work. An **X server**, such as Xming, draws the windows of Linux programs. An **SSH client**, such as PuTTY, connects to Linux and carries those windows back.

1. Make a portable environment as in [Sharing a proxy or VPN](#sharing-a-proxy-or-vpn), but with at least 2048 MB of memory, and open a door to SSH instead of a proxy:

   ```toml
   extra_args = ["-nic", "user,model=e1000,hostfwd=tcp:127.0.0.1:2222-:22"]
   ```

2. In Linux, install a web browser, an SSH server and `xauth`, and check that the SSH server allows X11 forwarding.
3. In Windows XP, install the X server and the SSH client. Choose versions that still run on Windows XP.
4. Start the X server.
5. In PuTTY, enter `10.0.2.2` as the host name and `2222` as the port. Under **Connection**, **SSH**, **X11**, tick **Enable X11 forwarding**. Then choose **Open** and sign in.
6. Type the browser's name, such as `firefox`, and press Enter.

The browser is really running in Linux, so its downloads are saved there, and its sound does not come through to Windows XP. Video is likely to be jerky.

> **Tip:** If this is too slow, or a program misbehaves, VNC is a simpler alternative. It shows the whole Linux desktop in one window. Or skip all of this, and use **Switch to…** to visit the Linux environment full screen.

> **Caution:** A modern browser does not make this a safe place for private things. What you type still passes through Windows XP, where a harmful program could read it. Do your banking and other sensitive work on a different device; see [Staying safe](#staying-safe).

## Staying safe

Old operating systems no longer get security updates, and Windows XP has known faults that will never be fixed. Backplane helps by keeping an environment behind the computer's own connection, where others cannot reach in. It cannot protect you from what you open yourself.

- Do your banking, email and other sensitive work on a modern computer or phone that is kept up to date and locked with a password or PIN. Do not use any environment on this computer for it, not even an up-to-date Linux one.
- For everyday browsing, use that device too, or [a browser in a Linux environment](#using-a-modern-web-browser).
- Only run programs you trust, from places you trust.
- If an environment does not need the network, take its network card out: delete the `[network]` section from its `vm.toml`.
- Keep backups. See [Backing up](07-environments.md#backing-up).

> **Caution:** An environment can still reach outwards, to the internet and to other computers on your network. Treat one that has picked up a virus as you would any infected computer: shut it down and restore a backup.
