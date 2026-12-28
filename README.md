<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/branding/nizho-wordmark-dark.svg"/>
    <img src="assets/branding/nizho-wordmark.svg" width="300" alt="Nizho"/>
  </picture>
</p>

<p align="center">A desktop Linux where privacy settings are on by default, and the system tells you plainly what it checked and what it didn't.</p>

<p align="center"><strong><a href="https://nizho-os.github.io/nizhoweb/">Website</a></strong> · <a href="https://nizho-os.github.io/nizhoweb/#tour">Short tour recording</a> · <a href="https://nizho-os.github.io/nizhoweb/docs/">Docs</a></p>

<p align="center">Version 0.1.0-dp1 · Developer Preview · GPL-3.0</p>

<p align="center">Listed on <a href="https://origintech.live/products/nizho-os">Origin Tech</a></p>

> **Where Nizho stands on 27 December 2026: a developer preview.**
>
> - **What it is:** a desktop Linux made from Fedora 44 and KDE Plasma, with privacy settings that are on by default.
> - **What works today:** it installs next to Windows with the disk encrypted, checks its privacy settings about once a
>   minute, and refuses a system update that does not carry Nizho's signature.
> - **On one laptop:** a test build, newer than the public image (commit `9e8abd5`), installed from the USB installer on a
>   Nokia PureBook X14 with Secure Boot on. Nizho and Windows both start. Sound, camera, Bluetooth, sleep and updates have
>   not been tried by hand on that laptop yet.
> - **On a second laptop, from a USB stick:** a newer test build (commit `f404c1f`) on an HP Victus 15, for one evening
>   (25 December 2026). One update (started with a test script, not from the Updates app), sign-in, sleep and wake, the
>   screen lock, Wi-Fi, three-finger swipes and sound were tried there
>   ([what was seen](docs/TEST-LOG.md#checked-on-2026-12-25-nizho-image-a-second-laptop)). It also slept there for one
>   night on battery. The public image itself has not been tried on a laptop.
> - **In virtual machines:** the installer on eight made-up disk layouts, setup, the desktop, a refused update, and
>   going back by itself after a broken update (the last two with test builds).
> - **No download yet.** The installer is not published. You can [build it yourself](docs/BUILDING.md).
>
> Read next: [tested hardware and known limits](#tested-hardware-and-known-limits) and
> [what Nizho does not protect against yet](docs/THREAT-MODEL.md#what-nizho-does-not-protect-against-yet).

<p align="center">
  <img src="assets/branding/hero.svg" width="100%" alt="Nizho layers from top to bottom: you, the desktop, nizhod (the privacy daemon), the immutable image, the Linux kernel, hardware"/>
</p>

---

## Tested hardware and known limits

As of 28 December 2026. "Newer than the public image" means that a test build has changes the public image does not have
yet, even if that image was built later. "VM" means a virtual machine. "ArkaOS build" means a build of the project Nizho was copied from.

| | Tested where |
|---|---|
| Install next to Windows, disk encrypted | One laptop (Nokia PureBook X14, i5-10210U, 8 GB, Secure Boot on) with a test build, newer than the public image (commit `9e8abd5`), and VMs |
| Nizho and Windows both start afterwards | The same laptop, and VMs with a stand-in for Windows |
| Disk PIN and recovery key | The same laptop, and a VM |
| An update with another signature, or with none, is refused | VM with a Nizho test build (23 December 2026). Not on a laptop |
| Going back by itself after a broken update | VM with a Nizho test build (23 December 2026); VM and one laptop with ArkaOS builds. Not with the public image itself, and not on a laptop with Nizho |
| Sound from Firefox, three-finger swipes, sleep and wake, the screen lock, Wi-Fi, installing an update | One laptop (HP Victus 15) for one evening, started from a USB stick, with a test build that is newer than the public image (commit `f404c1f`). The update was started with a test script. Apart from Wi-Fi, not tried by hand on the Nokia yet |
| Microphone, camera, Bluetooth, going back from the Updates app | Not tried on a laptop with Nizho yet |
| Any other laptop | Not tested with Nizho |
| NVIDIA's own driver | Experimental. On 27 December 2026 a private test image with NVIDIA's driver ran on one laptop (HP Victus 15, RTX 3050, Secure Boot off, from a USB stick). The desktop, a 3D test and video worked. Sleep did not work, and the screen stayed black after waking. Both were repaired by hand on that stick and then worked. The repairs have not been tried as part of an image yet, and no image with this driver is published. The normal image uses the open driver |

**Known limits**

- There is no download yet. The date is announced here when it is fixed.
- An update can be lost at the restart in the public images before commit `f6cf4b3` (28 December 2026); you then stay on
  the version you have. The repair is in the public image since then, but the update that brings it can still be lost.
  [What to do then](docs/UPDATE-DID-NOT-ARRIVE.md).
- In the public image your network's own DNS server can be asked as well as Quad9, also encrypted. A fix worked in a VM
  and is not in that image yet. The test build `9e8abd5` has it.
- On the first start, encrypted DNS and temporary IPv6 addresses are switched on by Nizho's privacy service, not before
  it. Until it has run, they are not active. A repair is written and not in the public image yet.
- In the current public image one three-finger swipe can do two things at once. The fix is not in that image yet. With the
  test build `f404c1f` the swipes worked on one laptop.
- Nizho does not keep every choice you make. If you rename the computer outside setup, or turn temporary IPv6 addresses
  off, it sets them back at its next check, about once a minute (read in the code, not tried).
- Found by reading the installer's code, and shown in a test with a slowed-down stand-in for the disk step. We do not
  know of a real install where it happened. After very quick changes of the choice, the installer could follow an
  earlier choice instead of the one you confirmed. That could be another disk, or erasing the disk instead of
  installing next to Windows. A repair is written and not in the public image yet. Until then, do not use the
  installer on a computer that has files you want to keep.
- On the lock screen, a space pressed while only the clock shows can count as the first character of the password, and the
  password field does not appear. It was seen on the HP Victus 15 with a test build. Move the pointer to show the field, delete what is in it and type the password again.
- Going back by itself worked in a VM on a Nizho test build that is newer than the public image. It has not been tried
  with the public image itself, or on a laptop with Nizho.
- On the Nokia the start order had to be set by hand in the firmware settings after the install. The first start of
  Windows from the Nizho menu showed Windows' recovery screen. After Continue, Windows started. The cause is not known.
- The start files are not encrypted, and Secure Boot does not check all of them
  ([what that means](docs/THREAT-MODEL.md#the-start-files)).
- On the HP Victus 15, with the test build `f404c1f`, one long sleep was measured once: 523 minutes with the lid closed, on
  battery, in the night to 26 December 2026. The laptop woke. It used 1.02 W on average (from 34.55 to 25.68 Wh). It did
  not reach its deepest power state, as in the short sleeps before. This is one laptop, one night.
- Hibernate is turned off. Printing, scanning and several monitors have not been tried.
- More in [what has not been tested](docs/HARDWARE.md#what-we-have-not-tested-at-all).

**How to check what you get.** The system image is public. This shows whether it carries Nizho's signature
([cosign](https://github.com/sigstore/cosign), run in a copy of this repository):

    cosign verify --key cosign.pub ghcr.io/nizho-os/nizho:latest

When the installer is published, its SHA-256 and the way to check its signature will be listed here.

---

## What is Nizho?

Nizho is a desktop Linux we are building around one idea: the privacy
settings that matter should already be on when you first log in, and the
system should say clearly what it checked.

Nizho began as a copy of [ArkaOS](https://github.com/thulasiramk-2310/Arka). Both were created by
Thulasiram K ([thulasiramk-2310](https://github.com/thulasiramk-2310)). Every test result in this README and in
[docs/TEST-LOG.md](docs/TEST-LOG.md) dated before 2026-11-01 was recorded on ArkaOS builds. Nizho images have been
built and booted in a VM since that day.

It is not a new kernel and not a distribution from scratch. It is Fedora's
bootc image with KDE Plasma on top, a small Rust daemon called
[`nizhod`](nizhod/), a few apps of our own, and a sandboxed Firefox.

The OS ships as one image. The root filesystem is read-only while the system
runs. An update swaps in a whole new image, and the previous one stays so you
can go back. `nizhod` applies a handful of privacy settings and checks them
again about once a minute. When it says a setting is *Configured*, that
setting is in place. It does not mean your apps or your network traffic are
private.

The kernel is Fedora's. Nizho starts it with extra options
([10-nizho-hardening.toml](system/kernel/10-nizho-hardening.toml)): memory is wiped when it is handed out and when it is
given back, and a running kernel cannot be changed through the usual ways (lockdown, `integrity`).

> **Read this first.** Nizho is a developer preview. Don't rely on it to
> protect anything important yet. Test builds of Nizho have run on two laptops since 23 December 2026, and
> nothing here is a security guarantee. See the [threat model](docs/THREAT-MODEL.md) and
> [SECURITY.md](SECURITY.md).

## Developer Preview 1

DP1 (0.1.0-dp1) was our first version, made under the name ArkaOS: a qcow2 disk
image for QEMU/KVM, for developers, with no installer. It cannot be downloaded
today. Everything below was tested in a VM on an ArkaOS build. The last
column says where else we have seen it work.

Its exit checklist
([docs/DP1-EXIT-CRITERIA.md](docs/DP1-EXIT-CRITERIA.md)) was never filled in,
so we can't show that every item on it was met.

| Part | What it is | Seen working |
|---|---|---|
| Read-only root (composefs) | The system files can't be changed while it runs | VM |
| Image updates | The whole image is swapped, the old one is kept | VM |
| `nizhod` | Daemon that applies and re-checks privacy settings | VM |
| Privacy Dashboard | Lists each setting and when it was last checked | VM |
| Browser sandbox | Firefox runs inside bubblewrap | VM |
| Permissions app | Switches for the direct grants of Flatpak apps | VM |
| App Library | App store front end for Flathub | VM |
| KDE Plasma look | Nizho theme, icons, cursor, sounds, wallpaper | VM, two laptops (ArkaOS builds) |
| Boot animation and login screen | Plymouth and SDDM themes | VM |
| First-boot setup | Creates your account | VM |
| Wi-Fi, Bluetooth, power profiles | KDE's own tools | Included in the image; Wi-Fi seen on two laptops (ArkaOS builds) |
| Search, clipboard, file previews | KDE's own tools | VM |

Details: [Release Notes](docs/RELEASE-NOTES-DP1.md) · [Changelog](CHANGELOG.md)

## Since DP1: work toward DP2

The work since DP1 is grouped below. Most of it has been tested in a virtual machine only, and each feature
says what was and was not tested. The full list is in [docs/FEATURES.md](docs/FEATURES.md).

- **Real hardware, Nizho:** an install next to Windows on one laptop, on 23 December 2026 ([what was seen](docs/TESTED-LAPTOPS.md)), and a second laptop from a USB stick, on 25 to 27 December 2026 ([what was seen](docs/TEST-LOG.md#checked-on-2026-12-25-nizho-image-a-second-laptop)).
- **Real hardware, ArkaOS builds:** a USB boot and then an install next to Windows on that same laptop, an install next to Windows on a second one, and what they found.
- **Installing, updating, rolling back:** an installer ISO with disk encryption (PIN with the TPM chip, or a passphrase, and a recovery key), signed updates, automatic rollback.
- **Privacy and security:** setting checks, the browser sandbox, app permissions, the firewall.
- **Desktop:** the Nizho look, dock, launcher, top bar, spaces, shortcuts ([list](docs/SHORTCUTS.md)), Light and Dark, green or blue.
- **Working with files:** the format wheel, the edit wheel, make smaller, ZIP, hide private details.
- **Your files:** a Backup page in Settings and `nizho-import` (see the gaps below for what was tested).
- **For developers:** VARA and Git in setup.
- **Toolbx and the developer container:** Toolbx gives you a Fedora container for command-line tools. The developer container (`nizho-dev`) holds compilers and languages, and `dnf install` in a terminal goes there. Both share your home folder and are not a sandbox. Not yet tested in a VM, see [Installing software](docs/INSTALLING-SOFTWARE.md).

Still a developer preview: test builds of Nizho have run on two laptops, the same two that ran ArkaOS builds before. The known rough edges are in
[docs/HARDWARE.md](docs/HARDWARE.md), the release validation notes and the field notes.

### Merged to main on 17 and 18 December (#16-#22)

What reached `main` in pull requests #16 to #22, with where each was tested, as the pull request says. At that time
Nizho had not run on real hardware, so none of these pull requests reports a hardware test of Nizho.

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
- **NVIDIA graphics cards:** the public image has no proprietary NVIDIA driver, so those cards use the open driver. What was tried on one laptop is in [HARDWARE.md](docs/HARDWARE.md).
- **Backing up your files:** rollback protects the system, not your documents. Settings has a Backup page that saves your files, encrypted, to a drive you choose ([details](docs/BACKUP.md)). The tool was tested on a development computer and the page in a virtual machine, not with a real external drive. Nothing warns you if a scheduled backup fails. It is not an offsite backup.
- **Bringing your files over:** `nizho-import` copies your documents and pictures from a Windows or macOS drive without changing the drive or overwriting your files ([details](docs/IMPORT.md)). It is a command-line tool, tested with temporary folders only, not on real drives. It does not bring apps, browser data or passwords.
- **Language and keyboard:** setup asks for both. Setup ran in a VM and once on a laptop with Nizho test builds; only the language and keyboard used there were tried. We have not checked how much of the desktop is translated into each language.
- **Never tried:** printing, scanning, webcam, several monitors, Bluetooth pairing, hibernate (the kernel lockdown setting turns it off), suspend on any machine except those two laptops (on the second, the built-in screen can stay black after sleep), and any other hardware. See [docs/HARDWARE.md](docs/HARDWARE.md).

VPN: not tested. The Containerfile names no VPN package, and we have not checked which VPN types the KDE package group brings.

---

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
access can include microphone recording. The session D-Bus is hidden. The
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
DNS-over-TLS, a generic hostname, IPv6 temporary addresses and the Nizho
firewall zone, then checks them again about every minute. A per-network DNS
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
qcow2 was DP1. The strategy doc is partly out of date. See
[docs/INSTALLATION-ARCHITECTURE.md](docs/INSTALLATION-ARCHITECTURE.md).

## How it's built

<p align="center">
  <img src="assets/branding/workflow.svg" width="100%" alt="Three of our GitHub Actions workflows: Image (build, split into layers, push to ghcr.io, sign), Source checks (shell, Python and Rust tests), and Stick image (run by hand: verify signature, install to a raw disk, keep for 3 days)"/>
</p>

GitHub Actions builds and signs the image and runs the source tests. Its Live ISO
workflow also runs the installer in virtual machines with eight made-up disk layouts
(seven installs, and one it must refuse) and checks that Nizho and a stand-in for
Windows start. The desktop we try by hand in a VM. Our rule is that nothing counts
as done until we have watched it work in a booted VM, because **a build that
compiles is not a build that works**. For security claims we also check the
exact deployed file, path and user. `scripts/qa-boot-loop.sh` boots an image
many times and records failures. Our target was 100 of 100 clean boots before
DP1. [docs/DP1-EXIT-CRITERIA.md](docs/DP1-EXIT-CRITERIA.md) lists it as not
checked off, and we have no recorded run of it, so we can't say it was met. See
also [docs/TESTING.md](docs/TESTING.md).
To build it yourself, see [docs/BUILDING.md](docs/BUILDING.md).

## Screenshots

There are none in this README. The ones we had were taken on ArkaOS builds and show the old name and logo. The
[website](https://nizho-os.github.io/nizhoweb/) has pictures of older Nizho test builds, taken in a virtual machine.

## Roadmap

<p align="center">
  <img src="assets/branding/roadmap.svg" width="100%" alt="Roadmap: DP1: first version (qcow2 for QEMU, VM only; its exit checklist is not filled in); DP2 in progress (real hardware, installer, signed updates; so far Nizho test builds and ArkaOS builds on the same two laptops); Beta, RC and 1.0 not started; dates are announced when they are fixed"/>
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
  desktop/crystal-dock/            dock patch and build
  desktop/nizho-icons/             icon theme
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
nizho-agent, an on-device assistant, meant to ask before it does anything, and nizho-wm, a compositor prototype.

## Documentation

| | |
|---|---|
| [Architecture](docs/ARCHITECTURE.md) | why each piece exists and how they talk |
| [Building](docs/BUILDING.md) | source to image to VM |
| [Testing](docs/TESTING.md) | how we verify, the QA scripts, budgets |
| [Installation](docs/INSTALLATION-ARCHITECTURE.md) | VM image, USB image and installer ISO (partly out of date) |
| [Features](docs/FEATURES.md) | what has been built since DP1 and how each part was tested |
| [Test log](docs/TEST-LOG.md) | what was tested, where, and what was not |
| [Evidence](docs/EVIDENCE.md) | how each claim is labelled, and the status of the ten main claims |
| [Hardware](docs/HARDWARE.md) | the laptops tried, what is untested, how to send a report |
| [Backup](docs/BACKUP.md) · [Import](docs/IMPORT.md) | the file backup and file import tools, with limits |
| [Will my app run?](docs/APP-COMPATIBILITY.md) | what the read-only system means for your apps |
| [Threat model](docs/THREAT-MODEL.md) | what Nizho does not protect against yet, the start files, and the limits of each part |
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
