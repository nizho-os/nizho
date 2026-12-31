# nizho-import

`nizho-import` brings personal files into your home folder from a drive you plugged in or an old disk you mounted. It only reads the source.

## Commands

    nizho-import scan SOURCE
    nizho-import files SOURCE --dry-run
    nizho-import files SOURCE
    nizho-import bookmarks SOURCE [--to FILE] [--dry-run]

SOURCE can be:

- A Windows drive. It has Users/NAME with Documents, Pictures, Music, Videos, Desktop and Downloads. Each is copied to the same folder in your home. The Public and Default users are left out.
  The same folders inside a OneDrive folder (Users/NAME/OneDrive, or "OneDrive - Company") are copied too, because Windows 10 and 11 move Documents, Desktop and Pictures there when OneDrive backup is on. If a folder exists in both places, both are read into the one folder in your home, by the rules below. Everything else inside OneDrive is copied to ~/Imported/OneDrive (or ~/Imported/"OneDrive - Company"): your own folders, loose files, and folders with a translated name (for example OneDrive/Dokumente), because Windows gives the folders inside OneDrive names in its own language and this tool knows only the English ones.
- A macOS home folder or a Time Machine style folder. It has Documents, Pictures, Movies, Music and Desktop. Movies goes to Videos.
- Any other folder. It is copied to ~/Imported/FOLDERNAME.

The tool says which one it detected, and which folder goes where.

## OneDrive files that are only online

OneDrive can keep a file only online and leave a placeholder on the drive. Its content is not on the drive, so it cannot be read from Linux. Such a file is not copied, never as an empty file. It is listed by name with the reason "only online: its content is not on this drive", and the exit code is 2. To get these files, open Windows and set the folder to "Always keep on this device", or download them from OneDrive later.

How a placeholder is recognised: Windows marked the file as offline (the `system.ntfs_attrib` value the NTFS driver gives), or the file is inside a OneDrive folder, takes no space on the drive and reads as zero bytes only. With the ntfs-3g driver such files appear as links named "unsupported reparse tag"; these are listed as files that cannot be read from here. None of this has been tested with a real OneDrive folder on a real NTFS drive; the tests build the same shapes in temporary folders.

## What is left out is named

After `files`, the tool lists by name:

- every file that could not be copied, with the reason;
- everything left out on purpose: browser data, password files and key folders, special files, links, system junk;
- the other folders and files next to the copied folders, in each Windows or macOS home, in Users and at the top of the drive, which it does not look at. Windows system folders at the top of the drive (Windows, Program Files and so on) are not listed, nor are the NTUSER files and the empty accounts Windows makes (Default). Folders come first in this list, because it is cut on screen.

If a folder in your home is a link to the drive you copy from (for example ~/Documents, on a computer that starts both systems), nothing is written there and its files are listed as not copied: they are only on that drive.

On screen each list shows at most 10 names. If a list is cut, the full lists are saved to `~/Not copied by nizho-import.txt` (a file that exists is not replaced; the next one is ` (2)`). `--dry-run` prints the lists in full and writes no file. `scan` prints the cut lists.

The last lines say whether every file in the copied folders is now in your home folder. "Every file in the folders above was copied or was already there" is printed only when there were files and nothing in those folders failed or was left out (system junk is said in the same line). Otherwise the tool says how many items were left out. Before these lines the tool waits until the copied files are written to the disk.

## Bookmarks

    nizho-import bookmarks SOURCE
    nizho-import bookmarks SOURCE --dry-run
    nizho-import bookmarks SOURCE --to ~/Downloads/my-bookmarks.html

This reads bookmark files and writes one standard bookmarks HTML file. Every browser can import that format. The default place is `~/Downloads/Bookmarks from NAME.html`, because the sandboxed Firefox can read only that folder, where NAME is the browser found (for example Chrome, or "Chrome and Firefox"). A file that already exists is never replaced. The new file gets ` (2)`, ` (3)` and so on. `--dry-run` reads and reports but writes nothing.

SOURCE can be a mounted Windows drive, a macOS home folder, an old home folder, or a browser profile folder.

What is read, and only that:

- Chrome, Chromium, Edge, Brave, Vivaldi and Opera: the JSON file named `Bookmarks` in each profile folder (Default, Profile 1 and so on).
- Firefox: the bookmarks tables in `places.sqlite`.
- Safari: `Library/Safari/Bookmarks.plist`. Reading List and History are skipped.

Windows, macOS and Linux profile locations are checked. The tool prints which files it found.

The output has one top level folder per browser, so nothing is mixed. If a browser has several profiles, each profile gets its own folder inside. Folder order, names, addresses and added dates are kept. Safari does not store dates, so Safari bookmarks have none.

Left out and counted in the summary: addresses that start with `javascript:` or `data:`, entries with no address, Firefox `place:` shortcuts and tags, and the same address twice in one folder. Titles longer than 500 characters are cut, and control characters are removed.

The file is only written. The tool does not import it into any browser. To import it into Firefox: Menu, then Bookmarks, then Manage bookmarks, then Import and Backup, then Import Bookmarks from HTML, and pick the file. The sandboxed Firefox sees only your Downloads folder, its own folder and files you have picked in its file dialog, so you can pick the file from anywhere, or write it to Downloads with `--to ~/Downloads`. Nizho's Firefox keeps its profile in `~/.local/share/nizho/firefox-profile`, so imported bookmarks stay after Firefox closes. A private session (`firefox --private-session`) saves nothing, bookmarks included. `nizho-backup` backs up that profile folder with the rest of your home folder.

How the source is protected:

- Firefox databases are opened read only and immutable. If the database has a write-ahead log (`-wal` file), the database and the log are copied to a temporary folder and the copy is read, because an immutable open would miss the newest bookmarks. The copy is deleted afterwards.
- Files that are symlinks pointing outside the source are not followed.
- A source inside your home folder is refused, as with `files`.
- The output file may not be placed inside the source.
- A bookmarks file that is damaged or cannot be read is reported with a plain message and the rest is still written.

Exit codes: 0 if all found files were read and the file was written, 2 if some bookmark files could not be read, 1 if nothing was found, nothing could be read, or the file could not be written.

Not imported, on purpose: saved passwords, cookies, history, autofill, sessions and whole browser profiles. Windows encrypts Chrome and Edge passwords with your Windows login (DPAPI), and macOS keeps them in the Keychain, so they cannot be read from a drive. Copying a whole profile would also carry tracking data. Export the passwords in the old browser before you erase the old drive.

`nizho-import scan` lists the browsers whose bookmarks can be exported and says that passwords and other browser data are not imported.

## Rules

- The source is never written, renamed, deleted or changed.
- Nothing in your home folder is overwritten. If a name exists with different content, both are kept. The new file is named `name (imported).ext`, then `name (imported 2).ext`, and so on.
- If the content is identical (same size, same SHA-256) the file is skipped and counted as already there.
- Skipped on purpose and named: desktop.ini, Thumbs.db, .DS_Store, $RECYCLE.BIN, System Volume Information, .Trashes, .Spotlight-V100, .fseventsd, .TemporaryItems, ._* files, *.tmp files, and symlinks. A folder counts as junk only by its exact name ($RECYCLE.BIN and so on), never for ending in .tmp. Symlinks are not followed. The count and the names are shown.
- A source that is your home folder, inside it, or contains it is refused.
- A file that cannot be read is skipped. Each one is listed at the end with a reason (at most 10 on screen, all in the file).
- If the disk fills up while copying, the tool stops, names every file that was not copied, and can be run again: files already copied are skipped.
- If the window is closed or the tool is stopped, the file being written is removed. After a power cut a hidden file named .nizho-import-... can stay behind; it can be deleted.
- If two files on the source are identical and the first cannot be copied, the second is copied instead.
- If a second run of the tool copies the same file at the same moment, the file is counted as already there.
- Free space is checked before copying. If there is not enough, nothing is copied.
- Modification times are kept on copied files.

Exit codes: 0 if no file failed, 2 if some files could not be copied (an error, or a file that is only online), 1 for a fatal error. Files left out on purpose (junk, symlinks, password files) do not change the exit code, but they are named and the last lines say that not everything was copied.

## What it does not do

- It does not move apps or licences.
- It does not copy browser profiles, saved passwords, cookies or keychains. Files named like password databases (.kdbx, .keychain) and folders such as AppData, .mozilla, .ssh and .gnupg are left out, and each one is named in the list. A folder called Library is left out only at the top of a plain folder that is copied whole (the macOS settings folder); deeper down, for example Documents/Library, it is copied like any folder. The `bookmarks` command below handles bookmarks only.
- It does not read Outlook or Mail data.
- It does not unlock encrypted drives. Unlock and mount the drive first.
- It does not delete anything after copying.

## What was tested

Tests are in import/test_nizho_import.py. They use real temp folders and files, with HOME set to a temp folder. They run in CI (`.github/workflows/checks.yml`). The Containerfile installs the tool as `/usr/bin/nizho-import`, but no test of a built image is recorded.

    cd import && python3 -I test_nizho_import.py -W error::ResourceWarning

Covered: Windows layout, macOS layout (home and Users/NAME), plain folder, scan output, rename sequence up to `(imported 3)`, identical skip, re-run gives no new copies, same size but different content, two Windows users with the same file name, junk and symlink and password file skipping, dry run changes nothing, modification times, refusal of a source inside home or equal to it or a symlink into it or containing it, source tree identical before and after (bytes, mtimes, modes, file list) including with a read-only source folder, an unreadable file and folder (chmod 000, skipped when running as root), a name too long for the filesystem, a FIFO that is not opened. OneDrive: folders inside OneDrive and "OneDrive - Company", the same folder in both places, a file with no content on the drive (a sparse file in a temporary folder), a link shaped like the ones ntfs-3g makes, a Library folder inside Documents, a home folder that is a link to the source, names of what was left out, the cut list and the saved file, the last lines in each case, a file name with a line break, the source going away during the copy, the tool stopped in the middle of a file and started again.

Some tests inject a fault because it cannot be created for real: a file marked offline by Windows (a patched attribute), the disk filling up after two files, a file that fails while an identical one exists, a second run that is first with a file, and these two: the free space check (a patched free space value) and a read error halfway through a file (EIO).

Bookmarks tests use temporary files shaped like each browser's real files, not real browser profiles. Covered: Chrome style JSON with nested folders, unicode names, an empty folder, bad entries and script addresses; the Chrome time conversion with a known value; a Firefox style places.sqlite built with the sqlite3 module, including a locked database and one with a write-ahead log; Safari plists in XML and binary form; HTML escaping and a round trip through an HTML parser; no overwrite of an existing output file; the source tree unchanged (file list, bytes, mtimes); a source inside home refused; damaged files giving plain errors; a failed write.

Not tested for bookmarks: a real Windows or macOS drive, real browser profiles, current versions of each browser (the file formats are written from their documented shape), and importing the result into a real Firefox.

Not tested: a real NTFS or exFAT drive, a real Time Machine backup (Backups.backupdb layout is not handled), a real disk with bad sectors, a full destination disk during a copy, large amounts of data, Windows junctions, a real OneDrive folder with real placeholder files (with the ntfs3 or the ntfs-3g driver), and running on real hardware.
