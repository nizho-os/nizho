# Print this

Two short lists for paper. Print them, or copy them by hand. The paper helps most when the computer does not.

Status on 27 December 2026: checked against Nizho's own files. The steps with Windows have not been tried with Nizho
on a real computer yet.

---

## Before you install

☐ **Copy your files to a USB drive.** Open a few of them from the drive. Then unplug it. Installing next to another
system can go wrong, and "Erase this disk" deletes everything on that disk.

☐ **If you keep Windows: write down its BitLocker key.** On your phone or in Windows, open
`account.microsoft.com/devices/recoverykey`. It has 48 digits. Windows can ask for it after installing.

☐ **If you keep Windows: make room for Nizho in Windows.** Nizho's installer does not make Windows smaller. It shows
you how when it finds too little room.

☐ **Find the keys of your computer.** Right after turning on: the boot menu is often F9, F12 or Esc. The computer's
own settings are often F2, Del or F10.

☐ **Start the USB stick from Windows with Restart, not with Shut down.**

☐ **Plug in the charger,** and choose a day on which you do not need the computer.

☐ **Have paper and a pen ready.** If you let Nizho encrypt the disk, it shows a recovery key at the end, **only
once**: 8 groups of 8 letters. Write it down before you go on.

☐ **Save the guide on your phone:** `github.com/nizho-os/nizho`, folder `docs`, `FIX-IT.md`.

If you need the computer for work or an exam this week, wait until after that.

---

## Keep this beside the computer

Do not write a PIN, a password or a key on this page. Write only where you keep them.

My Nizho recovery key is kept here (not in the laptop bag): ....................................................

My BitLocker key for Windows is kept here: .....................................................................

My backup drive is kept here, and its own recovery key here: ...................................................

Last backup, day: ..............................................................................................

Key for the boot menu of this computer: ........................................................................

Key for the settings of this computer: .........................................................................

Maker and model: ...............................................................................................

Someone I can ask, phone number: ...............................................................................

**It hangs or the screen is black.** If it says "Installing updates", or it restarts by itself after an update, leave it
alone for ten minutes, with the charger in. Otherwise hold the power button until the computer turns off. Turn it on
again.

**Start the version from before the last update.**

1. Turn the computer on and wait for the list with "Nizho" in the first line. It stays for 5 seconds.
2. No list? Turn it on again and press Esc several times as soon as it starts.
3. Choose "Previous version" (or "Another version") with the arrow keys and press Enter.
4. If it works, leave the computer on for a minute or two. This version then starts from now on. Settings › Updates ›
   "Check, download, or go back" says so. If it says that the other version starts next, press "Keep this version". The
   same in Terminal: `sudo /usr/libexec/nizho-upgrade rollback`.
5. If you changed your sign-in password after the update, the old one is valid again.

**Start Windows.** Choose "Windows" in the same list, or "Windows Boot Manager" in the computer's boot menu.

**Do not press** "Erase this disk" or "Reset this PC" to repair something. Both can delete your files.

**Never tell** your PIN, password or recovery key to someone who calls you.

**The whole guide on a phone:** `github.com/nizho-os/nizho`, folder `docs`, `FIX-IT.md`.
