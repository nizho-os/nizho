<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/branding/nizho-wordmark-dark.svg"/>
    <img src="assets/branding/nizho-wordmark.svg" width="300" alt="Nizho"/>
  </picture>
</p>

<p align="center">A desktop Linux where privacy settings are on by default, and the system tells you plainly what it checked and what it didn't.</p>

<p align="center"><strong><a href="https://nizho-os.github.io/nizhoweb/">Website</a></strong> · <a href="https://nizho-os.github.io/nizhoweb/#tour">Short tour recording</a> · <a href="https://nizho-os.github.io/nizhoweb/docs/">Docs</a></p>

<p align="center">Version 0.1.0-dp1 · Nizho Preview · GPL-3.0</p>

<p align="center">Listed on <a href="https://origintech.live/products/nizho-os">Origin Tech</a></p>

> **Nizho is a separate project that began as a copy of [ArkaOS](https://github.com/thulasiramk-2310/Arka).** Both were
> created by Thulasiram K ([thulasiramk-2310](https://github.com/thulasiramk-2310)); ArkaOS continues on its own. Every test result in this README and in
> [docs/TEST-LOG.md](docs/TEST-LOG.md) dated before 2026-11-01 was recorded on ArkaOS builds. The first Nizho image
> was built and booted in a VM on 2026-11-01 (splash, setup, login and desktop all came up). Nothing has been tested on real hardware under the Nizho name. ArkaOS builds have run on two laptops ([details](docs/HARDWARE.md)).

<p align="center">
  <img src="assets/branding/hero.svg" width="100%" alt="Nizho layers from top to bottom: you, the desktop, nizhod (the privacy daemon), the immutable image, the Linux kernel, hardware"/>
</p>

---

## What is Nizho?

Nizho is a desktop Linux we are building around one idea: the privacy
settings that matter should already be on when you first log in, and the
system should say clearly what it checked.

It is not a new kernel and not a distribution from scratch. It is Fedora's
bootc image with KDE Plasma on top, a small Rust daemon called
[`nizhod`](nizhod/), a few apps of our own, and a sandboxed Firefox.

The OS ships as one image. The root filesystem is read-only while the system
runs. An update swaps in a whole new image, and the previous one stays so you
can go back. `nizhod` applies a handful of privacy settings and checks them
again about once a minute. When it says a setting is *Configured*, that
setting is in place. It does not mean your apps or your network traffic are
private.

> **Read this first.** This is Nizho Preview, for spare computers and virtual machines. Don't rely on it to
> protect anything important yet. ArkaOS builds have run on two laptops, installed
> next to Windows; Nizho itself and its installer have only been tested in a VM,
> and nothing here is a security guarantee. See the [threat model](docs/THREAT-MODEL.md) and
> [SECURITY.md](SECURITY.md).

## Developer Preview 1

DP1 is the first thing we released: a qcow2 disk image for QEMU/KVM, for
developers, with no installer. Everything below was tested in a VM on an ArkaOS build. The last
column says where else we have seen it work.

We released it, but its exit checklist
([docs/DP1-EXIT-CRITERIA.md](docs/DP1-EXIT-CRITERIA.md)) was never filled in.
So we can't show that every item on it was met.

| Part | What it is | Seen working |
|---|---|---|
| Read-only root (composefs) | The system files can't be changed while it runs | VM |
| Image updates | The whole image is swapped, the old one is kept | VM |
| `nizhod` | Daemon that applies and re-checks privacy settings | VM |
| Privacy page in Settings | Lists each setting and when it was last checked | Build computer |
| Browser sandbox | Firefox runs inside bubblewrap | VM |
| App permissions page | Switches for the direct grants of Flatpak apps | Build computer |
| App Library | App store front end for Flathub | VM |
| KDE Plasma look | Nizho theme, icons, cursor, sounds, wallpaper | VM, two laptops (ArkaOS builds) |
| Boot animation and login screen | Plymouth and SDDM themes | VM |
| First-boot setup | Creates your account | VM |
| Wi-Fi, Bluetooth, power profiles | KDE's own tools | Included in the image; Wi-Fi seen on two laptops (ArkaOS builds) |
| Search, clipboard, file previews | KDE's own tools | VM |

Details: [Release Notes](docs/RELEASE-NOTES-DP1.md) · [Changelog](CHANGELOG.md)

## Since DP1: work toward DP2

The work since DP1 is grouped below. Almost all of it has been tested in a virtual machine only, and each feature
says exactly what was and was not tested. The full list is in [docs/FEATURES.md](docs/FEATURES.md).

- **Real hardware (ArkaOS builds):** a USB boot and then an install next to Windows on one laptop, an install next to Windows on a second one, and what they found.
- **Installing, updating, rolling back:** an installer ISO with disk encryption, signed updates, automatic rollback.
- **Privacy and security:** setting checks, the browser sandbox, app permissions, the firewall.
- **Desktop:** the Nizho look, dock, launcher, top bar, spaces, shortcuts ([list](docs/SHORTCUTS.md)), Light and Dark, green or blue.
- **Working with files:** the format wheel, the edit wheel, make smaller, ZIP, hide private details.
- **Your files:** a Backup page in Settings and `nizho-import` (see the gaps below for what was tested).
- **For developers:** VARA and Git in setup.
- **Toolbx and the developer container:** Toolbx gives you a Fedora container for command-line tools. The developer container (`nizho-dev`) holds compilers and languages, and `dnf install` in a terminal goes there. Both share your home folder and are not a sandbox. Not yet tested in a VM, see [Installing software](docs/INSTALLING-SOFTWARE.md).

Still a preview: the Nizho installer is new and VM-tested only, only two
laptops have run ArkaOS builds, and the known rough edges are in the release validation notes and the field notes.

### Merged to main on 17 and 18 December (#16-#22)

What reached `main` in pull requests #16 to #22, with where each was tested, as the pull request says. Nizho has not
been run on real hardware; none of these pull requests reports a hardware test of Nizho.

- **Hardware feedback fixes and smaller updates (#16):** dock, launcher, cursor, Firefox, clipboard, install percentage and
  frozen-browser fixes, and updates that keep unchanged layers identical. Tested in a VM with Secure Boot (desktop, dock, Privacy
  Dashboard, encrypted DNS, read-only root, services). Not tested on hardware. The Linux 7.4 test kernel was removed again; main keeps
  Fedora's kernel.
- **Wallet window after automatic login, hourly update status (#17):** checked by hand in a VM.
- **App Library, Windows programs, ribbon wallpaper (#18):** in a VM, App Library added Flathub, found and installed Bottles, and
  opening a `.exe` handed it to Bottles through the document portal. The ribbon wallpaper per screen size: not named in the test notes.
- **Download progress in App Library (#19):** in a VM, VS Code installed from App Library and the bar showed how much had downloaded
  and which part it was on. Not tested on hardware.
- **Real download size, one language (#21):** in a VM, App Library showed 1.2 GB for VS Code before Install and the time left while
  installing, and the translations download was 512 bytes (before, every language was fetched).
- **17 December batch (#22):** meeting mode (Do Not Disturb, screen and sleep holds, upkeep jobs wait) and focus priority (the front
  app gets a higher CPU weight) worked in a VM, as did setup, desktop, dashboard and the dynamic wallpaper in both looks. The gestures
  plugin failed to load in that VM; a later commit changed the build to load it the way KWin does, and the test notes do not say it
  was run again. Battery saver needs real hardware and has not been tested. Developer tools, typing and Windows apps in this batch:
  not named in the test notes.

### Known gaps

What a daily-use desktop needs that Nizho does not do yet, or that nobody has tested:

- **Video and audio formats:** only Fedora's free codecs are installed, so some files (for example H.265 video or AAC audio) may not play. Not tested. VLC is in App Library's suggested list (as a sandboxed Flatpak from Flathub) and brings its own codecs, so it should cover most of these files; we have not checked that either.
- **NVIDIA graphics cards:** there is no proprietary NVIDIA driver, so those cards use the open driver. Not tested.
- **Backing up your files:** rollback protects the system, not your documents. Settings has a Backup page that saves your files, encrypted, to a drive you choose ([details](docs/BACKUP.md)). The tool was tested on a development computer and the page in a virtual machine, not with a real external drive. A failed scheduled backup shows one notification; that has not been tried on a running Nizho. It is not an offsite backup.
- **Bringing your files over:** `nizho-import` copies your documents and pictures from a Windows or macOS drive without changing the drive or overwriting your files ([details](docs/IMPORT.md)). It is a command-line tool, tested with temporary folders only, not on real drives. It does not bring apps, browser data or passwords.
- **Language and keyboard:** setup now asks for both. It has unit tests and a preview render, but has not yet been run in a booted image. We have not checked how much of the desktop is translated into each language.
- **Never tried:** printing, scanning, webcam, several monitors, Bluetooth pairing, hibernate (the kernel lockdown setting turns it off), suspend on any machine except those two laptops (on the second, the built-in screen can stay black after sleep), and any other hardware. See [docs/HARDWARE.md](docs/HARDWARE.md) and the plain list in [docs/NOT-WORKING-YET.md](docs/NOT-WORKING-YET.md).

VPN: not tried with a real server. [docs/VPN.md](docs/VPN.md) lists which kinds can be set up and which need a package.

---

## Coming from ArkaOS

A computer that runs ArkaOS can move to Nizho with an update, without a reinstall. Update ArkaOS first (`sudo bootc upgrade`, then restart) so the helper exists. Then run `sudo arka-switch-to-nizho` and restart when you are ready. The helper checks the free space against an estimate (not yet measured), keeps the running ArkaOS as the previous system, and pulls Nizho from an image address that ArkaOS's policy ties to Nizho's signing key. Whether an unsigned image is refused has not yet been shown in a VM.

What happens on the first start of Nizho:

- Nothing is deleted. ArkaOS settings files that would clash with Nizho's (its encrypted-DNS, IPv6 and Wi-Fi address files, its setup sudo rule, and Nizho's own first-boot sudo rule `95-nizho-oobe`) are moved to `/var/lib/nizho/from-arkaos/` under their old paths, with a `manifest.json` that lists each file with its sha256, mode and owner.
- Your documents, photos and other personal files, Flatpak apps and their data, keyrings, saved Wi-Fi networks and your account are not changed. Nizho adds its own files in your home folder, and at the first login sets the Plasma desktop to Nizho's layout, after saving a copy of your ArkaOS desktop files in a new folder `~/.local/share/nizho/from-arkaos/config-<date and time, UTC>` (the link `config-latest` points at the newest; older copies are kept).
- Your Firefox profile (bookmarks, logins, history) is copied, not moved, to where Nizho's Firefox reads it. The ArkaOS copy stays.
- Your light or dark choice and wallpaper setting are copied to Nizho's settings when Nizho has no setting of its own yet, and your accent is applied. The desktop layout is replaced by Nizho's. A Nizho file that already exists is never overwritten.
- Your computer name, DNS server and check interval are carried into Nizho's privacy settings, after value checks like ArkaOS's. Nizho keeps its firewall zone closed, so the ports and services you opened in the ArkaOS firewall zone are not carried over. They are written to the log and listed in `/var/lib/nizho/from-arkaos/manifest.json` under `firewall_openings_not_carried`, together with any rich rules, sources or port forwards, so you can see what to set up again. mdns is not carried over; Nizho's settings have no switch for it yet. Remote login and the phone link (KDE Connect) are opened by Nizho's own switches, on networks you marked as home: open the network on the Wi-Fi page and turn on Home network; then turn on Devices, Phone and other devices, Link with your phone (KDE Connect), and Advanced, Remote login, Allow remote login.
- Each step writes its "done" marker only after it finishes, so after a power cut the run repeats the step that was cut and carries on. The markers for the steps that change `/etc` are kept in `/etc/nizho/from-arkaos/`, so a new switch from ArkaOS (which brings a fresh `/etc`) moves the ArkaOS files aside again; earlier backups are kept, never overwritten. If the Firefox copy fails twice, it is not tried again at boot, so it stops holding up login; the log says to close Firefox and run `sudo /usr/libexec/nizho-from-arkaos --user-files --retry`, which tries again only for users whose copy failed. A user who already has a Firefox profile in Nizho keeps it. To replace one user's Nizho profile with the ArkaOS copy, close Firefox and run `sudo /usr/libexec/nizho-from-arkaos --user-files --retry --user <name>`. That renames the existing profile to `firefox-profile.nizho-<date>` in `~/.local/share/nizho/` (nothing is deleted) and copies the ArkaOS profile.

ArkaOS stays on disk as the previous system until you remove it. Until Nizho installs its first update, `sudo bootc rollback` and a restart go back to it. After that update, `bootc rollback` goes to the previous Nizho, and ArkaOS stays in the boot menu because it is pinned. To remove the pin later, run `sudo ostree admin pin --unpin <number>` for it (the number is in `ostree admin status`). Changes made while on Nizho (new passwords, Wi-Fi networks, printers) are not carried back to ArkaOS, because the two systems have separate `/etc` folders. Firefox history stays behind too, because the two systems have separate Firefox profiles.

What is tested: the carry-over script runs against fake root folders in `scripts/test-from-arkaos.py`, including a stop at every step and a second run. It is not yet tested in a VM or on hardware. `scripts/vm-switch-snapshot.sh` and `scripts/vm-switch-compare.py` are the tools for that run: they compare the home folder, saved Wi-Fi connections and more before the switch, on Nizho and after going back.

## Architecture

The top diagram shows the layers. The detailed map of how the pieces talk to each other is at the top of
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), together with why bootc, why Plasma, why D-Bus, and why we
don't write our own compositor.

## The privacy model

<p align="center">
  <img src="assets/branding/privacy.svg" width="100%" alt="Three separate pieces: the Firefox wrapper and bubblewrap, the Permissions app and flatpak override, and nizhod's checks shown through D-Bus in the Dashboard and tray. No single piece sees every app or connection."/>
</p>

There is no single gatekeeper. These are three separate pieces.

**The browser has a restricted view of the filesystem.** The wrapper hides your
real home, except `~/Downloads`, its own profile folder
(`~/.local/share/nizho/firefox-profile`) and its cache (`~/.cache/nizho-firefox`),
which the browser can read and write.
`firefox --private-session` leaves out the profile and the cache; files it
downloads still go to `~/Downloads`. The sandbox also gets one graphics card to
draw with, unless it runs on NVIDIA's own driver. It
exposes a short list of system files plus the Wayland and audio sockets. Audio
access can include microphone recording. The browser has to ask the desktop before
it uses the camera or shares the screen, and the answer can hold until Firefox is
closed (checked with a stand-in desktop, not yet with a real camera). The session
D-Bus is hidden. The
network is shared, so services on this computer's loopback address are
reachable. The unwrapped Firefox (`/usr/bin/firefox-unwrapped`) can still be
started directly, outside the sandbox. Our
earlier isolation checks are in [PHASE4-SANDBOX.md](docs/PHASE4-SANDBOX.md). Each
release still needs to be tested again.

**The Permissions app edits Flatpak settings.** It changes the direct grants of
installed Flatpak apps (network, audio, devices, home, Downloads, Wayland).
Portals and other access paths are separate, so a switch here is not a complete
picture of what an app can reach.

**`nizhod` checks settings.** It tries to apply MAC randomization, strict
DNS-over-TLS, a generic hostname where none was given, IPv6 temporary addresses and the Nizho
firewall zone, then checks them again: most of them about every minute, the
firewall when it changes and at least every 10 minutes. A per-network DNS
exception is shown as an exception, never as encrypted. Checks can fail, and a
configured DNS policy does not prove that every app uses it. The tray counts a
check as current only if it finished less than three 30-second polls ago.

**Time sync is not encrypted.** chrony also asks four time servers by fixed
address over plain NTP: 162.159.200.1 and 162.159.200.123 (Cloudflare),
216.239.35.0 and 216.239.35.4 (Google). A hostile network can read these
requests, forge the time or block them, and the servers see your IP address.
NTS exists and Nizho does not use it. The dashboard does not check this. See
the [threat model](docs/THREAT-MODEL.md).

OS rollback picks another system image. It does not restore older personal
files, and it can't promise the older image will boot.

## One image, three ways onto a disk

<p align="center">
  <img src="assets/branding/installation.svg" width="100%" alt="One container image becomes a qcow2 for VMs, a raw disk image for a USB stick, or an installer ISO that encrypts the disk by default. All three lead to the first-boot Nizho setup. The image is also published to ghcr.io, where installed systems get updates."/>
</p>

All three start from the same container image, and all three end in the same
first-boot setup. The ISO's installer also edits `/etc/fstab` and points the
system at the published image, so the installed systems are not byte-for-byte
the same. The qcow2 and raw images come out of different tools, and only the
qcow2 is the DP1 release. The strategy doc is partly out of date. See
[docs/INSTALLATION-ARCHITECTURE.md](docs/INSTALLATION-ARCHITECTURE.md).

## How it's built

<p align="center">
  <img src="assets/branding/workflow.svg" width="100%" alt="Three of our GitHub Actions workflows: Image (build, split into layers, push to ghcr.io, sign), Source checks (shell, Python and Rust tests), and Stick image (run by hand: verify signature, install to a raw disk, keep for 3 days)"/>
</p>

GitHub Actions builds and signs the image and runs the source tests. It does
not boot the image. We do that by hand in a VM. Our rule is that nothing counts
as done until we have watched it work in a booted VM, because **a build that
compiles is not a build that works**. For security claims we also check the
exact deployed file, path and user. `scripts/qa-boot-loop.sh` boots an image
many times and records failures. Our target was 100 of 100 clean boots before
DP1. [docs/DP1-EXIT-CRITERIA.md](docs/DP1-EXIT-CRITERIA.md) lists it as not
checked off, and we have no recorded run of it, so we can't say it was met. See
also [docs/TESTING.md](docs/TESTING.md).
To build it yourself, see [docs/BUILDING.md](docs/BUILDING.md).

## Screenshots

There are none yet. The screenshots we had were taken on ArkaOS builds and show the old name and logo. They will be
retaken from the first Nizho image, after it is built and tested.

## Roadmap

<p align="center">
  <img src="assets/branding/roadmap.svg" width="100%" alt="Roadmap: DP1 released (qcow2 for QEMU, VM only; its exit checklist is not filled in); DP2 in progress (real hardware, installer, signed updates; so far two laptops with ArkaOS builds and a VM-tested installer); Beta, RC and 1.0 not started and not dated"/>
</p>

Dates are announced here when they are fixed. DP2's final scope is not fixed yet;
it depends on what we learn from daily use ([DP2 notes](docs/DP2.md)).

## Repository

```
Containerfile                      the OS: everything in the image is declared here
cosign.pub                         the key installed systems check updates against

nizhod/                            privacy daemon (Rust, static musl)
nizho-pulse/                       read-only System Health service
nizho-shell/                       GTK4 first-party apps, shared design tokens and IPC types
convert/                           Convert to, edit and format wheel tools
apps/                              the app list and the nizho install command
backup/                            nizho-backup, encrypted file backups (restic)
import/                            nizho-import, copies files in from a Windows or macOS drive
hardware/                          nizho-hwreport, a hardware report for bug reports

desktop/                           the Nizho look and the desktop around KWin
  desktop/plasma-launcher/         launcher panel
  desktop/plasma-style/            popups and panel style
  desktop/panels/                  top bar on every screen
  desktop/nizho-ribbon-dock/       the Ribbon Dock, for new accounts
  desktop/crystal-dock/            the Classic dock: patch and build
  desktop/nizho-icons/             icon theme
  desktop/nizho-icons-light/       darker-edged copies of the pale icons, for the light look
  desktop/app-names/               plain names for KDE's apps ("Files", with "Dolphin" under it)
  desktop/plymouth-theme-nizho/    boot splash
  desktop/sddm-theme-nizho/        login theme
  desktop/desktop-files/           launcher entries
  desktop/nizho-design-system/     design spec: tokens, motion, components

system/                            what runs on the installed machine
  system/nizho-firstboot           first-boot setup
  system/nizho-oobe-apply          creates the account and applies your choices
  system/nizho-plasma-firstrun     first-login branding one-shot
  system/nizho-apply-look          Light/Dark and green/blue switch
  system/nizho-firefox             sandbox wrapper
  system/systemd/                  update-status publisher for unprivileged apps
  system/firewalld/                the Nizho firewall zone
  system/kernel/                   kernel hardening (boot options and runtime settings)
  system/installer/                installer ISO and disk image configuration

docs/                              architecture, building, testing, installation, release notes
scripts/                           QA harnesses, make-disk.sh, make-iso.sh, flash-usb.sh
assets/                            README diagrams
```

Research that is not part of the image lives in its own repositories, which are private for now:
nizho-agent, an on-device assistant that asks for your approval before it does anything, and nizho-wm,
a compositor prototype.

## Documentation

| | |
|---|---|
| [Fix it without help](docs/FIX-IT.md) · [Print this](docs/PRINT-THIS.md) | what to do when something does not work, sorted by what you see; two lists for paper |
| [Architecture](docs/ARCHITECTURE.md) | why each piece exists and how they talk |
| [Building](docs/BUILDING.md) | source to image to VM |
| [Testing](docs/TESTING.md) | how we verify, the QA scripts, budgets |
| [Installation](docs/INSTALLATION-ARCHITECTURE.md) | VM image, USB image and installer ISO (partly out of date) |
| [Features](docs/FEATURES.md) | what has been built since DP1 and how each part was tested |
| [Test log](docs/TEST-LOG.md) | what was tested, where, and what was not |
| [Evidence](docs/EVIDENCE.md) | how each claim is labelled, and the status of the ten main claims |
| [Hardware](docs/HARDWARE.md) | the two tested laptops, what is untested, how to send a report |
| [Backup](docs/BACKUP.md) · [Import](docs/IMPORT.md) | the file backup and file import tools, with limits |
| [Will my app run?](docs/APP-COMPATIBILITY.md) | what the read-only system means for your apps |
| [Threat model](docs/THREAT-MODEL.md) | what Nizho does and does not protect against |
| [What this computer contacts](docs/CONTACTS.md) | who is asked, when, what is sent, how to turn it off |
| [Ports](docs/PORTS.md) | what other computers can reach, and how to open a port for your web server |
| [One keyboard for two computers](docs/DESKFLOW.md) | how to set up Deskflow, and what does not work (not tried by us yet) |
| [Design System](desktop/nizho-design-system/README.md) | tokens, typography, motion, components |
| [Release Notes](docs/RELEASE-NOTES-DP1.md) | what DP1 has, what is known to be incomplete |

## Security

Report problems privately through the repository's Security tab (*Report a
vulnerability*). We count wording that claims more protection than the system
gives as a bug too. Details are in [SECURITY.md](SECURITY.md).

---

<p align="center">
  <strong>Nizho</strong> · <a href="https://github.com/thulasiramk-2310">Thulasiram K</a> · GPL-3.0
</p>
