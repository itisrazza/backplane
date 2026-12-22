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

The list has only networks that are in range and that the computer already knows. To join one for the first time, add it on the computer itself with NetworkManager, for example:

```bash
nmcli --ask device wifi connect "Network name"
```

## Sharing files

Other computers on your network cannot connect to an environment, so sharing a folder from inside one will not work. The other direction does: an environment can open shared folders on other computers, if they still accept connections from a system of its age.

A USB drive is often the simplest way to move files.

## Staying safe

Old operating systems no longer get security updates, and Windows XP has known faults that will never be fixed. Backplane helps by keeping an environment behind the computer's own connection, where others cannot reach in. It cannot protect you from what you open yourself.

- Do your banking, email and everyday browsing on something newer.
- Only run programs you trust, from places you trust.
- If an environment does not need the network, take its network card out: delete the `[network]` section from its `vm.toml`.
- Keep backups. See [Backing up](07-environments.md#backing-up).

> **Caution:** An environment can still reach outwards, to the internet and to other computers on your network. Treat one that has picked up a virus as you would any infected computer: shut it down and restore a backup.
