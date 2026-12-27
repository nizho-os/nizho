# One keyboard and mouse for two computers

Deskflow lets the keyboard and mouse of one computer control another one next to it. You move the pointer over the edge of
the screen, and it goes on on the other computer. Both must be on the same network. Deskflow is a separate project. It is not
part of Nizho, and we do not make it.

**We have not tried Deskflow on Nizho, not in a virtual machine and not on a laptop.** This page is put together from
Deskflow's own documents and code, from KDE's code and from Nizho's settings, read on 27 December 2026. If you try it,
[tell us how it went](https://github.com/nizho-os/nizho/issues/new).

## Two words

- **Server:** the computer whose keyboard and mouse you use.
- **Client:** the computer you control with them.

Either one can be the Nizho computer. The other can run Linux, Windows or macOS.

## 1. Install it on both computers

On Nizho, open **App Library** and search for Deskflow. It comes from Flathub. The version there was 1.27.0. In a terminal, once App
Library has been opened:

```
flatpak install --user flathub org.deskflow.deskflow
```

Flathub lists what it may use: the network, the display and the tray. It gets no access to your home folder. For another system, see
[Deskflow's download page](https://github.com/deskflow/deskflow/releases). Use about the same version on both.

## 2. If Nizho is the server, open one port at home

Deskflow uses port **24800, TCP**. Only the server needs it open. If Nizho is the client, skip this step.

1. Mark your network as home: **Settings, Wi-Fi, "Home network"**.
2. Open the port there:

   ```
   sudo firewall-cmd --zone=nizho-home --add-port=24800/tcp
   ```

This lasts until you restart the computer. To keep it, or to close it, see [Ports](PORTS.md#keep-a-port-open). Settings, Privacy, Firewall
then shows port 24800 and asks if you want to keep it.

**Do this on home networks only.** Everyone on a network where the port is open can try to connect to Deskflow. On a network that is not
home the port stays closed, so Nizho as the server does not work there. That is on purpose.

## 3. Connect

1. **On the server,** open Deskflow and choose "Use this computer's keyboard and mouse". Press "Configure Server" and place the other
   computer where it stands on your desk. It must have the same name there as Deskflow shows on the other computer under "This
   computer's name". Press "Start".
2. **On the client,** choose "Use another computer's mouse and keyboard", type the server's address (`ip -brief address` shows it) and
   press "Connect".
3. **Deskflow asks about a fingerprint,** on the client and perhaps on the server too. Compare it with the one on the other screen, and say yes only if they are the
   same. That is how you know you are connected to your own computer.
4. **Nizho's desktop asks as well.** On the server it asks if Deskflow may take over the pointer and the keyboard. On the client it
   asks if Deskflow may control this computer. Without your yes it does not work. In the code of both, the question can offer a
   tick box to remember your answer.

Everything you type for the other computer goes over the network, passwords too. Deskflow encrypts it unless you turn off "Enable TLS
Encryption" in its preferences. Leave that on.

Deskflow sends the computer's name to the other side. The name can be changed in Deskflow without changing the name of the computer.

## What does not work, or not well

Nizho's desktop runs on Wayland. There an app can't read the keyboard of other apps or move the pointer by itself. It has to ask the
desktop, through a so-called portal. Deskflow supports this with KDE Plasma, both as server and as client. Its own README says that
some features may be unavailable or broken on Wayland. Its developers and users report:

- **Copy and paste** between the computers needs Plasma 6.7.1 or newer. Nizho has 6.8.4. There are open reports that
  [copying gets stuck](https://github.com/deskflow/deskflow/issues/10292) and that
  [apps wait for the clipboard](https://github.com/deskflow/deskflow/issues/10401) while the other computer is being controlled. If that
  happens, turn off "Enable clipboard sharing" in the server's configuration.
- **Screens that turn off.** Deskflow on the server can [crash when the monitors turn off](https://github.com/deskflow/deskflow/issues/10402)
  to save power. That report is about Plasma too, and is still open.
- **The pointer** may stay visible on a computer after it has moved on to the other one.

Not known to us: whether it works on the lock screen, with several monitors, with screens of different scaling, in full-screen games, with
touchpad gestures, and with Tamil or Hindi typing. Before the first sign-in it can't work, because Deskflow starts with your desktop.

## If it does not connect

- Are both computers on the same network, and is it marked as home on the server?
- `sudo firewall-cmd --zone=nizho-home --list-ports` on the server has to show `24800/tcp`.
- `ss -ltn` on the server has to show a line with `:24800`. If not, Deskflow is not running as the server.
- Some Wi-Fi networks, often the ones for guests, keep devices apart.
- A VPN on one of the computers can send the connection the wrong way. Try without it.

## Stop using it

1. Quit Deskflow on both computers.
2. On the server, close the port: `sudo firewall-cmd --zone=nizho-home --remove-port=24800/tcp`. If you saved it, see
   [Ports](PORTS.md#keep-a-port-open).
3. Remove the app in App Library.

## Sources

- [Deskflow's README](https://github.com/deskflow/deskflow) and
  [its settings](https://github.com/deskflow/deskflow/blob/master/docs/Configuration.md): the port, encryption, computer names.
- [Deskflow on Wayland](https://github.com/deskflow/deskflow/discussions/7499): what each desktop supports and what is missing.
- [Deskflow on Flathub](https://flathub.org/apps/org.deskflow.deskflow): the version and what the app may use.
- [KDE's portal code](https://invent.kde.org/plasma/xdg-desktop-portal-kde): the questions the desktop asks.
