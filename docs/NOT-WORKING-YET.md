# What does not work yet

A plain list, as of 22 December 2026. "Not tested" means nobody has tried it on Nizho, so it may work or
not. This list is not complete.

## Does not work, or is missing

- **Passkeys or security keys in Firefox.** The sandbox does not pass these devices through, so
  we expect them not to work. Not tried on hardware.
- **Exam browsers.** Safe Exam Browser and Respondus LockDown Browser have no Linux version, so their makers
  offer nothing to install on Nizho. For an exam that needs one, use a device their maker supports, such as a Windows
  PC or a Mac.
- **Hiding your user name on college or office Wi-Fi.** With PEAP or TTLS your user name is normally sent
  before the encrypted part, so people nearby can read it. Your password is not sent that way.
- **L2TP VPNs.** The settings offer this kind, but a part of the kernel it needs is not in the image, so it cannot be
  expected to connect. Read from the package list, not tried. SSTP and strongSwan are not in the image either. The kinds
  that can be set up are in [VPN.md](VPN.md); none has been tried with a real server.
- **`.deb` and AppImage files.** Nizho does not install them.
- **Windows key + Space in a password box.** With Tamil or Hindi typing on, these keys typed a space into KDE's
  administrator password window, so the right password was refused once (seen in a virtual machine on 29 December 2026).
  That window takes the normal keyboard only, so do not press them there. Qt's code says the same happens on the lock
  screen and the sign-in screen, and with typing off; not tried there.
- **A KDE page opened from Settings** (for example Display) closes without asking when you press X, and changes you did not
  apply are lost. Press Apply or OK first. Read in KDE's code, not tried on Nizho.
- **Web pages saved outside Downloads** do not open in Firefox with a double click: Firefox sees no other folder of yours. A
  window says so. Copy the file to Downloads, or pick it in Firefox with Ctrl+O. Checked by tests on a development computer,
  not yet on Nizho.
- **Importing from Windows or macOS** has no window; it is the `nizho-import` command.
- **AirPlay speakers** are not found; Nizho does not look for them.
- **Printers on the network** are found only on a network you marked as home. On every other network the
  firewall turns the answers away. Seen in a virtual machine on 27 December 2026 with a pretend printer.
- **Shrinking Windows** to make room is not done by the installer.
- **The NVIDIA driver and CUDA** are not included.
- **Hibernate** is turned off by the kernel lockdown setting.
- **Debugging limits.** Attaching a debugger to a program that is already running needs administrator
  rights, `perf` is limited, and unsigned kernel modules (for example VirtualBox's) do not load.

## Not tested

- Printing and scanning, including printing from Firefox.
- A webcam, several monitors, Bluetooth pairing.
- Video calls, and the camera and screen sharing in Firefox. The browser can ask the desktop for both;
  that has been checked with a stand-in desktop only.
- Opening other apps from Firefox, for example returning to an app after signing in in the browser. Tried on
  a development computer with a stand-in desktop, not with a real app.
- Password managers talking to the browser, and Microsoft 365 in the browser.
- Hotel or college sign-in pages on Wi-Fi. With a DNS server of your own set for that network, its
  sign-in page may not open.
- College or office Wi-Fi that asks for a user name. The Wi-Fi page in Settings has the fields for it.
- The developer container (`nizho-dev`) on a running Nizho.
- The start menu with pictures on real computers. It was tried in a virtual machine.
- Going back after a bad update, and the message that follows, on a Nizho image.
- [Resetting a forgotten password](PASSWORD-RESET.md).
- Sleep, battery life and most hardware. See [HARDWARE.md](HARDWARE.md).

Found something that is missing here? In Settings, choose General, then "Report a problem".
