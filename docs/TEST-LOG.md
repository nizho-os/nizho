# Test log

What has been tested, where, and what has not. The rule is in [TESTING.md](TESTING.md): nothing is
"done" until it has been seen working in a booted VM.

**How to read this.** The first table copies each feature's own test statement from the README,
word for word, ordered by the newest date it mentions. Nothing is added to it that the README does
not already say. The second section records what was checked on 2026-11-01, and says where. The third
records the first checks on a published Nizho image, on 2026-11-09. The status words used for claims are
in [EVIDENCE.md](EVIDENCE.md).
"Not yet on hardware" means exactly that: no real machine has run it.

## From the README (copied, not reworded)

| Feature | What the README says about testing |
|---|---|
| Installer ISO with disk encryption (first version) | Tested in a VM on 2026-10-12: install, unlocking at boot, setup with all six settings configured, the desktop, and automatic rollback after a broken update. Not tested on real hardware. |
| Fewer false alarms | Tested in a VM on 2026-10-14. |
| Signed updates from ghcr.io | Not yet on hardware. |
| Dock | Tested in a VM (2026-10-18). Not yet on hardware. |
| Launcher | Tested in a VM (2026-10-20) with mouse, keyboard and the Orca screen reader, in Light and Dark, at 150% scaling, and on two virtual screens. Not yet on hardware. |
| Top bar on every screen | Tested in a VM with two virtual screens (2026-10-20). Not yet with real monitors. |
| Popups with cut corners | Tested in a VM (2026-10-20). |
| Lock screen in Light | Tested in a VM (2026-10-20). |
| Convert files from the right-click menu | Tested in a VM (2026-10-19 and 2026-10-20). Not yet on hardware. |
| Remove hidden details | Tested in a VM (2026-10-20): a photo's camera and author, a video's GPS position and a PDF's author were gone from the copies. |
| VARA and Git | Tested in a VM (2026-10-20). Not yet on hardware. |
| KDE Connect is off by default | Tested in a VM (2026-10-20 and 2026-10-25): it started and stopped, port 1716 opened and closed, and it came back after logging in again. Not tested with a real phone. |
| Window snapping | Tested in a VM (2026-10-25) with the keyboard and by dragging. Not yet on a touchpad. |
| Move the dock | Tested in a VM (2026-10-25): each choice moved the dock and one dock kept running. |
| Night light | Tested in a VM (2026-10-25): KWin reported Night light at 4500 K when on and 6500 K when off. |
| Reduce motion | Tested in a VM (2026-10-25): the setting is written and removed, KDE's change notice is sent on the session bus, and Settings shows the real value when reopened. |
| Edit from the right-click menu | Tested in a VM (2026-10-26) with a real mouse and keyboard: the menu entries for rotate right and merge, and the crop (opened from the edit wheel), add a background and trim (MP3) windows. Black out's drag was checked in the VM, but its button was only clicked outside it. The other sound and video formats were not tested. Not yet on hardware. |
| Format wheel and edit wheel | Tested in a VM (2026-10-26) with a real drag from Dolphin: the format wheel converted a picture to WebP and left the original alone, and the edit wheel opened the crop window. Drags from Gwenview and Firefox were tested on 2026-10-19. That was the earlier round look; the octagon look (2026-10-27) has only been checked in screenshots. Not yet with a real touchpad. |
| Make files smaller, put them in a ZIP, and turn Word files into PDFs | Tested with real files on the development laptop (2026-11-01), not yet in a VM or on hardware. The smaller-video step needs the OpenH264 encoder that Nizho ships and that laptop lacks, so it is untested. |
| New setup and a Light/Dark look (Fedora 44 candidate) | Tested in a VM in both looks. Not yet on hardware. |
| Natural touchpad scrolling by default | Tested in a VM with a virtual touchpad. Not yet on a real one. |
| Installing apps shows what they can reach first | Not tested in a VM or on hardware. |
| Keyboard shortcuts page | Not tested with real key presses. |
| Three spaces | Not tested in a VM or on hardware. |

## Checked on 2026-11-01

All of this was seen in a booted VM running the stick image built from commit `506bc2d` (Fedora 44 base,
kernel 7.2.13, XFS root). Nothing here has run on real hardware. Commit `506bc2d` is older than the rename
commit `d3dd912`, so this was an ArkaOS build.

- **Setup, all 9 pages**, in Dark with Green and Blue, and in Light with Blue: each page rendered, the header
  logo turned blue when Blue was chosen, the time zone step showed a live clock line (Europe/Berlin read one
  hour ahead of UTC), and the account was created. The time zone and the accent were applied after the reboot.
- **Boot splash** showed the new logo (green, as designed). **Login screen** showed the logo and the Berlin time.
- **First desktop**: blue logo, blue wallpaper, no tagline, and one search button, one status pill and one
  spaces ridge (the duplicate-widget bug was not present). The same on the second login after a reboot.
- **Settings > Appearance > Accent colour**: Green and Blue switched the logo, wallpaper line and spaces marker
  within seconds, driven from the keyboard. Green stayed after a reboot.
- **Converting files with the format wheel and Make smaller**, run on real files inside the image's own sandbox:
  photo 6.3 MB to 1.8 MB (camera and GPS data gone), PNG 6.9 to 6.5 MB, WAV 882 KB to 21 KB (MP3), song 289 to
  49 KB, **video 3.7 MB to 0.6 MB** (H.264, 720p, AAC; the OpenH264 encoder works in the image), ZIP, Word and
  Excel to PDF, PDF to Word. A scanned PDF made no Word file, and a GIF was not shrunk.
- **The wheel's ring**: opened for a Word file, a photo, a PDF and a video; labels fit, including WORD (ROUGH) on
  two lines. A real mouse click on ZIP and on SMALLER each made the file and showed a notification.
- **Dolphin's right-click menu** listed Convert to, Remove hidden details, Edit with the edit wheel, Make smaller,
  Trim and Convert with the format wheel.
- **Privacy shield in the top bar**: a left click opened the menu with the six settings and recent events.
- **All nine Nizho apps launched from their renamed launchers**, and the dock showed the right icon for each,
  with no placeholder letters. The Bluetooth window opened on a machine with no Bluetooth.
- **Keyboard shortcuts**: 19 of the 24 listed key rows were pressed for real and the result matched the page (Meta+/,
  both wheel keys, launcher, terminal, window overview, peek, tiling, maximise and minimise, spaces, grid, clipboard,
  lock, log-out dialog). Two rows were pressed but not fully checked (Ctrl+F1, Meta+Ctrl+Left). Alt+`, Ctrl+F3 and
  Meta+Ctrl+Shift+arrows were not pressed. Meta+Up from a half-tiled window goes to a corner, so the page now says so.
- **Crash records**: none over two login sessions. The plasmashell crash seen once earlier could not be
  reproduced, so this is not proof that it is fixed.
- **Verified boot**: asked the booted XFS root to enable fs-verity on a file; the kernel answered "Inappropriate
  ioctl for device". XFS does not support it here, so nothing checks file contents by digest at boot.

**Two defects were found in this build.** Both have a fix in the working tree that has not been built or tested
in an image.

1. The time zone search only matched the start of a name: typing "Berlin" showed nothing, although the page says
   to type "Berlin or Kolkata".
2. A Blue choice in setup did not reach the login screen: its ring and button stayed green.

Minor: a notification after Make smaller on a video says "Converted" rather than "Made smaller".

## Checked on 2026-11-09 (Nizho image)

These are the first checks recorded on a published Nizho image.

- **Image:** the published Nizho image built from `main` at commit `95c2dc8`, and later at `3891a11`. The CI
  image run for `3891a11` is 42597985923. The run id for `95c2dc8` is not recorded. Which commit each check
  below ran on is not recorded.
- **How it was booted:** the Stick image workflow wrote the image to a raw disk (run id not recorded). The
  disk was booted in a QEMU/KVM VM with OVMF firmware and `-snapshot`, so the disk file was never written.
- **Where:** a VM only. Nothing ran on real hardware. The screens were viewed only as VM screenshots.

Observed on the booted desktop:

- **Logo on the dark bar**: its contrast against the bar measured 3.39:1 on the real image. Before the fix it
  measured 1.01:1.
- **Status pill** read "Privacy: 6 of 6 settings in place". The tray header read "Privacy settings are in place".
- **Dashboard, Overview**: the rows "Encrypted DNS", "Private network address", "Computer name", "Temporary IPv6
  addresses", "Sandboxed browser" and "Firewall" each read "Configured". This entry records only what
  the screen showed.
- **Dashboard, Activity** showed summary rows with subtitles.
- **Dashboard, Health** showed "Monitored checks look normal" and "None estimated", with no percentage.
- **Settings** says "Computer name".
- **Archon pin**: the image ships the tag `nizho-integration-v1.0.1` (revision
  `3626b93fda399cbda097016018a4170ee659225a`).
- **Archon bridge shutdown bug**: reproduced against the old pin, where 52 of 60 runs failed with an
  interpreter-shutdown abort when the request pipe was held open. The new pin passed 60 of 60.

Not completed:

- **A real Archon install and remove.** The CLI rejected the references that were tried: "Package must identify
  one exact application reference; use archon search to inspect available references".

Loaded by hand into a fresh Nizho VM on `3891a11`, and **not built into an image**:

- **A user-level icon theme override.**
- **The Settings Backup page with restic and `nizho-backup`**: set up, back up and restore a file worked. The
  backup went to a folder on the VM's own disk, not to a real external drive.

Not observed when this was written:

- The CI images built from later branches had not been booted.
- Nothing ran on real hardware.
- No screen was seen on a physical display. All were VM screenshots.

## Checked on 2026-12-22 (Nizho image, VM)

- **Image:** the candidate image of commit `d923fc4` (branch `test/nizho-22dec`).
- **Where:** a QEMU/KVM VM with Secure Boot on and a made-up TPM chip. Nothing here ran on real hardware.

Observed:

- **Another key is refused.** A Nizho system was told to switch to this image, which is signed with the test key
  and not with the key Nizho trusts. bootc stopped with "cryptographic signature verification failed" before it
  downloaded anything. After the test key was added inside the VM, the same switch worked.
- **Installer.** Installed next to a stand-in for Windows, with the disk encrypted. Afterwards the disk had LUKS2, a
  TPM key bound to PCR 7 that also needs the PIN, and a recovery key. `/boot` was a separate XFS partition
  without encryption. The PIN opened the disk, setup ran, and the desktop came up. The stand-in for Windows still started.
- **Boot options.** The kernel said lockdown was at `integrity`.

Not observed on that day: an image with no signature at all, going back after a bad update (both were seen on
2026-12-23, next entry), a real Windows.

## Checked on 2026-12-23 (Nizho image, VM)

- **Image:** the candidate image of commit `27c4db3` (branch `test/nizho-23dec-b`), a test build that is newer than the
  public image. It was installed as an update to the image of commit `d923fc4`.
- **Where:** a QEMU/KVM VM with the disk encrypted. Nothing here ran on real hardware.

Observed:

- **Going back by itself.** A start-up check was made to fail in the new version only. The new version started three
  times, then the version before came back by itself. Nothing was typed except the disk PIN at each start.
- **Going back by hand** with `bootc rollback` and a restart.
- **Files.** The marker files in `/home` and `/var` were unchanged after both ways of going back.
- **A good update stays.** Without the failing check, the new version stayed across two restarts.
- **No signature is refused.** bootc and rpm-ostree both stopped with "A signature was required, but no signature
  exists". Nothing was installed.
- **Another key is refused.** An image signed with the test key was refused by the key Nizho trusts. Nothing was installed.
- **Cut download.** The network was cut during a download. After a restart the same version started again.
- **Full disk.** With 477 MB free, bootc refused an update that needed 496 MB. Nothing was installed.

Not observed: a version that does not start at all, the message Nizho shows after going back, any of this on a laptop.
The same session looked at other parts of Nizho too and found faults there. This entry is about updates only.

## Checked on 2026-12-23 (Nizho image, one laptop)

- **Image:** a test build, newer than the public image (commit `9e8abd5`), from the installer ISO of Live ISO run 51231858860.
- **Where:** real hardware: a Nokia PureBook X14, Intel Core i5-10210U, 8 GB RAM, Secure Boot on. ArkaOS had been
  installed on it before and was replaced. Windows stayed.

Observed at the laptop:

- **Install.** Started from the USB installer and installed next to Windows with the disk encrypted. Nizho and Windows both start.
- **PIN and recovery key.** On a normal start the disk PIN was accepted. When Nizho was started through the boot loader
  that ArkaOS had left behind, the PIN was not enough and the recovery key was asked for. The recovery key opened the disk.
- **Setup, sign-in and the desktop** came up.

Read over a remote login on the same day:

- No failed system services. Secure Boot on. SELinux enforcing. `/usr` read-only.
- Names were looked up at Quad9 over TLS, the Wi-Fi card used a made-up address, the computer name was `nizho`, and
  Nizho's firewall zone was active. Temporary IPv6 addresses were switched on, but that network had no IPv6.
- Inside the Firefox sandbox the home folder showed only Downloads, the profile and the cache. NetworkManager's
  folder and the system bus were not there.
- Six file conversions finished (pictures, PDF, Word and sound).

What went wrong:

- After the install the laptop started the old ArkaOS boot loader, which stopped at a `grub>` prompt. The start order
  had to be set by hand in the firmware settings.
- The first start of Windows from the Nizho menu showed Windows' recovery screen.
  After Continue, Windows started. The cause is not known.
- After the menu, the screen stayed black with one old line of text for about 15 seconds before the PIN was asked for.
- Settings could not turn on remote login on the new install, because the SSH host keys did not exist yet.

Not tried by hand yet: speakers, microphone, camera, Bluetooth, touchpad gestures, sleep and wake, installing an
update, going back to the version before.

## Checked on 2026-12-25 (Nizho image, a second laptop)

- **Image:** a test build, newer than the public image (commit `f404c1f`).
- **Where:** real hardware: an HP Victus 15 (board 8DCD), started from a USB stick. Nizho was not installed on its disk.
  One laptop, one evening.

Seen by the person at the laptop. The two sleeps, the system services and the image were also read from the laptop's log:

- **An update.** The stick had an older test build. The update was started with a test script that first allows our test
  key next to Nizho's own. It installed, and the laptop started the new version. The Updates app was not used.
- **Sign-in** worked, and no system service had failed.
- **Sleep and wake.** The lid was closed twice, for about four minutes and for a few seconds. The laptop slept and woke
  both times.
- **Screen lock.** Locked and unlocked five times.
- **Wi-Fi** joined at the first try. A wrong password gave a message.
- **Touchpad.** The three-finger swipes up, down and sideways worked.
- **Sound.** A song in Firefox played through the speakers.
- **Settings.** Every page opened.

What went wrong:

- Asleep, the laptop did not reach its deepest power state. The cause is not known, and how much battery sleep uses was
  not measured.
- The Wi-Fi page in Settings said "Connecting" for about a minute when Wi-Fi was already connected.
- The Devices page said that no network was marked as home, although one was.
- The lock screen showed Fedora's wallpaper.
- The Firefox window had a close button only, without minimise and maximise.

Not tried: installing to the disk, microphone, camera, Bluetooth, going back to the version before, a refused update,
a long sleep, NVIDIA's own driver. Battery life was not measured. A long sleep and NVIDIA's driver were tried in the two
days after; see below.

## Checked on 2026-12-26 (Nizho image, one night asleep)

- **Image and laptop:** the same as on 2026-12-25: test build `f404c1f`, HP Victus 15, from a USB stick.
- **Asleep for one night.** Lid closed, on battery, 523 minutes in one sleep. The laptop woke, and Wi-Fi and Bluetooth came
  back. No crash was recorded, and no system service had failed.
- **Battery.** 34.55 Wh before and 25.68 Wh after: 1.02 W on average. Measured once, on one laptop.
- **What went wrong.** The deepest power state was again not reached. The cause is not known.

## Checked on 2026-12-27 (private NVIDIA test image)

- **Image:** a private test image with NVIDIA's own driver, version 620.85.02 (commit `9d224f9`). It is not published.
- **Where:** the same HP Victus 15 with an RTX 3050, from the USB stick, with Secure Boot off.
- **What worked.** The driver was in use, and no system service had failed. The desktop started. A 3D test (`vkcube`) ran on
  the NVIDIA card for 30 seconds. A video played smoothly with sound.
- **Sleep did not work.** With the lid closed the laptop tried nine times and never slept. After a repair by hand it slept.
- **The screen stayed black after waking.** It came back when it was switched on from another computer. After a second repair
  by hand it came on by itself.
- **With both repairs** the laptop slept and woke in six of six timed tries. The repairs were made on this stick only. They have not been tried as part of an image yet.
- **Going back.** The stick was then set back to test build `f404c1f` with a test script, and it started. The Updates app
  was not used.

Not tried: Secure Boot on, a second screen, a long sleep with this driver, any other NVIDIA card.

## Not yet checked

- The two fixes found on 2026-11-01, in a booted image.
- A real Archon install and remove.
- The icon theme override and the Backup page as built into an image.
- The CI images built from branches later than `3891a11`.
- On real hardware: what the "Not tried" lists of 2026-12-25 and 2026-12-27 still name, and any other laptop.
- Several monitors and a real phone.
- Whether the plasmashell crash is gone, beyond the two logins above.
