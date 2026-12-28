# Ports: what other computers can reach

For developers, and for people who come from Windows. The firewall refuses connections from other computers until you open a
port. No window asks when an app starts to listen. This page shows how to open a port, close it and see what is open.

Written on 27 December 2026. Tests named here were made in a virtual machine, not on a laptop.

## What is open

A port is a numbered door for connections that come from outside. What this computer asks for itself (websites, updates, a
video call) works without opening anything.

| Network | Other computers can connect to |
|---|---|
| Any network, until you mark it as home (the firewall zone `nizho`) | No port. Only the replies that IPv6 needs to get an address. Phone Transfer is an exception, see below |
| A network you marked as home (`nizho-home`) | The same, plus UDP 5353 for the messages by which printers and other devices are found (mDNS, only to `224.0.0.251` and `ff02::fb`), phone linking (1714 to 1764, TCP and UDP) and Remote login (22, TCP), the last two only while their switch is on |
| A hotspot or cable you share (`nm-shared`) | Joined devices get an address and look up names here, no more |

- Mark a network as home in **Settings, Wi-Fi, "Home network"**. A Wi-Fi network without a password, or with the old WEP kind, can't
  be home, because anyone nearby could copy it.
- Phone linking has its switch in **Settings, Devices**, and Remote login in **Settings, Advanced**. Both are off at first.
- Phone Transfer opens one port while it offers a file, also on a network that is not home. The port closes when the transfer ends,
  after 30 minutes at the latest. Another program you run can open one such port the same way, without a password. Settings, Privacy,
  Firewall names the port while it is open. More: [the threat model](THREAT-MODEL.md#phone-transfer).
- The messages by which printers are found (`mdns`) are let in on home networks from the start. To take that out:

  ```
  sudo firewall-cmd --permanent --zone=nizho-home --remove-service=mdns
  sudo firewall-cmd --zone=nizho-home --remove-service=mdns
  ```

  Nizho leaves it out, also after a restart and an update. Printers on the network are then not found. To let them in again, use
  `--add-service=mdns` in both commands.
- In the images of test branches, Quick Share opens the same UDP port 5353 while its code waits, 11 minutes at most. That matters
  only on a home network where you took `mdns` out.

## Your own web server, on this computer only

Open no port for this. Start the server and open it in the browser on the same computer.

```
python3 -m http.server 8080 --bind 127.0.0.1
```

Then go to `http://127.0.0.1:8080`. Other computers can't reach a program that listens on `127.0.0.1`. Most development
servers start this way. The databases of `nizho-dev database` do too.

## Test your site from your phone

Three things are needed: the server listens on every address, the network is marked as home, and the port is open there.

1. Start the server for every address. For example:

   ```
   python3 -m http.server 8080 --bind 0.0.0.0
   ```

   Other tools have an option for it, often `--host` or `--host 0.0.0.0`. The Python server shows the whole folder it was started
   in to everyone who can reach it, so start it in the right one.
2. Mark the network as home in Settings, Wi-Fi.
3. Open the port on home networks. This lasts until you restart the computer:

   ```
   sudo firewall-cmd --zone=nizho-home --add-port=8080/tcp
   ```

4. Find the address of this computer with `ip -brief address`, and open `http://ADDRESS:8080` on the phone.

Done? Close it again:

```
sudo firewall-cmd --zone=nizho-home --remove-port=8080/tcp
```

Everyone on that home network can reach the port while it is open. To let the firewall close it by itself, add a time to the
command in step 3, for example `--timeout=1h`. That option is firewalld's own; we have not tried it on Nizho.

### If the phone can't connect

- `ss -ltn` shows what listens. `0.0.0.0:8080` or `*:8080` is right, `127.0.0.1:8080` is not.
- `sudo firewall-cmd --get-active-zones` shows which zone your network is in. It has to be `nizho-home`.
- Some Wi-Fi networks, often the ones for guests, keep devices apart. You can only change that on the router.
- `sudo firewall-cmd --zone=nizho-home --list-ports` has to name the port. If it does and the phone still says "connection
  refused", most likely no program listens there.

## Keep a port open

To keep a port open after a restart, save it, then load the saved rules:

```
sudo firewall-cmd --permanent --zone=nizho-home --add-port=8080/tcp
sudo firewall-cmd --reload
```

`--reload` also closes the ports you opened without `--permanent`. To close a saved port, use `--remove-port` with
`--permanent`, and reload again.

`--zone=nizho` in place of `--zone=nizho-home` opens the port on every network that is not home: the café, the train, the
college. If you leave `--zone` out, that is also what you get. Do it only when you mean it.

`firewall-config` is the same with windows. It is part of Nizho.

## What Nizho does with a port you opened

The port stays open. Nizho shows it and asks if you want to keep it.

- **Where:** Settings, Privacy, Firewall. Overview says "A port is open that no switch in Settings opened."
- **What it shows:** the number, on which networks it is open, and for how long: until the next restart, or until it is closed.
  A port that is saved but not open yet is shown too.
- **What it asks:** "Keep open until restart" or "Keep open". It needs the administrator's password. After that Nizho stops asking,
  and the page says "Changed from default".
- **What it can't do:** it can't tell which app uses the port. It can't close the port yet either. Use the command above, or the
  app that opened it.

These ports are different, because a switch in Settings belongs to them:

| What happened | What Nizho does |
|---|---|
| The port of phone linking or Remote login was opened by hand while its switch is off | Closes it and tells you |
| The same, on a network that is not home, while the switch is on | Leaves it open, tells you once. The page can close it |
| It was closed by hand on home networks while the switch is on | Leaves it closed, tells you once. The page can open it again |
| A wide range was opened that includes it, for example 1 to 65535 | Leaves it open and shows it |

If the firewall itself is stopped, or its main setting is changed, Nizho puts it back and tells you.

Nizho looks when the firewall reports a change, and at least every 10 minutes.

**How far this was tested:** on 25 December 2026, in a virtual machine, a port opened by hand could be reached from outside, a
closed one was turned away, a saved port was still open after a restart, and one that was not saved was closed. The page and the
questions described in this section were tested with stand-ins only, not yet on a running Nizho.

## Containers

- A port published by a container you run without `sudo` (`podman run -p 8080:80 ...`) belongs to an ordinary program. The firewall
  applies to it, so other computers need the port opened as above. To keep it to this computer, write `-p 127.0.0.1:8080:80`.
- **With `sudo podman`, the rules above do not cover the port.** The container puts its own rules into the kernel, so the port can be
  reachable from other networks, and Settings may not show it. Write `127.0.0.1:` in front, or stop the container when you are done.
- `podman ps` and `sudo podman ps` list the ports of running containers.

We know this from how Podman works. We have not tested it on Nizho.

## See what is open

```
ss -ltnu                                                # what listens on this computer
sudo ss -ltnup                                          # the same, with the names of the programs
sudo firewall-cmd --get-active-zones                    # the zone of each network
sudo firewall-cmd --zone=nizho --list-all               # rules for networks that are not home
sudo firewall-cmd --zone=nizho-home --list-all          # rules for home networks
sudo firewall-cmd --permanent --zone=nizho-home --list-ports   # saved ports
```

A program in the first list is reachable from outside only if its port is also open in the firewall, or if it runs in a
container started with `sudo`.

To check from outside, use another computer on the same network: `nc -vz ADDRESS 8080`. A check from this computer to itself does
not pass the firewall in the same way.

## Words you may know from Windows

- **Private network:** on Nizho, a network you marked as home.
- **Public network:** every other network.
- **A rule for an app:** here a rule belongs to a port number, not to an app.
- **The firewall window:** Settings, Privacy, Firewall shows the state. `firewall-config` and `firewall-cmd` change the rules.

More: [firewalld's page about `firewall-cmd`](https://firewalld.org/documentation/man-pages/firewall-cmd.html),
[phone linking](PHONE-LINK.md), [one keyboard for two computers](DESKFLOW.md), [the threat model](THREAT-MODEL.md#network-privacy).
