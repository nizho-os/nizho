# If an update does not arrive

Status on 2026-12-28. The public image from commit `f6cf4b3`, published on 28 December 2026 in the evening, has the
repair. The images before it (commits `190a4a3` and `59acd7b`) do not. The update that brings the repair can still be
lost in the old way. Then follow way 1 below.

**What you see:** Updates showed a downloaded update as "ready" and you restarted, but the computer started the version
it had before, and next to "Downloaded update" it says "None". Your files are not affected.

"Downloaded update: None" on its own is normal. It is also what Updates shows when there is nothing new.

Two versions can show the same "Installed version", and "Check for updates" can say "No changes" although the downloaded
version is not the one running. Step 4 below gives a clear answer.

## 1. Do it again, straight after a start

1. Restart the computer and sign in.
2. Open Updates straight away and press "Download update". Type your password in the window that opens.
3. When it has finished, press "Restart now" in Updates.
4. Open Updates again and press "Download update" once more. "No update available" means that the new version is
   running. "Queued for next boot" means that the update was lost and is ready again now: press "Restart now".

What matters is that the update is ready soon after the start. In our tests about one minute worked and more than four
minutes did not. If the download took longer than that, the update can be lost once more. Then do the four steps again:
in our test what had been downloaded was still there, so the second time was much quicker.

## 2. If the update is lost again

Open a terminal and type:

```
systemctl is-active boot.automount
```

If it answers `inactive`, this is a different fault. Please
[report it](https://github.com/nizho-os/nizho/issues) and leave out the rest.

If it answers `active`, type these two lines:

```
sudo mkdir -p /etc/systemd/system-generators
sudo ln -sf /dev/null /etc/systemd/system-generators/systemd-gpt-auto-generator
```

Restart, open Updates, press "Download update", and restart once more. This time there is no hurry.

These lines do what the repaired version does by itself, so they can stay. They also mean that swap, home, var and srv
partitions of another Linux on the disk are used only when `/etc/fstab` names them. To undo them, type
`sudo rm /etc/systemd/system-generators/systemd-gpt-auto-generator` and restart.

## Why it happens

A few minutes after the start, the system closes the start partition by itself to protect it. On these versions the
step that finishes an update at the restart then cannot open it again
([bootc #2402](https://github.com/bootc-dev/bootc/issues/2402)).

## What was tested

Both ways worked on 2026-12-28 in a virtual machine with the public stick image (commit `190a4a3`; the second way was
tried once). There, an update that was ready 271 to 296 seconds after the start was lost 4 times out of 4, and one that
was ready within 60 to 78 seconds arrived 7 times out of 7.

The same evening the same image took the real update that brings the repair. The download took almost four minutes, and
the update was lost at the restart. Done again straight after the start it was ready after about one minute, and it
arrived. After that the closing was switched off.

Not tested: a real computer, and pressing the buttons in the Updates window (the command behind "Download update" was
run by hand). The answers in step 4 were seen in that machine.

On a test system with an encrypted disk, the automatic closing was not set up at all, so this fault should not appear
there. Updates on a computer set up with the Nizho installer were not tried.
