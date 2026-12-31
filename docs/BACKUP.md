# Backing up your files

Status: first version. The tool was tested on a development computer against restic 0.19.1, and
the Settings page was clicked through in a virtual machine (set up, back up, get a file back). The
Containerfile now installs the tool, restic and the daily timer, but no test of a built image is
recorded, and it has not been tried on a real laptop with a real external drive.

Settings has a Backup page: choose a drive, back up now, and get a file back. The same things work
from a terminal with `nizho-backup`.

## What it does

`nizho-backup` saves the files in your home folder to a folder on a drive you choose, encrypted.
Old copies are kept, so you can get back a file you deleted last week. After each scheduled backup,
`tidy` drops old copies and keeps 7 daily, 4 weekly and 6 monthly ones.

```
nizho-backup setup --to /run/media/you/MyDrive/nizho-backup
nizho-backup open --from /run/media/you/MyDrive/nizho-backup
nizho-backup now
nizho-backup status
nizho-backup list
nizho-backup ls Documents
nizho-backup restore Documents/report.odt --to ~/Restored
nizho-backup tidy
```

`ls` shows what is inside a folder of a saved backup, folders first. Without a folder it shows your home
folder. `--snapshot ID` picks an older backup (the newest is the default) and `--json` prints a list for
programs. `nizho-backup snapshots --json` lists the backups, newest first. The newest is the one this installation
made last, also when the computer's clock was wrong then.

`setup` prints a recovery key once. It also saves the key on this computer, in `~/.config/nizho/backup.key`
(readable only by you). Write it down or keep a copy somewhere other than this computer. The backup does
not contain its own key, so a lost key cannot be found inside it.
`open` goes on with a backup that is already on a drive, for example after a new installation. It asks for its
recovery key, and it only reads there. Setting up never writes over an existing backup; in Settings, choosing a
drive that holds one asks for its key. After that, new backups are added to it, and the copies that
are there stay (see "Whose copies").
A daily timer runs `now` for you after setup, and does nothing when the drive is not connected at that moment.
When you connect the drive later, the backup of that day starts three minutes after that. The same is looked at three minutes after
you sign in, after you unlock the screen and after the computer wakes up. There is one such backup a day, and none when you
already made one that day with Back up now.

You do not have to open the drive. When a backup is due, Nizho opens the drive with the number of the one you chose, makes the
backup and closes the drive again. A drive that you opened yourself stays open, and so does one that a program is still using. The
number is that of the file system and can be copied to another drive (see THREAT-MODEL.md), so before anything is written to it your key has to open the backup in its folder. If it
does not, the drive is closed again and left alone until you connect it again.

Nizho does not open the drive while the screen is locked or another person is using the computer, when the drive has a password of
its own, when opening it needs your password (often a second disk inside the computer), when it is listed in `/etc/fstab`, when two
connected drives have the same number, or after you ejected it, until you connect it again. Open it yourself then, in Files; the
backup starts three minutes later. No window ever asks for a password for this.

Eject the drive as always. A daily backup that is running then stops, and nothing is reported as failed. The first try can still say that
the drive is in use; try again after a few seconds. The backup starts over the next time you connect the drive or open it,
and what the first one left on the drive is removed after it. A backup
that you started yourself with Back up now is not stopped by an eject.

From seven days on, Settings, Backup shows the last backup with a warning sign and its date. There is no notification about it. On battery at 20 % or less the daily run does not start; it runs once the laptop is charging, and Settings > Backup says it is waiting. A backup you start yourself always runs, and one already running is not stopped.
`setup` refuses a backup folder inside your home folder unless you add `--allow-home`. Such a backup leaves itself out.

The backup drive is found again when it has another name, by the number of its file system, if your key opens the backup on it.

## Finding a file in Settings

Get a file back opens a window that shows the files in the backup. Pick the backup from the list at the
top (the newest is chosen, shown as for example Today 14:05). Click a folder to open it, and use Back to
go up. Tick the box beside a file or folder and choose Restore selected, then choose an empty folder for
the older copy. Arrow keys and Enter work in the list. If you do remember the path, Type a path instead
still asks for it as before.

This screen was built and its logic is covered by unit tests, but nobody has looked at it on a screen yet,
so its layout and keyboard behaviour are not visually verified.

## What it does not do

- It does not back up the system. Updates keep the previous system image for that, and going back
  to it does not restore older copies of your files.
- It is not an offsite backup. A backup drive kept next to the computer will not survive a fire or
  a theft that takes both.
- It skips caches, the trash, thumbnails, `node_modules` folders and anything on another mounted
  drive, so it is smaller than a full copy of your home folder.
- A link is saved as a link. If your Documents folder is a link to a folder on another disk, the files there are
  not in the backup.
- It leaves out Podman's containers and images, so also the programs you installed in the developer container or
  in Toolbx. See "Containers".
- Firefox's saved profile, `~/.local/share/nizho/firefox-profile`, is in your home folder and is
  not excluded, so bookmarks, logins, history and extensions are backed up. A backup made while
  Firefox is open can catch its files half written. A private session saves nothing to back up.
- Restoring never overwrites your files. It puts the old copy in a folder you choose, and you copy
  back what you need.
- If you lose the recovery key and this computer, the backup cannot be opened. That is how the
  encryption works.
- Backup progress is not shown while it runs.
- A scheduled backup that fails shows one notification. An unplugged drive is not counted as a failure.
  Tested with a stand-in for restic; the notification has not been seen on a running Nizho.
- There is no button that puts everything back at once. Choose the files and folders you want, several at a time, and an
  empty folder for them.

## Containers

Podman keeps an image and a container's own files in the same place: layers under
`~/.local/share/containers/storage/overlay`. They are large, and some hold files that not even your account may read,
so after each backup Settings said that some files were not saved. The backup now leaves out that folder and the records that
name its layers: `overlay-containers`, `overlay-images`, `overlay-layers` and `db.sql` beside it. Without the layers the
records are of no use, and copied back alone they would list containers that cannot start.

| | |
|---|---|
| Not in the backup | Images, also those you built yourself. Containers, with every program installed and every file written in them outside your home folder and outside a volume. |
| In the backup | Your home folder, also what programs in the developer container or in Toolbx write there: it is the same folder. Volumes, secrets and networks of Podman, as far as your account may read them. |

After a new installation, download or build the images again, make the containers again and install the programs in them
again. For the developer container, the names of the languages and packages you added with `nizho-dev` or `dnf install` are in
`~/.local/state/nizho-dev/state.json`, which is in the backup. Look there before you run `nizho-dev setup` on the new
installation if you copied that file back, because setting up writes a new list. Groups of packages are not in it.

Files in a volume can belong to another user inside the container, as those of a database do. The backup is made without
those your account may not read, and Settings then says "Some files were not saved" and names them. A volume
comes back as a folder, `.local/share/containers/storage/volumes/NAME/_data`, and all files in it belong to you. Putting
such a folder back into Podman has not been tried.

This covers Podman's usual place and its usual `overlay` storage. If you moved the storage to another folder in
`storage.conf`, the layers there are saved like any other file. Copies made before this change keep the layers until
`tidy` removes those copies.

## Databases

Do not rely on a backup for the databases made with `nizho-dev database`. Their data is in Podman volumes under
`~/.local/share/containers`. The backup leaves out Podman's images and containers there, but not the volumes. It skips
files your account may not read, and files copied while a database writes to them may not open again. To keep a copy,
save the database to a file in your home folder while it is running. The next backup includes that file.

```
podman exec nizho-db-postgres pg_dumpall -U postgres > postgres-databases.sql.new && mv postgres-databases.sql.new postgres-databases.sql
podman exec nizho-db-mariadb sh -c 'MYSQL_PWD="$MARIADB_ROOT_PASSWORD" exec mariadb-dump -u root --all-databases' > mariadb-databases.sql.new && mv mariadb-databases.sql.new mariadb-databases.sql
podman exec nizho-db-redis sh -c 'rm -f /tmp/save.rdb; REDISCLI_AUTH="$REDIS_PASSWORD" redis-cli --rdb /tmp/save.rdb >&2 && cat /tmp/save.rdb && rm /tmp/save.rdb' > redis.rdb.new && mv redis.rdb.new redis.rdb
```

A command that fails leaves the last file as it was. The files hold your data unencrypted. The PostgreSQL and MariaDB
files also hold the password hashes of the database's users.

On 29 December 2026 these commands, and reading each file into an empty server, were tried with PostgreSQL 18.6,
MariaDB 12.3.2 and Redis 8.12.2, with a small script in place of `podman exec`. They have not been run with the
containers or on Nizho. Redis read its file as `dump.rdb` only when started with `appendonly no`. With
`appendonly yes`, which `nizho-dev` uses, it started empty.

## When a backup fails

Settings and `nizho-backup status` say why, with one next step, until a backup works again: also after
Settings was closed, and for the daily backup. Told apart are a full, missing or read-only drive, no
permission to write, a key that does not fit or is gone, a backup that is damaged or in use, and one that
was cut off. Anything else is called unknown. `nizho-backup status --detail` prints the exact message.

It is kept in `~/.config/nizho/backup.problem`, readable only by you, because it can name your files. The
daily run writes only the kind of failure to the system log.

When files or folders could not be read, the backup is saved without them. Settings then says "Some files were
not saved", how many, and which ones; `nizho-backup status --detail` lists them too.
The daily run also shows one notification, and another only when other files are left out than in the last 30 days.

When the drive is full, or has less than 100 MB free, the usual tidying runs first and the backup is tried once more. It
follows the same rule as every day, so no more copies go than otherwise. If the drive is too full even for that,
Settings says so.

A file can be brought back from a drive that is full or read-only too. restic then reads without its lock; nothing is
ever written without one.

A file or folder that cannot be brought back, because the backup is damaged or the disk is full, is named, and the rest
is put into the folder you chose, with a list in "Missing files.txt". A file that came back only in part is left out.

After a restore that was cut off, choose the same folder again: what the first try left there is removed if nothing else is in it.

Once a week, after the daily backup, restic looks whether every file that the saved copies need is on the drive and has its
full size. It does not read what they hold, so a file with wrong contents is found only when you bring it back. When something
is missing, Settings says that part of the saved backup could not be read, also when today's backup worked, until a later
look finds it whole. Nothing is tidied until then, and Nizho mends nothing by itself. Someone who knows the command line can
save again what is still on this computer. The second command removes from older copies what is lost:

```sh
export RESTIC_REPOSITORY=FOLDER RESTIC_PASSWORD_FILE=~/.config/nizho/backup.key
restic repair index && nizho-backup now
restic repair snapshots --forget && nizho-backup now
```

A backup that was cut off leaves a lock in the backup folder. The next run on the same installation removes it. Any
other lock is never removed by itself, because another computer may be using the backup at that moment. A running restic
writes its lock anew every 5 minutes. When the same lock is still there after 11 minutes of watching, Settings says that
the other backup did not finish and offers to remove the lock, after asking whether another computer is using the drive.
In a terminal: `nizho-backup unlock`.

## Whose copies

Each installation gives itself a random name when it makes its first backup and saves its copies under it. `tidy` removes
only copies with that name. This version never removes these: copies of another computer in the same folder, copies from before a new
installation, and copies of the first versions of `nizho-backup`, which saved them under the computer's name. In "Get a file
back", copies with another such name are marked "other computer or setup".

They take up room until you remove them. Nizho has no button for that. On the command line:

```sh
restic -r FOLDER -p ~/.config/nizho/backup.key snapshots          # Host "nizho-...": the random name
restic -r FOLDER -p ~/.config/nizho/backup.key forget --prune ID  # removes that copy for good
```

The random name is in `~/.config/nizho/backup.json`, with a short sum of `/etc/machine-id`. Settings that were
carried to another computer get a new name there. A disk that was copied as a whole to a second computer
keeps the name, so give each of the two a backup folder of its own.
The first backup after this change reads every file again once, so it takes longer.

When the clock was set far back and `tidy` would therefore remove the copy just made, it removes nothing that time.

restic reads part of the backup when it adds to it, not all of it. A backup that works does not show that
every older copy can still be read.

## What we checked

The tests make a backup, delete a file, restore it, and check that the restored copy matches. They
also check that the backup folder does not contain your file names or contents in the clear, that a
wrong key is refused, and that a backup folder inside your home folder is refused. They also back up made-up
folders laid out like Podman's, restore them, and check that the layers are not there and that the volumes, secrets
and networks match; Podman itself is not run. A drive that is full, read-only, missing, damaged or has another key
is tried with the real restic, on a small pretend drive (the full and the read-only one only where bubblewrap
runs). So are a drive that goes away in the middle, a backup and a restore that are cut off, a file of the backup that is gone
or damaged, a wrong clock, another time zone, names that are not UTF-8 or hold a line break, and a drive with another name (with a
stand-in for `findmnt`). By hand the backup folder was also on an NTFS partition of a development computer. FAT and exFAT
have not been tried, and neither has a real power cut. The tests run in CI
(`.github/workflows/checks.yml`) and use temporary folders, not a real external drive.
