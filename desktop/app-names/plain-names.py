#!/usr/bin/env python3
"""Give KDE's apps the names people look for: "Files", with "Dolphin" on the line under it.

Run once when the image is built. Name= becomes the plain name and GenericName= the app's own name, which
the search shows as the second line, so typing either one finds the app. The kind of app that
stood there ("File Manager") moves to Keywords= word by word, because Plasma's search wants each typed word to start
a keyword. British English gets the same
names; other translations are left as they are.

Comment= becomes the app's own name too. Plasma hands the launcher's list of all apps the comment, and the other
name only where there is no comment (plasma-workspace, applets/kicker/appentry.cpp), so the list showed "Calculator
which offers many mathematical..." under Calculator. SAYS gives a few more apps the short line of the approved launcher.
Usage: plain-names.py [applications folder]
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

# The line under the name in the launcher's list, for apps that keep their name.
SAYS = {
    "libreoffice-calc": "Spreadsheets",
    "libreoffice-writer": "Letters and reports",
    "org.mozilla.firefox": "Web browser",
    "org.nizho.capsule": "Find and install apps",
}


def parts(text):
    """What stands before the [Desktop Entry] group's lines, those lines, and the groups after it (the actions)."""
    return re.match(r"(.*?^\[Desktop Entry\]\n)(.*?)(^\[.*|\Z)", text, re.S | re.M).groups()


def said(text, say):
    """The desktop file with this comment in its [Desktop Entry] group, for every kind of English
    (LibreOffice has a Comment[en] of its own, which Plasma would show instead)."""
    head, entry, rest = parts(text)
    entry = re.sub(r"^Comment(\[en(_[A-Z]+)?\])?=.*\n?", "", entry, flags=re.M)
    entry, found = re.subn(r"^(Name=.*\n(GenericName=.*\n)?)", lambda m: f"{m[1]}Comment={say}\n", entry, count=1, flags=re.M)
    if not found:
        raise ValueError("no Name= line")
    return head + entry + rest


def renamed(text, name, own):
    """The desktop file with the two names set in its [Desktop Entry] group only (not in its actions)."""
    head, entry, rest = parts(text)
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
    return said(head + entry + rest, own)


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
    lines = 0
    for app, say in SAYS.items():
        file = folder / f"{app}.desktop"
        if file.is_file():
            file.write_text(said(file.read_text(encoding="utf-8"), say), encoding="utf-8")
            lines += 1
    print(f"plain-names: {done} apps renamed, {lines} more with a short line")


if __name__ == "__main__":
    main()
