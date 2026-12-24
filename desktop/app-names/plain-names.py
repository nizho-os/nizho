#!/usr/bin/env python3
"""Give KDE's apps the names people look for: "Files", with "Dolphin" on the line under it.

Run once when the image is built. Name= becomes the plain name and GenericName= the app's own name, which
the launcher and the search show as the second line, so typing either one finds the app. The kind of app that
stood there ("File Manager") moves to Keywords= word by word, because Plasma's search wants each typed word to start
a keyword. British English gets the same
names; other translations are left as they are. Usage: plain-names.py [applications folder]
"""
import pathlib
import re
import sys

NAMES = {
    "org.kde.ark": ("Archives", "Ark"),
    "org.kde.dolphin": ("Files", "Dolphin"),
    "org.kde.dragonplayer": ("Videos", "Dragon Player"),
    "org.kde.elisa": ("Music", "Elisa"),
    "org.kde.gwenview": ("Gallery", "Gwenview"),
    "org.kde.kaddressbook": ("Contacts", "KAddressBook"),
    "org.kde.kcalc": ("Calculator", "KCalc"),
    "org.kde.kmail2": ("Mail", "KMail"),
    "org.kde.konsole": ("Terminal", "Konsole"),
    "org.kde.korganizer": ("Calendar", "KOrganizer"),
    "org.kde.kwrite": ("Text Editor", "KWrite"),
    "org.kde.okular": ("Documents", "Okular"),
    "org.kde.spectacle": ("Screenshot", "Spectacle"),
}


def renamed(text, name, own):
    """The desktop file with the two names set in its [Desktop Entry] group only (not in its actions)."""
    head, entry, rest = re.match(r"(.*?^\[Desktop Entry\]\n)(.*?)(^\[.*|\Z)", text, re.S | re.M).groups()
    kind = re.search(r"^GenericName=(.*)$", entry, re.M)
    if kind and kind[1] not in ("", own):
        kinds = kind[1].replace(" ", ";")
        entry, has = re.subn(r"^(Keywords=.*?);?$", lambda m: f"{m[1]};{kinds};", entry, count=1, flags=re.M)
        if not has:
            entry = f"Keywords={kinds};\n" + entry
    entry = re.sub(r"^(GenericName|(Generic)?Name\[en_GB\])=.*\n?", "", entry, flags=re.M)
    entry, found = re.subn(r"^Name=.*$", f"Name={name}\nGenericName={own}", entry, count=1, flags=re.M)
    if not found:
        raise ValueError("no Name= line")
    return head + entry + rest


def main():
    folder = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else "/usr/share/applications")
    done = 0
    for app, (name, own) in NAMES.items():
        file = folder / f"{app}.desktop"
        if file.is_file():
            file.write_text(renamed(file.read_text(encoding="utf-8"), name, own), encoding="utf-8")
            done += 1
    # The file manager, terminal and calculator are always in the image: none found means the folder is wrong.
    if done < 3:
        sys.exit(f"plain-names: only {done} of the apps found in {folder}")
    print(f"plain-names: {done} apps renamed")


if __name__ == "__main__":
    main()
