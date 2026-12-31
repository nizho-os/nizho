<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/branding/nizho-wordmark-dark.svg"/>
    <img src="assets/branding/nizho-wordmark.svg" width="260" alt="Nizho"/>
  </picture>
</p>

<p align="center">A Linux desktop with the privacy settings already on, and a page that shows when they were last checked.</p>

<p align="center"><a href="https://nizho-os.github.io/nizhoweb/">Website</a> · <a href="docs/README.md">Docs</a> · <a href="#try-it">Try it</a> · <a href="#what-was-tested">What was tested</a></p>

<p align="center">
  <img src="assets/readme/desktop.png" width="100%" alt="The Nizho desktop: a bar at the top, a dock at the bottom and a green ribbon as wallpaper"/>
</p>

<p align="center"><sub>Nizho in a virtual machine, 30 December 2026.</sub></p>

Nizho is Fedora 44 (bootc) with KDE Plasma. Encrypted DNS, a made-up MAC address for each Wi-Fi network, a firewall and a bubblewrap sandbox around Firefox are on by default, and a Rust daemon, [`nizhod`](nizhod/), checks them again about once a minute. The system is one read-only image. An update replaces the whole image and keeps the old one, so you can go back. Your files are not part of that.

This is a developer preview for a spare computer or a virtual machine. Don't rely on it to protect anything important.

<a name="tested-hardware-and-known-limits"></a>

## Known problems

State on 31 December 2026.

- **The installer can pick the wrong disk.** Change your choice very quickly and it can act on the earlier one: another disk, or erasing instead of installing next to Windows. Known only from a test made to provoke it. The repair is not out yet. Until it is, don't run the installer on a computer with files you want to keep.
- Names are looked up at Quad9, so company names and `fritz.box` are usually not found, and a DNS server you typed in, such as a home filter, isn't asked. You can allow a network's own DNS, without encryption. Where Quad9 works, that takes [two commands](docs/THREAT-MODEL.md#network-privacy). On IPv6-only networks names are probably not found.
- After a change of network or VPN, names can go to the earlier DNS server for up to a minute, longer if something fails.
- Until you have the update of 31 December, your network's own DNS server can be asked beside Quad9.
- Images published before the evening of 28 December 2026 can lose an update at the restart, and you stay on the version you have. The update that repairs this can be lost the same way. [What to do](docs/UPDATE-DID-NOT-ARRIVE.md)
- On the first start, encrypted DNS and temporary IPv6 addresses are off until `nizhod` has run.
- If you rename the computer after setup, or turn temporary IPv6 addresses off, `nizhod` changes it back at its next check (from the code, not tried).
- On the lock screen, a space typed while only the clock shows can become the first character of your password. Move the pointer, clear the field, type it again.
- The files that start the system are not encrypted, and Secure Boot doesn't check all of them. Someone who has the laptop in their hands [could change them](docs/THREAT-MODEL.md#the-start-files).
- No hibernate. NVIDIA cards run on nouveau. H.265 video and AAC sound may not play (not checked).
- The Backup page has not been tried with a real external drive, and nothing tells you when a scheduled backup fails. Keep another copy.
- `nizho-import` can leave out files from a Windows drive without saying so: the OneDrive folders and any folder called "Library". Compare before you delete anything.

## Try it

There is no download yet. You can [build the image](docs/BUILDING.md) and start it in QEMU. You need podman and about 40 GB of disk; the first build takes hours.

The system image is public. To check its signature, run [cosign](https://github.com/sigstore/cosign) in a copy of this repository:

    cosign verify --key cosign.pub ghcr.io/nizho-os/nizho:latest

Nizho is set up to refuse an update without this signature. Switching from plain Fedora bootc to this image has no recorded test.

## What you see

KDE Plasma with its own top bar, dock and launcher. Apps come from Flathub through App Library. Right-click a file to convert it, shrink it or remove hidden details such as the author. That works offline.

With `dnf install` the package goes into a Fedora container in your account, because the system is read-only. The container shares your home folder. It is [not a sandbox](docs/INSTALLING-SOFTWARE.md).

<p align="center">
  <img src="assets/readme/privacy.png" width="100%" alt="The Privacy Dashboard: 6 of 6 settings in place, checked 41 seconds ago, with a list of the settings"/>
</p>

<p align="center"><sub>The Privacy Dashboard of a test build in a virtual machine, 17 December 2026.</sub></p>

"Configured" means the setting is in place. It says nothing about what your apps send. Websites still see your IP address and know you by your accounts. Firefox can read and write your Downloads folder, and its sound access can include the microphone. The [threat model](docs/THREAT-MODEL.md) has the rest.

## What was tested

The public image has not been tried on a laptop. The laptop results are from test builds with changes it doesn't have yet.

| Where | What was seen |
|---|---|
| Nokia PureBook X14, 23 December, `9e8abd5` | Installed next to Windows, disk encrypted, Secure Boot on. Both start. The start order had to be set by hand. Windows first showed its recovery screen; cause unknown. |
| HP Victus 15, 25 December, `f404c1f` | One evening from a USB stick: Wi-Fi, sound, screen lock, sleep and wake. Later one night asleep on battery; it woke up. |
| Virtual machine, 30 December, this version | Encrypted DNS on made-up networks and with two stand-ins for a VPN. An update with another signature was refused. Going back by hand worked. |
| Virtual machines, earlier builds | The installer on eight made-up disk layouts. An update broken on purpose was undone by itself (23 December). |

Two more laptops started a newer test build (`169edfa`) from an external SSD on 30 December. On an ASUS ROG Zephyrus G14 the desktop came up. On a Dell Inspiron 15 3525 there was no picture after the logo, twice; the cause is not known.

Camera, microphone, Bluetooth pairing, printing, scanning, a second screen and real VPN services are untested. Also untested on a real computer: erasing a whole disk, the Updates app, going back to the old version, Windows with BitLocker.

[HARDWARE.md](docs/HARDWARE.md) has the full list. In the [test log](docs/TEST-LOG.md), results from before 1 November 2026 are from [ArkaOS](https://github.com/thulasiramk-2310/Arka), the project Nizho was copied from.

## Repository

```
Containerfile      builds the whole system
nizhod/            the privacy daemon
nizho-install/     the installer
convert/           the file tools
desktop/           bar, dock and themes
```

[ARCHITECTURE.md](docs/ARCHITECTURE.md) has all folders and the reasons, [FEATURES.md](docs/FEATURES.md) every part and how it was tested.

Report security problems privately, in the Security tab. [Details](SECURITY.md).

Maintained by [Thulasiram K](https://github.com/thulasiramk-2310).

GPL-3.0
