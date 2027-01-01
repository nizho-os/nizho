# Fix it without help

For when Nizho does not do what it should and nobody is there to ask. Find what you see in the list, and do the steps
in order. Stop as soon as it works.

Status on 27 December 2026: the steps and the names of buttons were checked against Nizho's own files. Most of them
have not been tried on a real computer yet. Some buttons belong to KDE's programs, and their names can differ a
little.

**Read this before the computer breaks.** Print [the page to keep beside the computer](PRINT-THIS.md), or open this
guide on your phone now and save it: `github.com/nizho-os/nizho`, then the folder `docs`, then `FIX-IT.md`.

## What do you see?

**It does not start, or I cannot get in**

- [The screen stays black](#the-screen-stays-black)
- [A message comes instead of Nizho, or it restarts again and again](#it-does-not-start)
- [It stops at the Nizho logo](#it-stops-at-the-nizho-logo)
- [My PIN or password is refused](#my-pin-or-password-is-refused)
- [I forgot my password or PIN](#i-forgot-my-password-or-pin)
- [It asks for a recovery key](#it-asks-for-a-recovery-key)
- [Windows is missing or does not start](#windows-is-missing-or-does-not-start)

**After an update**

- [The update failed](#the-update-failed)
- [Something is worse since the update](#something-is-worse-since-the-update)

**It starts, but something is wrong**

- [No Wi-Fi](#no-wi-fi)
- [The sign-in page of a hotel or café does not come](#the-sign-in-page-of-a-hotel-or-café-does-not-come)
- [Websites do not load, or a page mentions DNS](#websites-do-not-load-or-a-page-mentions-dns)
- [No sound, or too quiet](#no-sound-or-too-quiet)
- [Everything is too small, or blurred](#everything-is-too-small-or-blurred)
- [Slow, hot or frozen](#slow-hot-or-frozen)
- [The battery empties fast](#the-battery-empties-fast)
- [It does not wake up after the lid was closed](#it-does-not-wake-up-after-the-lid-was-closed)
- [An app does not open, or closes by itself](#an-app-does-not-open-or-closes-by-itself)
- [The printer does not print](#the-printer-does-not-print)
- [Bluetooth does not connect](#bluetooth-does-not-connect)
- [The disk is full](#the-disk-is-full)
- [I deleted a file](#i-deleted-a-file)

**Other**

- [I want to remove Nizho](#i-want-to-remove-nizho)
- [None of this helped: report a problem](#none-of-this-helped-report-a-problem)

## Three things first

1. If the computer still works, copy the files you cannot lose to a USB drive before you try anything else.
2. Take a photo of any message on the screen. It is often gone after a restart.
3. Never give your PIN, your password or a recovery key to someone who calls or writes to you, whoever they say they
   are.

Words used here:

- **Settings › Sound** means: open Settings, then choose Sound on the left. To open Settings, press the Windows key,
  type `settings` and press Enter. Nizho calls the Windows key **Meta**.
- **The menu at the top right** opens with a click on the right end of the bar at the top. It has Wi-Fi, sound,
  brightness and battery.
- **The start menu** is the list with "Nizho" in its first line. It is there for 5 seconds each time the computer
  starts. If you never see it, restart and press Esc several times as soon as the computer starts.
- **The computer's own boot menu** comes before that and is not from Nizho. The key to press right after turning on is
  often F9, F12 or Esc.
- **A command** is typed in the app Terminal (Ctrl + Alt + T). Copy it exactly and press Enter. If it asks for your
  password, nothing shows while you type it.

---

## The screen stays black

**You see:** the lights are on, but there is no picture, or it goes away before you can sign in.

**Try this first:**

1. Press the key for more brightness a few times. With a separate screen, check its cable, its power and its input. If
   it says "Installing updates", or it restarts by itself after an update, leave it alone for ten minutes, with the
   charger in.
2. Hold the power button until the computer turns off. Unplug everything you do not need to start: leave the charger,
   and a separate screen and keyboard. Then turn it on again.
3. In the start menu, choose "Previous version" (or "Another version") with the arrow keys and press Enter.
4. If that one works, go on with [Something is worse since the update](#something-is-worse-since-the-update).
   Leave the computer on for a minute or two, so that this version also starts the next time.
5. If it stays black too, or there is no such line, restart and choose "Basic graphics" in the start menu. It is slower, but
   the picture may come up. The next start is as always, so choose it again if you still need it.

**If that does not help:** more steps are in [RECOVERY.md](RECOVERY.md#what-to-do).

**Stop here:** if not even the maker's logo appears, the fault most likely comes before Nizho. Installing again will not
change that. Ask the maker or a repair shop. Do not choose "Erase this disk" on the Nizho USB stick: it deletes
everything on that disk.

## It does not start

**You see:** a message such as "No bootable device", the computer's own settings, or a computer that restarts by itself.

**Try this first:**

1. If it restarts by itself just after an update, leave it alone and keep the charger in. After a failed update Nizho
   tries a few times and then goes back to the version before. If you have a disk PIN or disk password, type it at every
   start.
2. Otherwise turn the computer off, unplug USB sticks, drives and memory cards, and turn it on again.
3. Open the computer's own boot menu and choose "Nizho". The line can also say "Nizho OS" or "Fedora".
4. If you get to the start menu but not further, choose "Previous version" there.

**If that does not help:** if step 3 works each time, but the computer does not find Nizho by itself, put Nizho first in
the boot order of the computer's own settings (often F2, Del or F10 when turning on). If you have Windows, have its
BitLocker key ready first. Change only the order, nothing else, above all not Secure Boot. If nothing starts, see
"Nothing starts at all" in [RECOVERY.md](RECOVERY.md#what-to-do).

**Stop here:** installing again deletes your Nizho files. If you have no backup and need them, first ask someone who can
read the disk on another computer. They need your recovery key or disk password. Who has the key can read everything on the
disk. Type it yourself if you can. The PIN alone works only in this computer.

## It stops at the Nizho logo

**You see:** the logo, and nothing else happens.

**Try this first:**

1. Look at the ribbon. If a light runs along it every few seconds, the computer is still working. Give it ten minutes.
   If the screen says "Installing updates. Don't turn off your computer.", leave it on.
2. Press Esc. Lines of text can appear. Take a photo of the last ones.
3. Hold the power button until the computer turns off. Unplug everything you do not need to start: leave the charger,
   and a separate screen and keyboard. Then turn it on again.
4. If it stops again, choose "Previous version" in the start menu.

**If that does not help:** read on in [RECOVERY.md](RECOVERY.md#what-to-do), and [report
it](#none-of-this-helped-report-a-problem) with the photo.

**Stop here:** do not turn it off again and again within seconds. Each start needs a few minutes before you can say that
it hangs.

## My PIN or password is refused

First see which one is asked. "Enter your disk password or disk recovery key" (or "Enter the PIN to unlock the disk") comes
on the dark screen with the logo: it is the **disk PIN or disk password** you chose while installing. The screen with your name or picture asks
for your **sign-in password**. They are two different things.

**Try this first:**

1. Check Caps Lock, and Num Lock if you type the numbers at the side.
2. Check the keyboard layout. At the disk PIN it is the one chosen in the installer. On the sign-in screen, "Keyboard
   layout" is at the bottom left if there is more than one. On a different layout, y and z or some signs can have
   changed places.
3. Did you go back to an earlier version of Nizho? Then the sign-in password from before that update is valid again.
   Try the old one.
4. Turn the computer off, wait a minute, and type it once more, slowly.

**If that does not help:** see [I forgot my password or PIN](#i-forgot-my-password-or-pin).

**Stop here:** do not guess the disk PIN many times. After too many wrong tries the chip that checks it can refuse even
the right one for a while. Use the recovery key.

## I forgot my password or PIN

- **The disk PIN or disk password:** you need your Nizho recovery key. See [It asks for a recovery
  key](#it-asks-for-a-recovery-key).
- **The sign-in password, and someone else is an administrator on this computer:** they sign in and open Settings ›
  General › "Users and password", choose your name and then "Change Password".
- **The sign-in password, and nobody else can sign in:** the steps are in [PASSWORD-RESET.md](PASSWORD-RESET.md).
  Nobody has tried them on Nizho yet. If you can still open your desktop, copy your files first.

**If that does not help:** a new sign-in password does not open the wallet that keeps saved passwords (KWallet). It still
wants the old one. Without it, make a new wallet and type those passwords again. Passwords saved in Firefox are not in
that wallet.

**Stop here:** without the PIN or disk password and without the recovery key, we know of no way to open the disk, and the
people who make Nizho cannot do it either. Do not pay anyone who says they can. Look for the key first, everywhere,
before you erase anything.

## It asks for a recovery key

**You see one of two very different screens.**

**Nizho's own, with the Nizho logo: "Enter your disk recovery key".** This happens on a disk with a PIN: after wrong PINs,
when Secure Boot was switched in the computer's own settings, after some firmware or Secure Boot updates, or when the
disk was moved to another computer. A disk with a disk password asks "Enter your disk password or disk recovery key" at
every start: type the key there if you forgot the password.

1. If you or someone else has just changed Secure Boot, change it back. The PIN should then work again.
2. Find the key. It is 8 groups of 8 letters with dashes between them, and you wrote it down or photographed it at the
   end of installing.
3. Type it with the dashes. It has only letters: what looks like a 1 is the letter l.

**A blue screen from Windows that says BitLocker.** This is the key of Windows, 48 digits.

1. On your phone, open `account.microsoft.com/devices/recoverykey` and sign in with the Microsoft account used on this
   computer. For a computer from work or school, ask there.
2. Choose the key whose ID begins like the one on the screen, and type the 48 digits.

**Stop here:** a Nizho key does not open Windows, and a Windows key does not open Nizho. Do not choose "Reset this PC" or
"Erase this disk" to get past the question: both can delete your files. Nizho has no button yet that makes a new
recovery key, so keep the old one after you have used it.

## Windows is missing or does not start

**Try this first:**

1. Restart and watch for the start menu. "Windows" is below the lines of Nizho. Choose it with the arrow keys before 5
   seconds are over.
2. If it is not in that list, open the computer's own boot menu and choose "Windows Boot Manager".
3. A blue page "Choose an option" can come the first time. Choose "Continue".
4. If Windows asks for a BitLocker key, see [It asks for a recovery key](#it-asks-for-a-recovery-key).

The other way round, if Windows starts and Nizho does not come any more: in Windows choose Restart, not Shut down, open
the computer's own boot menu and choose "Nizho". If that works, put Nizho first in the boot order of the computer's own
settings. If you have Windows, have its BitLocker key ready first. Change only the order, nothing else, above all not
Secure Boot.

**If that does not help:** if "Windows Boot Manager" is in neither list, write down what you see and [report
it](#none-of-this-helped-report-a-problem). Say which buttons you pressed in the installer.

**Stop here:** do not choose "Reset this PC". Do not delete partitions, and do not type repair commands from the internet:
many are written for a computer with only Windows on it. If files on the Windows side matter, have them copied before
anything else is tried.

## The update failed

**You see:** a message in Settings › Updates, or "Nizho went back to the version it had before". That second message needs
nothing from you: the computer works with the earlier version, and Nizho looks for an update again by itself.

**Try this first:**

1. Read the sentence in Updates. It says whether the internet, the space on the disk or something else is missing.
2. Open any website to see if the internet works. On hotel Wi-Fi, sign in there first.
3. Check date and time under Settings › General › "Date and time zone". With a wrong clock an update can be refused.
4. Restart, and press "Check for updates" again. An update needs 3 GB free: see [The disk is full](#the-disk-is-full).

**If that does not help:** wait a day. The fault can be on the other side. Your computer goes on working with the version
it has. If Updates says that the computer is not set to receive Nizho updates, it shows the command that fixes this.

**Stop here:** if Updates says that the signature could not be checked, do not look for a way around it. That check is
there to refuse a system that Nizho did not sign.

## Something is worse since the update

Nizho keeps the version from before the last update, and you can go back to it. Your own files are not changed by that.

**Try this first:**

1. Restart once. Some faults are gone after that.
2. Open Settings › Updates › "Check, download, or go back". Press "Use the previous version after restart" and type
   the password of an administrator.
3. Restart. Until then Updates says which version starts next, and "Keep this version" takes your choice back.

If the desktop does not come at all: choose "Previous version" in the start menu. It then starts from now on. That is
set a minute or two after the start, when its checks are done, so leave the computer on. If Updates still says that the
other version starts next, press "Keep this version". In Terminal the same is:

    sudo /usr/libexec/nizho-upgrade rollback

The version you went back from is then held back until a newer one comes. Until then its fixes are missing here, security
fixes too. Updates shows it, and "Use it again" takes it back.

What changes when you go back: system settings are those from before the update. If you changed your sign-in password
after it, **the old password is valid again**.

If the fault comes back after some days, a newer version has probably come that has it too. Go back once more, and
[report it](#none-of-this-helped-report-a-problem), so that it can be fixed. How to pause the downloads is in
[CONTACTS.md](CONTACTS.md#updates-of-the-system). While they are paused, security fixes do not come by themselves
either. Turn them on again when a newer version is out.

**Stop here:** only one earlier version is kept. If that one has the fault too, then the last update is probably not the
reason. More in [RECOVERY.md](RECOVERY.md).

---

## No Wi-Fi

**Try this first:**

1. Open the menu at the top right, then its page for Wi-Fi. "Airplane mode" must be off. If it says that Wi-Fi is off
   by a switch, press the key with the antenna or the aeroplane on your keyboard.
2. Open Settings › Wi-Fi, turn Wi-Fi on, and press "Look for networks again".
3. If your network is there but refuses you, open it, press "Forget this network", choose it again and type the password
   again. Do this only if you know its password. Mark it as a home network again afterwards if it was one.
4. Turn the router off and on. Restart the computer too.

**If that does not help:**

- Only at work or school: some networks accept only computers they know. Open the network in Settings › Wi-Fi and turn
  on "Use this computer's real address". This network can then recognise your computer each time.
- "No Wi-Fi adapter found": if you also have Windows, start it, choose Restart there (not Shut down) and pick Nizho.
  If it is still not found, Nizho may have no driver for this Wi-Fi card.
- To get online until then, use a network cable, or join your phone by its USB cable and turn on USB tethering on the
  phone. This has not been tried with Nizho.

**Stop here:** do not install driver files from the maker's website. They are for Windows.

## The sign-in page of a hotel or café does not come

**You see:** Wi-Fi is connected, but no website opens.

If you open the page from the notice, the names of the websites you look up go to the network unencrypted until the
internet works, at most 30 minutes. Then Nizho goes back to encrypted DNS by itself. You can see that under
Settings › Privacy › "Encrypted DNS".

The top bar says "Sign-in needed" when Nizho knows of the page, and "No internet" when it only sees that nothing answers.

**Try this first:**

1. Look for the notice "This network needs a sign-in page" and press "Open sign-in page".
2. If there is no notice, open Settings › Wi-Fi, choose the network and press "Open sign-in page".
3. If still nothing comes, turn your VPN off, open Firefox and type `http://example.org`, with `http` and without an s.
   Turn the VPN on again afterwards.
4. Press "Forget this network", join it again, and answer the notice. Do this only if you know its password.

**If that does not help:** if you gave this network a DNS server of your own, take it out for this place. Otherwise ask at
the desk whether the sign-in page works for others, or use your phone's connection.

**Stop here:** such a page may ask for your room number or a code. Do not type the password of your email or your bank
there.

## No sound, or too quiet

**Try this first:**

1. Open Settings › Sound. Under "Sound plays on", choose your speakers or headphones and press "Play sound here". A
   screen or TV on a cable is often chosen instead.
2. Check that "Mute" is off, turn the volume up and press "Play a sound".
3. If you hear that sound but not your app, look under "Apps playing here" and press "Unmute" next to it. Check the
   volume inside the app or the website too.
4. Unplug the headphones and plug them in again. Then restart.

Too quiet: in the menu at the top right, open Sound and turn on "Allow louder than 100%". Use it for a short time
only: it can harm speakers.

**If that does not help:** try other headphones, or a USB or Bluetooth pair. If those work, either the speakers are
broken or Nizho does not handle them well. [Report it](#none-of-this-helped-report-a-problem) with the model of the
laptop.

Nobody hears you in a call: choose the right microphone and press "Use this microphone", and look at Settings ›
Privacy › "App permissions".

## Everything is too small, or blurred

**Try this first:**

1. Open Settings › Devices › "Display". Under "Scale", choose a larger number, such as 125 % or 150 %, and press
   Apply.
2. If you can read it, press "Keep". If you cannot, wait and touch nothing: the old size comes back by itself after
   some seconds.
3. If everything is blurred, choose the largest number under "Resolution".
4. If only one older app is blurred, look for "Legacy applications (X11)" on the same page and choose "Apply scaling
   themselves". Close the app and open it again.

**If that does not help:** for a second screen, check the cable and try another one. In the menu at the top right, Display
› "Second screen" lets you choose whether to extend, mirror or use one screen only.

Only the text of websites is too small: press Ctrl and + in Firefox.

## Slow, hot or frozen

**One window is frozen.** Wait a minute. Then press Meta + Ctrl + Esc and click the frozen window. What you had not
saved there is lost. To do nothing, press Esc.

**Everything is slow or the fan is loud.** Try this first:

1. Open "System Monitor" (press Meta and type its name). Look at "Applications" and see which one uses the most CPU or
   memory. Close it in the normal way.
2. Close browser tabs you do not need. Restart if the computer has been on for many days.
3. In the menu at the top right, open Battery and choose "Balanced" as Power mode.
4. Put the laptop on a hard, flat surface, and see that its air slots are free. Settings › General › "Health" shows
   what Nizho reads about temperature and memory.

In the first hour after installing or after a large update the computer has more to do. Wait before you judge it.

**Nothing moves at all.** Wait two minutes. Press Ctrl + Alt + Del and choose Restart. If that does nothing, hold the
power button until the computer turns off. Unsaved work is lost.

**Stop here:** if the computer gets too hot to touch, smells or turns itself off, stop using it and take it to a repair
shop. In System Monitor, end only apps you know.

## The battery empties fast

**Try this first:**

1. Turn the brightness down. The screen often uses the most.
2. Open Settings › Battery and turn on "Battery saver".
3. In the menu at the top right, open Battery. Power mode should not be "Performance", and "Keep awake" should be off.
4. Open "System Monitor" and close the app that uses the most CPU. Video calls, games and many browser tabs need a
   lot.

**If that does not help:** in Settings › Battery, look at "Holds now, against new". It tells how much an old battery can
still hold. A low number is the battery, not Nizho.

Empty in the morning: a laptop with its lid closed still uses power. If it loses a lot overnight, shut it down for the
night and [report it](#none-of-this-helped-report-a-problem) with the model of the laptop.

**Stop here:** if the battery has swollen, or the case or touchpad is bent upwards, turn the laptop off, do not charge it
and take it to a repair shop.

## It does not wake up after the lid was closed

**Try this first:**

1. Press a key, then press the power button once, briefly. Wait half a minute.
2. Close the lid, wait ten seconds and open it again.
3. Hold the power button until the computer turns off, and turn it on again. What you had not saved is lost.
4. If it happens again, open Settings › General › "Sleep and lid". Under "When laptop lid closed", choose "Turn off
   screen". Lock it yourself with Meta + L before you close it. The laptop then stays on and uses more battery, so keep
   it out of a closed bag.

**If that does not help:** [report it](#none-of-this-helped-report-a-problem) with the model of the laptop. We know of one
laptop whose built-in screen can stay black after sleep.

If Nizho says "Sleep did not work": the laptop stayed on with the lid closed and got warm. Restart it before you put
it in a bag.

## An app does not open, or closes by itself

**Try this first:**

1. Wait half a minute. The first start can take long. Click only once.
2. Restart the computer, and open the app again.
3. Open App Library, go to "Installed & updates" and update the app if you can.
4. Did you change what the app may use? Under Settings › Privacy › "App permissions" choose the app, press "Reset to
   defaults" and open the app again.

**If that does not help:** remove the app in App Library and install it again. Its saved data stays in your home folder.
If only this app has the fault, it may be the app itself: look for another one in App Library.

- **Firefox says "Firefox can't open because …":** the rest of that sentence says what to change.
- **A program for Windows (`.exe`):** Nizho can open some of them with an app named Bottles. Many do not work.
- **A `.deb` or AppImage file:** Nizho does not install these. See [APP-COMPATIBILITY.md](APP-COMPATIBILITY.md).

**Stop here:** do not paste commands from a website to repair an app, above all none that begin with `sudo`.

## Websites do not load, or a page mentions DNS

DNS finds the computer behind the name of a website. Nizho asks for these names encrypted, and some networks block
that.

**Try this first:**

1. Try two other websites. If only one is missing, that website has the fault.
2. Check date and time under Settings › General › "Date and time zone". With a wrong clock, many websites do not load.
3. If you are in a hotel, a café or a train, see [the sign-in page](#the-sign-in-page-of-a-hotel-or-café-does-not-come).
   If you use a VPN, turn it off once. Turn it on again afterwards.
4. Open Settings › Privacy › "Encrypted DNS". It says whether this network blocks it. If it offers "Allow on this
   network only", read what it costs before you press it: this network can then see which sites you look up and can
   change the answers.

**If that does not help:** turn the router off and on, or use your phone's connection for a moment. If websites work
there, the fault is probably in the first network.

To undo step 4: the same page then has a button that begins with "Use" and ends with the name of the network.

**Stop here:** if Firefox warns that a connection is not private or that there is a risk, do not press on to your bank or
your email. Go back and check the clock first.

## The printer does not print

Nobody has printed from Nizho yet, so this part is the least certain. Nizho finds a printer on the Wi-Fi only on a
network you marked as home (Settings › Wi-Fi, "Home network"). This was seen with a pretend printer, not with a real
one. Mark it only if you trust everyone on it.

**Try this first:**

1. Join the printer and the computer with a USB cable, turn the printer on and wait a minute.
2. Open Settings › Devices › "Printers". If the printer is not there, press "Add Printer…" and choose it.
3. Without a cable: find the printer's address on its own small screen, under Network or Wi-Fi. It looks like
   `192.168.1.20`. Press "Add Printer…", choose to enter an address and type `ipp://192.168.1.20/ipp/print` with the
   numbers of your printer.
4. Open the printer in that list and press "Print Test Page".

**If that does not help:** see whether an old document blocks the queue ("Open Print Queue") and remove it. Turn the
printer off and on.

You need the page today: in the app, print to a PDF file, send the file to your phone, and print it from there.

**Stop here:** do not turn off the firewall for this, and do not run an installer from the printer's maker. Those for
Windows do not work here.

## Bluetooth does not connect

Bluetooth has not been tried on a real computer with Nizho yet.

**Try this first:**

1. Charge the device, turn it on and keep it close. Turn Bluetooth off on the phone or computer it was connected to
   before.
2. Open Settings › Bluetooth and turn it on.
3. Put the device in pairing mode. Often you hold its Bluetooth or power button until a light blinks. Press "Search
   again", choose the device and press "Pair".
4. If it was paired before, open it, press "Forget this device" and pair it again.

**If that does not help:** restart the computer. If it says "No Bluetooth adapter found" and you also have Windows, start
Windows, choose Restart there (not Shut down) and pick Nizho.

If you use the same headphones in Windows and in Nizho on one computer, they may have to be paired again after each
change.

No sound although it is connected: choose the device under Settings › Sound, "Sound plays on".

## The disk is full

**You see:** "Little space left on the disk with your files", or an app or an update that says there is no space.

**Try this first:**

1. Open Settings › Overview and look at "Free space". Below 3 GB free, Updates starts no download.
2. Open Files, choose Trash on the left, look through it, and press "Empty Trash". This cannot be undone.
3. Open Files and look at Downloads and Videos. Move large files to a USB drive and open one there before you delete
   it here.
4. In App Library, open "Installed & updates" and remove apps you do not use. Games and Windows programs in Bottles
   are often the largest.

**If that does not help:** the app "Filelight" shows in a picture which folders are large. This command removes parts of
apps that nothing uses any more. It shows a list and asks before it removes anything:

    flatpak uninstall --unused

**Stop here:** do not delete folders whose name begins with a dot, or anything outside your own folder. Do not make
partitions larger or smaller to get space.

## I deleted a file

**Try this first:**

1. Do not empty the Trash. Open Files, choose Trash on the left, right-click the file and choose "Restore to Former
   Location".
2. If it is not there, search in Files for part of its name. It may only have been moved.
3. If you have a backup, plug in the drive and open Settings › Backup › "Get a file back". Choose the backup in the
   list at the top, tick the file, press the Restore button and choose an empty folder. Your files of today are not
   changed.
4. Look where else it can be: your email, your phone, the camera's card, the online storage you use.

A file is not in the Trash if you deleted it with Shift + Delete, if it was on some network drives, or if you deleted
it in Terminal. Backups leave the Trash out.

**Stop here:** going back to an earlier version of Nizho does not bring files back. Without a backup, Nizho has no way to
get back a file that is gone from the Trash. If it is worth money to you, turn the computer off and ask a data
recovery company. Do not expect much, above all if the disk is encrypted.

No backup yet? Settings › Backup, "Choose a drive…". Write down the recovery key it shows. More in
[BACKUP.md](BACKUP.md).

## I want to remove Nizho

**Nizho is next to Windows:** the steps are in [REMOVE-FROM-WINDOWS.md](REMOVE-FROM-WINDOWS.md). You do them in
Windows. They have not been tried on a real computer yet, so go slowly.

1. Copy your files out of Nizho to a USB drive, and open a few of them in Windows.
2. Back up your files in Windows too.
3. Have the BitLocker key of Windows ready, on paper or on your phone.
4. Open the page on your phone and follow it from the top. Let Windows start first before you delete anything.

**Nizho is alone on the computer:** install the other system from its own USB stick. This deletes everything on the
disk, so copy your files first.

**Stop here:** if what you see does not match the page, change nothing. A wrong partition deleted cannot be brought back.

## None of this helped: report a problem

1. Open Settings › General › "Report a problem".
2. Write in the window what happened, what you expected and what you did before. The words of a message help the most.
   Until you close Settings, the window keeps your text.
3. "Include the details about this computer" adds the version of Nizho and of Linux, the model of the computer, the
   services that failed and what Nizho noted about its last update. It does not add your name, the name of the computer
   or a serial number. A failed service is named only if its file is part of the system or of a package added to it.
   Others can carry the name of a stick, an app or a network, so they are only counted. The window shows all of it
   before anything leaves the computer.
4. Press "Open in browser". On the page, choose where you ran Nizho, look at the text again and submit it. If the text
   is too long for this, the window says so: press "Copy text", open the empty form and paste it there. If the
   computer has no internet, press "Copy text" and keep it, or write the report on your phone at
   `github.com/nizho-os/nizho/issues`.

You need an account at GitHub, which costs nothing. Without one there is no way to send a report today.

If somebody asks for a log, open a terminal and use `journalctl -b`: everything since the computer started. Do not use
`--since` for the first minutes. Where the clock of the computer runs in local time, as Windows sets it, `--since` can
leave out almost all of them. Read a log before you paste it: it can hold your name, the name of the computer and of
your Wi-Fi.

What is sent: nothing, until the browser opens. Then GitHub, which belongs to Microsoft, gets the text in the window.
The text is part of the address of that page, so it can stay in the history of your browser.
When you submit it there, everybody can read it. Nizho sends no reports by itself. After a crash, a window of KDE can
offer to send a report too. That one goes to KDE, and only if you choose to.

Do not write or photograph: your PIN, a password, a recovery key, the name of your Wi-Fi, or other people's names. Look
at a photo before you attach it: the lines of text at the start can hold the name of your computer. If you found a hole
that others could misuse, do not write it there: [SECURITY.md](../SECURITY.md) says where.

An answer can take days, and none is promised. If you need the computer today, use the previous version or start
Windows, and look at this again later.
