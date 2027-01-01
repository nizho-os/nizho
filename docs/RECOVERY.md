# Recovery: going back to the previous version

Looking for steps, sorted by what you see on the screen? They are in [FIX-IT.md](FIX-IT.md).

Status on 2026-11-10. Read this before trusting any line below.

- The automatic rollback tests in [RELEASE-VALIDATION.md](RELEASE-VALIDATION.md) were run in
  October 2026 in virtual machines, on images built before the project was renamed to Nizho. They
  have not been repeated on an image published as `ghcr.io/nizho-os/nizho`.
- Automatic rollback has been tested in a VM and on one real laptop (12 October 2026, an ArkaOS
  build) for an update that failed its health check; a healthy update also stayed installed there.
  The case where a new version doesn't start at all has been tested only in a VM.
- The Nizho health checks described here are new. Their logic is tested with fake commands
  (`scripts/test-greenboot-checks.py`). They have not run under greenboot on a booted Nizho, and no
  rollback caused by them has been observed.

## What Nizho keeps

Nizho installs each update next to the version you are using. The version you had stays on the
disk as the previous version. Going back means starting the computer from that previous version.
Only one previous version is kept.

## What going back changes

| Part of the computer | What happens when you go back |
|---|---|
| The system (`/usr`: programs and libraries that come with Nizho) | Returns to the previous version. |
| Your files (`/home`) | Not touched. Nothing is restored and nothing is removed. |
| Other data in `/var` (Flatpak apps and their data, logs) | Not touched. |
| System settings in `/etc` | Each version has its own copy. You get the previous version's copy as it was when you last used that version. Settings you changed after the update stay with the newer version. That includes the choice of how Nizho starts (Settings › General): look at it again after going back. It also includes Remote login (Settings › Advanced), the firewall rule of Phone linking (Settings › Devices) and which networks are marked as home. If you turned one of them off after the update, it is on again after going back, also when Nizho went back by itself after a failed update. Nothing tells you, so look at those too. It also includes your sign-in password: if you changed it after the update, the old one is valid again after going back. An update installed after that keeps the password of the version you are running, and the newer password is lost. |

Going back is not a backup. It does not bring back a deleted file. It does not undo what a newer
app did to its own data, so an older app may fail to read data that a newer one rewrote. For your
files, use [BACKUP.md](BACKUP.md).

The `/etc` row comes from the ostree and bootc documentation
([ostree deployments](https://ostreedev.github.io/ostree/deployment/),
[bootc filesystem](https://bootc-dev.github.io/bootc/filesystem.html),
[bootc rollback](https://bootc-dev.github.io/bootc/man/bootc-rollback.8.html)). Nizho has tested two
files in `/home` and `/var` across a rollback in a VM. In a VM on 27 December 2026, a file added to
`/etc` after an update was missing after going back, and a password changed after the update was refused.

## How Nizho decides a boot is bad

After every start, greenboot 0.16.4 runs the check scripts in `/usr/lib/greenboot/check` and
`/etc/greenboot/check`.

- A script in `required.d` that fails marks the boot as bad. greenboot restarts the computer. After
  3 bad boots of a new version (`GREENBOOT_MAX_BOOT_ATTEMPTS` in `/etc/greenboot/greenboot.conf`)
  it goes back to the previous version.
- A script in `wanted.d` that fails is written to the journal. Nothing else happens.
- greenboot gives a script no time limit. Each Nizho script limits its own wait, and passes when `systemctl`
  does not answer.

Sources: [greenboot.rs](https://github.com/fedora-iot/greenboot-rs/blob/v0.16.4/src/lib/greenboot.rs)
(folders, `bash -C`, required and wanted),
[main.rs](https://github.com/fedora-iot/greenboot-rs/blob/v0.16.4/src/main.rs) (restarts and
rollback), [greenboot.conf](https://github.com/fedora-iot/greenboot-rs/blob/v0.16.4/etc/greenboot/greenboot.conf).
Fedora 44 ships this version
([package data](https://mdapi.fedoraproject.org/f44/pkg/greenboot)).

Required checks added by Nizho:

| Check | Fails when | Wait |
|---|---|---|
| `20_nizho_login_screen.sh` | `sddm.service` is in the failed state, or is still starting after being restarted | up to 120 s |
| `21_nizho_privacy_daemon.sh` | `nizhod.service` is in the failed state, or is still starting after being restarted | up to 60 s |

Fedora's own required DNS check (`01_repository_dns_check.sh`) is switched off in `/etc/greenboot/greenboot.conf`:
a start without internet must not count as a broken version.

Wanted checks added by Nizho: a connected display, `NetworkManager.service`, `firewalld.service`.

A wrong failure throws away a good update, so the required checks pass whenever the answer is
unclear:

- They fail only while an update is on trial, which means greenboot has recorded a version to go
  back to. On an ordinary start a failure could not lead to a rollback. greenboot would restart the
  computer three times and then stop. So the checks only report in that case.
- The login screen check is skipped during first-time setup, in a start with basic graphics and on a computer with no graphics
  device. A virtual machine with no screen attached still passes. So a version that only shows a picture with basic
  graphics can pass as healthy: go back by hand if you don't want to keep it.
- A service that is slow and was never restarted passes with a warning.

A bad update that does fail these checks costs time before the rollback: up to about 3 minutes of
waiting on each of 3 starts. If you type a disk PIN or a disk password to open the disk, every one of
those starts asks for it.

## What is covered and what is not

"VM, before the rename" means the October 2026 tests named at the top.

| Problem after an update | Covered? | Evidence |
|---|---|---|
| Kernel panic, or a stop before the login screen can start | Yes, by GRUB's boot counter and the boot options `panic=10 rd.shell=0 rd.emergency=reboot` | VM, before the rename. Not on Nizho, not on hardware. |
| A required greenboot check fails | Yes, after 3 starts | VM, before the rename, with a test check that always fails. |
| Login screen service failed or restarting in a loop | Yes, since this change | Script logic only. Before this change it was not detected. |
| Black screen while every service looks healthy | It does not go back by itself: the checks ask systemd, and cannot see the screen. If the graphics driver refuses every picture of the desktop, Nizho asks on a text console whether to restart with basic graphics (`nizho-picture-guard`). Only with one screen connected, and only within three minutes after signing in. | Its rule was tried on the log of a Dell laptop where this happened. The question itself has not been seen on a computer yet. |
| Bad graphics driver | Only if it makes `sddm.service` fail. A wrong or frozen picture is not detected. The check is skipped when no graphics device appears. | Script logic only. |
| Privacy daemon cannot start | Yes, since this change | Script logic only. |
| Download interrupted | bootc is designed to leave the running version untouched until a download is complete. Closing Updates does not stop a download, a restart does. | Closing Updates: with a stand-in for bootc. The rest is not tested by Nizho. |
| Power lost or `/boot` full while the update is applied at shutdown | The computer starts the version it had. `nizho-stale-trigger-check` stops greenboot from going back one version too far. | VM, before the rename, with a forced failure. Real power loss and a really full `/boot` were not tested. |
| Power lost while files are being written to the boot partition | Unknown | Not tested. |
| Power lost in the start after GRUB went back to the version before (three starts cut off) | Meant to keep the version before: `nizho-fallback-guard` gives GRUB three tries for the first line before greenboot swaps the two lines. Before this change a cut between the swap and the end of the checks (about 7 seconds in a VM, probably longer on the disk) made GRUB take the failed version again, at every start if that one could not start. Still open: (1) a cut after the swap, followed by three more starts that are each cut off before their checks end, leads there again; (2) a cut between the guard's write and the swap makes the failed version be tried three times before the version before returns; (3) a cut in the milliseconds while the guard's write empties and refills GRUB's notes can leave the failed version first with no counter, at every start: this risk is new with the guard; (4) if a required check fails in that same start, or `bootc rollback` fails while the checks pass, the failed version is taken again, as before the guard. Picking the version before in the start menu should get out of each of these; that was not tried. | Script logic and a model of GRUB's rule and of greenboot 0.16.6's order (`scripts/test-fallback-cuts.py`); that the guard's write reaches the place GRUB reads is by reading bootc's source. Not yet run with real cuts in a VM or on a computer. |
| First start of a new install fails | No. There is no previous version. Reinstall from the USB stick. | Not tested. |
| Wrong clock | No rollback. Secure connections can fail until the clock is right, so updates may not download. | Not tested for updates. |
| Boot loader damaged, or the firmware cannot find it | No. Nothing in Nizho repairs it. Start from the install USB stick. | Not tested. |
| An app or the desktop breaks after you are signed in | No. The checks do not look at the desktop, also when Nizho opens it without asking for your password. Go back by hand. | |

## What to do

**You are about to update the computer's firmware (BIOS).** If your disk opens with a PIN, keep the disk recovery key
at hand first: the security chip can stop accepting the PIN after a firmware update, and Nizho then asks for the key.

**The computer restarts a few times after an update and then works.** It went back on its own.
Open Updates to see which version is installed. Your files are as you left them.

**The computer works but something is wrong since the update.** Open Updates and choose "Use the
previous version after restart", then restart. Updates asks for an administrator's password. Until the
restart Updates says which version starts next, and "Keep this version" takes the choice back. In a
terminal the same thing is:

    sudo /usr/libexec/nizho-upgrade rollback

Then restart. Run a second time, the command changes nothing and says so. Do not use `sudo bootc rollback`
for this: run twice it undoes itself, and the version you left is downloaded again.

The version you went back from is then held back until a newer one comes: Nizho does not download it again
by itself. Until then its fixes are missing here, security fixes too. Updates shows it with the day you went
back, and "Use it again" takes it back (in a terminal: `sudo /usr/libexec/nizho-upgrade again`). A newer version
downloads as usual, also before you restart. Updates then says that the held one is skipped.

Updates does the other two steps without a terminal as well. In a terminal they are
`sudo /usr/libexec/nizho-upgrade check` and `sudo /usr/libexec/nizho-upgrade upgrade`. In
Updates these two ask for no password when you are signed in at the computer.

**The screen stays black, or neither the login screen nor your desktop appears.** With "Only my
disk PIN" (or password) the desktop opens without the login screen, so a missing login screen
alone is no fault.

If this began without an update, or the previous version is black too, choose "Basic graphics" in the start menu
instead of "Previous version". [What basic graphics are](#basic-graphics) is below. If a text page says "The desktop could
not show a picture on this screen", press Enter: that does the same.

1. Hold the power button until the computer turns off. Turn it on again.
2. When the start menu appears, pick "Previous version" with the arrow keys and press Enter. It is the second
   line, which can also say "Another version" or, in a plain text menu, have a longer name.
   If no menu appears, turn the computer on again and press Esc several times as soon as it starts.
3. If the previous version starts, leave the computer on for a minute or two. When its start checks have passed, Nizho
   makes it the version that starts from now on and holds the other one back until a newer one comes. Updates says so,
   and "Use it again" takes the other one back.
4. If Updates says instead that the version in use is not the one that starts next, choose "Keep this version". In a
   terminal: `sudo /usr/libexec/nizho-upgrade rollback`. This happens when Nizho cannot tell which version is the
   earlier one. When the computer goes off before the checks are done, the next start uses the newer version again:
   choose the line once more.

Step 2 depends on the start menu showing both versions. It was tried in a virtual machine on 29 December 2026: the
choice worked, but the version left behind was downloaded again. Steps 3 and 4 are the repair. It is tested with stand-ins
for GRUB, greenboot and bootc, not yet on an installed Nizho. The version you choose does this work itself, so one from
before the repair still needs "Keep this version".

What the lines of the start menu mean:

| Line | What it starts |
|---|---|
| Nizho | The version this computer uses. It starts by itself after 5 seconds. |
| Previous version | An older version that is still on the disk. |
| Newer version | After going back: the version you came from. |
| Another version | Another version on the disk, when Nizho can't tell which is older, or while one of them does not have this start menu yet. When there are more, their names on the right tell them apart. |
| Windows | Windows Boot Manager, if Windows is on this computer. |
| Basic graphics | The version in the first line, once, with basic graphics: for a screen that stays black. In a plain text menu it is called "Start with basic graphics (if the screen stays black)". |
| Firmware settings | The computer's own settings (BIOS). |

The exact name of the chosen line is on its right. A plain text menu works the same way. You see it at the
first start after installing, when the power went off while an update was put in place, and when the
pictures are missing. After a power cut the names can be out of date once. The first line is still the one that
starts by itself, and the menu puts itself right at that start if there is
room in /boot. The start menu was tried in a virtual machine, not on real computers yet.

<a id="basic-graphics"></a>**Basic graphics.** This line starts Nizho without a driver for the graphics chip (the kernel option `nomodeset`). The picture
stays as the computer's firmware set it up, and the processor draws everything. It is slower. Sleep, brightness, a second
screen or another resolution may not work. It is for one start: the next one is as always, unless you choose the line
again. Choosing it does not count as a failed start of an update. The line is there from the second start after
installing. It is new: it has not been tried on an installed Nizho yet.

**The computer's own start list.** The installer adds "Nizho" there. A Nizho USB stick, or a computer that lost its
list, gets "Nizho OS" from the start files themselves, and "Fedora" from a stick or a system made with an older Nizho.
The other systems in the list stay as they are.

**The desktop closes again and again, or you are back at the sign-in screen each time.** A fault in Nizho's touchpad
gestures or in the part of Crest that watches the top edge can do this, because both run inside the desktop. To turn them off:

1. Wait for the sign-in screen. If it does not come, go on anyway. Press Ctrl + Alt + F3 (on some laptops with Fn too). If the
   picture jumps back, press it again.
2. Type your username, not your full name: it is the one you chose when you set up Nizho. Press Enter, then type your password.
   Nothing shows while you type it.
3. Type these two lines and press Enter after each:

       kwriteconfig6 --file kwinrc --group Plugins --key nizho-gesturesEnabled false
       kwriteconfig6 --file kwinrc --group Plugins --key nizho-crest-edgeEnabled false

4. Type `systemctl reboot` and press Enter.

Your choices under Settings › Devices › Touchpad then have no effect, and three fingers up and down do nothing (with more than
one row of desktops they change the row). KWin's own gestures stay. Pushing the pointer against the top edge, or resting it on Crest's line, no longer opens Crest. The same
lines with `true` turn both on again. If it does not help, start the previous version in the start menu, as above.

Not tried in a VM or on a laptop yet. Only the setting for the gestures was tested, in a KWin 6.7.4 without a screen (Nizho has 6.8.4).

**Nothing starts at all.** Start from the Nizho USB stick and install again. Next to Windows, first delete
the old Nizho partitions ([REMOVE-FROM-WINDOWS.md](REMOVE-FROM-WINDOWS.md)). The steps there delete only
Nizho's partitions. Back up your Windows files first. "Erase this disk"
deletes everything on it. Your Nizho files are gone either way: restore them from your backup ([BACKUP.md](BACKUP.md)).

**Updates says this computer is not set to receive Nizho updates.** The computer follows an image
that gets no updates, for example because the last step of the installer failed. The message shows
the command to fix it:

    sudo bootc switch ghcr.io/nizho-os/nizho:latest

Then restart. Nizho does not run this command for you. The check that produces the message was
tested against sample `bootc status` output. It was not tested on an installed computer.

**Updates refuses to download because the disk is nearly full.** Updates asks for 3 GB free before
a download. The number is a rough guess, and a download can still fail above it. Free some space
and try again. Going back to the previous version is never refused for this reason. Updates that
download in the background do not use this check.

## After an update that did not start

Before a restart Nizho writes down the version that is waiting, also one you chose yourself with `bootc switch`.
If the computer then comes up on the old version with that one set aside, Nizho tells you once that it went back and the
date of the version that did not finish starting. What happens next depends on the reason:

- One of the required checks above failed: Nizho does not download the same version again.
- No failed check was noted, and the start menu gave up after 3 starts. The version may stop too early for the checks, but the
  battery may also have been empty, or the computer switched off at the disk PIN. Nizho downloads the version once more, like
  any update. If it does not finish starting the second time either, it is not downloaded again, and Updates says that
  no failed check was noted. A version that really never starts therefore costs you two rounds of up to 3 starts.

- The older version started before the 3 starts were used up. Then its line was chosen in the start menu, or the start menu
  could not load the newer one. Once the newer one has been loaded and greenboot has begun its checks, only the first is possible, and Updates says
  that it was chosen. Otherwise Updates says that Nizho can't tell which. In both cases the older version stays, and the
  newer one is held back until a later one comes.

A newer version downloads as usual. If Nizho cannot find out which version is offered, it downloads nothing and the
next daily run tries again. To try the failed one anyway, open Updates and choose "Try that version again". That asks
for an administrator's password. If it does not finish starting again, Nizho tells you again and does not try it by
itself. Starting the failed one once from the start menu does not count as a new try. The record is in `/var/lib/nizho-update`,
which all versions share.

This is tested with stand-in `bootc` output only. It has not been seen after a real rollback. It does not
cover a system with added packages (`nizho-dev system-add`): there the failed version can be downloaded again.
If you add a package after such a failure, Updates can go on saying that the version will not be downloaded
again, and that is then not true. Going back with `bootc rollback` yourself before the new
version has passed its health checks counts as a start that was not finished.

Going back by hand uses the same record. It is tested with stand-in `bootc` output only as well, and it does not
cover a system with added packages either. The same version published again with another digest counts as a
newer one. Which of two versions is the earlier one is read from the record and from the days they were built.

## For developers

- Checks: `system/greenboot/`. Tests: `python3 -I scripts/test-greenboot-checks.py`.
- To switch one check off on a computer, add its file name to `DISABLED_HEALTHCHECKS` in
  `/etc/greenboot/greenboot.conf`.
- Before a release claims any row above for Nizho, repeat the steps in
  [RELEASE-VALIDATION.md](RELEASE-VALIDATION.md) on a Nizho image, and add a case where
  `sddm.service` is made to fail in the update. See [RELEASE-GATE.md](RELEASE-GATE.md).
