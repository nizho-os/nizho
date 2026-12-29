# If you forgot your password

**Not tested yet.** Nobody has tried these steps on a Nizho computer. Do not rely on them until this line
is gone. Copy the files you need first if you can.

If another account on this computer is an administrator, use it: Settings, General, "Users and password".

Otherwise you need to be at the computer. If the disk is encrypted you still need the disk password or disk PIN;
these steps do not get around it, and without it the files cannot be opened.

1. Restart. When the start menu appears, leave the first line ("Nizho") chosen and press `e`. If no menu appears, restart
   and press Esc several times as soon as it starts.
2. Find the line that starts with `linux`. At its end, add a space and then `rw init=/bin/bash`.
3. Press Ctrl+X to start. You get a command line without logging in.
4. Type these, one at a time, with your user name in place of `NAME`:

       /usr/sbin/load_policy -i
       passwd NAME
       restorecon -v /etc/shadow
       sync
       /usr/sbin/reboot -f

5. Sign in with the new password. If your desktop opens without asking for one, lock the screen (Meta+L) to try it.

Your saved-password wallet (KWallet) still has the old password. If you do not remember it, what is saved in
the wallet cannot be read, and you have to make a new wallet.

This also means that anyone who can start this computer and edit its boot menu can change a password. Disk
encryption is what stops them reading your files while the computer is off.
