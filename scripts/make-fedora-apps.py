#!/usr/bin/env python3
"""Make App Library's list of Fedora apps: /usr/share/nizho/fedora-apps/apps.json and icons/.

    make-fedora-apps.py packages XML                        the packages to ask dnf about, one a line
    make-fedora-apps.py siblings FILES                      then the packages they need, for a second question
    make-fedora-apps.py make DATA FLATHUB FILES RELEASE OUT the list, without the apps that Flathub has
    make-fedora-apps.py install OUT DEST [MENU]             copies it without the apps of the image: the packages on
                                                            stdin and the entries in MENU (/usr/share/applications)

DATA is Fedora's appstream-data package (the folder with xml/ and icons/), FLATHUB is Flathub's appstream.xml.gz and
FILES is what dnf answered to QUERY below. Only Python's own library is used.

Every app gets a kind. It is a guess from the files of its package and of the parts it needs, not a test of the app:
  container  no sign that it needs more than the container of nizho-dev
  terminal   a terminal. "install" is true only for those nizho-dev starts with this computer's shell (TERMINALS)
  computer   it brings or needs a system service, a polkit or udev rule or the like, which a container can't give it

The names, lines and descriptions are other people's text. They come out as plain text, without control characters,
and must never be shown as markup. An entry or a picture that is not as it should be is left out with a line in the
log. A list that is far too short is refused, because then the data itself is wrong; the image is then built without the
list (system/build/nizho-part) and App Library shows Flathub only.
"""
import gzip
import json
import re
import shutil
import sys
import xml.etree.ElementTree as ET
import zlib
from pathlib import Path

QUERY = r"P %{name} %{sourcerpm}\n%{files}\n==requires\n%{requires}\n"
FORMAT = 1
# Must be the same as in system/nizho-dev, which starts them with this computer's shell (scripts/test-fedora-apps.py checks it).
TERMINALS = frozenset({"alacritty", "kitty"})

# Fewer than this and the data is wrong. On 30 December 2026: 1180, 3430, 550, and 526 without the packages of the image.
MIN_FEDORA, MIN_FLATHUB, MIN_LEFT, MIN_INSTALLED = 800, 2000, 300, 200
MIN_IMAGE_PACKAGES = 1000
MAX_NO_ICON = 0.25  # of the apps; it was 0.06
MAX_ICON, MAX_ICONS, MAX_JSON = 200_000, 8_000_000, 2_000_000
MAX_XML = 400_000_000

APP_TYPES = frozenset({"desktop", "desktop-application"})
FLATHUB_TYPES = APP_TYPES | {"console-application", "web-application", "webapp"}
LANG = "{http://www.w3.org/XML/1998/namespace}lang"

ID = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.+-]*\Z")
PACKAGE = re.compile(r"[A-Za-z0-9][A-Za-z0-9._+-]*\Z")
PNG = re.compile(r"[A-Za-z0-9_][A-Za-z0-9_.+-]*\.png\Z")
MENU_ENTRY = re.compile(r"/usr/share/applications/([A-Za-z0-9][A-Za-z0-9._+-]*)\.desktop\Z")
# Control characters, marks that nobody sees, and those that turn the direction of the text around them.
NOT_TEXT = re.compile("[\x00-\x08\x0b-\x1f\x7f-\x9f\u061c\u200b\u200e\u200f\u202a-\u202e\u2060-\u206f\ufeff\ufff9-\ufffb\U000e0000-\U000e007f]")

# Files that only work in the system itself.
SYSTEM_FILE = re.compile(
    r"/usr/lib/systemd/system/|/usr/share/polkit-1/|(/usr/lib|/etc)/udev/|(/usr/share|/etc)/dbus-1/system|/etc/sudoers"
    r"|(/etc|/usr/lib)/pam\.d/|/usr/lib(64)?/security/|(/usr/lib|/etc)/(sysctl|modprobe|modules-load|binfmt|sysusers)\.d/"
    r"|/usr/lib/modules/|/usr/share/(x|wayland-)sessions/|(/usr/lib|/etc)/firewalld/|/etc/X11/xorg\.conf\.d/")
# Parts of the system: an app that needs one of them works on the computer itself.
SYSTEM_PART = re.compile(
    r"(udisks2|firewalld|polkit|PolicyKit-authentication-agent|PackageKit|dnf5daemon-server|firejail|accountsservice"
    r"|gnome-shell|xfce4-panel|compiz|python3-libreport|.*-udev-rules)\Z|(libkpmcore|libpackagekit-glib2|libnma?|libmm-glib)\.so")


class Wrong(Exception):
    """The data is not what it should be: this program ends with this line."""


def note(text):
    print(f"make-fedora-apps: {text}", file=sys.stderr)


def components(path):
    """The components of an AppStream file, one at a time. The file may be gzipped."""
    try:
        with open(path, "rb") as raw:
            packed = raw.read(2) == b"\x1f\x8b"
        with (gzip.open if packed else open)(path, "rb") as f:
            seen, root = 0, None
            parser = ET.XMLPullParser(("start", "end"))
            while chunk := f.read(1 << 20):
                seen += len(chunk)
                if seen > MAX_XML:
                    raise Wrong(f"{path}: more than {MAX_XML} bytes")
                parser.feed(chunk)
                for event, element in parser.read_events():
                    if root is None:
                        root = element
                    if event == "end" and element.tag == "component":
                        yield element
                        root.clear()
            parser.close()
    except (OSError, EOFError, zlib.error, ET.ParseError) as error:
        raise Wrong(f"{path} can't be read: {error}") from None


def plain(text, most):
    """One line of plain text, of at most `most` characters."""
    text = " ".join(NOT_TEXT.sub("", text or "").split())
    return text if len(text) <= most else text[:most].rsplit(" ", 1)[0] + "\u2026"


def own(component, tag):
    """The untranslated text of a direct child."""
    return next((e.text or "" for e in component.findall(tag) if LANG not in e.attrib), "")


def key(text):
    return " ".join((text or "").split()).casefold().removesuffix(".desktop")


def provided(component):
    return {key(e.text) for e in component.findall("provides/id")} - {""}


def description(component):
    """[["p" or "li", text], ...]. Some entries write their list as lines that start with a dash, inside a paragraph."""
    out = []
    for about in component.findall("description"):
        if LANG in about.attrib:
            continue
        for e in about.iter():
            if e.tag not in ("p", "li") or LANG in e.attrib:
                continue
            for part in re.split(r"\n\s*\n|\n\s*(?=[-*\u2022]\s)", "".join(e.itertext())):
                text = plain(part, 1500)
                listed = re.match(r"[-*\u2022] (.+)", text)
                if listed or text:
                    out.append(["li" if listed or e.tag == "li" else "p", listed[1] if listed else text])
    return out[:40]


def read_fedora(path):
    """{app id: entry}. Entries that can't be used are left out."""
    found, count = {}, 0
    for c in components(path):
        if c.get("type") not in APP_TYPES:
            continue
        count += 1
        ident = " ".join(own(c, "id").split()).removesuffix(".desktop")
        name, package = plain(own(c, "name"), 100), own(c, "pkgname").strip()
        if not ID.match(ident) or not PACKAGE.match(package) or not name:
            note(f"left out, its id, package or name can't be used: {ident[:80]!r} {package[:80]!r}")
            continue
        found.setdefault(ident, {
            "id": ident, "name": name, "summary": plain(own(c, "summary"), 300), "package": package,
            "license": plain(own(c, "project_license"), 200),
            "categories": [plain(e.text, 60) for e in c.findall("categories/category") if e.text],
            "keywords": [plain(e.text, 60).lower() for e in c.findall("keywords/keyword") if LANG not in e.attrib and e.text],
            "description": description(c),
            "_provides": provided(c),
            "_menu": [key_ for e in c.findall("launchable")
                      if e.get("type") == "desktop-id" and (key_ := (e.text or "").strip().removesuffix(".desktop"))],
            "_icons": [(e.text or "").strip() for e in c.findall("icon") if e.get("type") == "cached"],
        })
    if count < MIN_FEDORA:
        raise Wrong(f"{path} has only {count} apps, at least {MIN_FEDORA} were expected")
    return found


def read_flathub(path):
    """What Flathub has: (ids, names, other ids its apps go by)."""
    ids, names, also, count = set(), set(), set(), 0
    for c in components(path):
        if c.get("type") not in FLATHUB_TYPES:
            continue
        count += 1
        ids.add(key(own(c, "id")))
        names.add(key(own(c, "name")))
        also |= provided(c)
    if count < MIN_FLATHUB:
        raise Wrong(f"{path} has only {count} apps, at least {MIN_FLATHUB} were expected")
    return ids, names, also


def on_flathub(app, flathub):
    ids, names, also = flathub
    me, name = key(app["id"]), key(app["name"])
    return me in ids or me in also or name in names or bool((app["_provides"] | set(map(key, app["_menu"]))) & ids)


def read_files(path):
    """{package: {"source", "files", "requires"}} from dnf's answers to QUERY. Of the files only those that say something."""
    found, current, part = {}, None, ""
    with open(path, errors="replace") as lines:
        for line in lines:
            line = line.rstrip("\n")
            if line.startswith("P ") and len(line.split()) == 3:
                _, name, source = line.split()
                current, part = found.setdefault(name, {"source": source, "files": set(), "requires": set()}), "files"
            elif line == "==requires":
                part = "requires"
            elif line and current is not None and part == "requires":
                current[part].add(line.split()[0])
            elif current is not None and (SYSTEM_FILE.match(line) or MENU_ENTRY.match(line)):
                current[part].add(line)
    return found


def needed(info):
    """The packages it names as needed, without "(x86-64)". Libraries and paths are not packages."""
    names = {r.removesuffix("(x86-64)") for r in info["requires"]}
    return {n for n in names if PACKAGE.match(n)}


def kind_of(app, packages):
    if "TerminalEmulator" in app["categories"]:
        return "terminal"
    # The package, and the ones it needs that are built from the same source.
    family, todo = {}, [app["package"]]
    while todo:
        name = todo.pop()
        if name in family or name not in packages or packages[name]["source"] != packages[app["package"]]["source"]:
            continue
        family[name] = packages[name]
        todo.extend(needed(packages[name]))
    if "PackageManager" in app["categories"] or any(SYSTEM_PART.match(r) for i in family.values() for r in i["requires"] | needed(i)):
        return "computer"
    return "computer" if any(SYSTEM_FILE.match(f) for i in family.values() for f in i["files"]) else "container"


def menu_entry(app, packages):
    """The app's entry in the menu that its package brings, or None."""
    entries = sorted({m[1] for f in packages[app["package"]]["files"] if (m := MENU_ENTRY.match(f))})
    for wanted in [*app["_menu"], app["id"]]:
        if wanted in entries:
            return wanted
    return entries[0] if len(entries) == 1 else None


def good_png(data):
    """Whether these bytes are one whole PNG picture of 48 to 256 pixels a side."""
    if len(data) > MAX_ICON or data[:8] != b"\x89PNG\r\n\x1a\n":
        return False
    at, pixels = 8, b""
    while at + 12 <= len(data):
        size, tag = int.from_bytes(data[at:at + 4]), data[at + 4:at + 8]
        body = data[at + 8:at + 8 + size]
        if len(body) != size or int.from_bytes(data[at + 8 + size:at + 12 + size]) != zlib.crc32(tag + body):
            return False
        if at == 8 and (tag != b"IHDR" or size != 13 or not all(48 <= int.from_bytes(body[i:i + 4]) <= 256 for i in (0, 4))):
            return False
        if tag == b"IDAT":
            pixels += body
        at += 12 + size
        if tag == b"IEND":
            try:
                unpack = zlib.decompressobj()
                unpack.decompress(pixels, 4_000_000)
                return unpack.eof
            except zlib.error:
                return False
    return False


def take_icon(app, folder, out):
    """Copy the app's picture (128 pixels, else 64) and return its name, or None."""
    for name in dict.fromkeys(app["_icons"]):
        for size in ("128x128", "64x64"):
            file = folder / size / name
            if not PNG.match(name) or file.is_symlink() or not file.is_file():
                continue
            data = file.read_bytes()
            if good_png(data):
                (out / name).write_bytes(data)
                return name
            note(f"{app['id']}: the picture {size}/{name} is broken")
    return None


def write(out, release, apps):
    """apps.json. A list over the limit is refused: the image is downloaded by everybody."""
    apps.sort(key=lambda a: (a["name"].casefold(), a["id"]))
    text = json.dumps({"format": FORMAT, "release": release, "apps": apps}, ensure_ascii=False, indent=0, sort_keys=True) + "\n"
    icons = sum(f.stat().st_size for f in (out / "icons").iterdir())
    if len(text.encode()) > MAX_JSON or icons > MAX_ICONS:
        raise Wrong(f"too big: {len(text.encode())} bytes of text, {icons} bytes of pictures")
    (out / "apps.json").write_text(text)
    kinds = {k: sum(a["kind"] == k for a in apps) for k in ("container", "terminal", "computer")}
    note(f"{len(apps)} apps {kinds}, {sum(a['icon'] is None for a in apps)} without a picture, "
         f"{len(text.encode())} bytes of text, {icons} bytes of pictures")


def make(data, flathub, files, release, out):
    data, out = Path(data), Path(out)
    xml = next((p for p in (data / "xml/fedora.xml.gz", data / "xml/fedora.xml") if p.is_file()), None)
    if xml is None:
        raise Wrong(f"there is no xml/fedora.xml.gz in {data}")
    if not re.fullmatch(r"[0-9]+", release):
        raise Wrong(f"{release!r} is not a Fedora release")
    fedora, theirs, packages = read_fedora(xml), read_flathub(flathub), read_files(files)
    (out / "icons").mkdir(parents=True)
    apps, seen, gone, no_menu = [], set(), 0, 0
    for app in fedora.values():
        if on_flathub(app, theirs):
            continue
        if app["package"] not in packages:
            gone += 1  # it was taken out of Fedora after the list was made
            continue
        entry = menu_entry(app, packages)
        if entry is None:
            no_menu += 1
            continue
        if (app["package"], key(app["name"])) in seen:
            continue  # the same app a second time
        seen.add((app["package"], key(app["name"])))
        app["menu"] = entry
        app["kind"] = kind_of(app, packages)
        app["install"] = app["kind"] == "container" or app["package"] in TERMINALS
        app["icon"] = take_icon(app, data / "icons/fedora", out / "icons")
        apps.append({k: v for k, v in app.items() if not k.startswith("_")})
    note(f"Fedora lists {len(fedora)} apps; {gone} are no longer in Fedora, {no_menu} have no menu entry")
    if len(apps) < MIN_LEFT:
        raise Wrong(f"only {len(apps)} apps are left, at least {MIN_LEFT} were expected")
    if sum(a["icon"] is None for a in apps) > len(apps) * MAX_NO_ICON:
        raise Wrong("too many apps have no picture")
    write(out, release, apps)


def install(source, dest, installed, menu=Path("/usr/share/applications")):
    """Copy the list without what the image has already: its packages (`installed`) and its menu entries."""
    source, dest = Path(source), Path(dest)
    if len(installed) < MIN_IMAGE_PACKAGES:
        raise Wrong(f"rpm named only {len(installed)} packages of the image")
    data = json.loads((source / "apps.json").read_text())
    apps = [a for a in data["apps"] if a["package"] not in installed and not (menu / f"{a['menu']}.desktop").exists()]
    if len(apps) < MIN_INSTALLED:
        raise Wrong(f"only {len(apps)} apps are left, at least {MIN_INSTALLED} were expected")
    (dest / "icons").mkdir(parents=True)
    for name in sorted({a["icon"] for a in apps if a["icon"]}):
        shutil.copyfile(source / "icons" / name, dest / "icons" / name)
    write(dest, data["release"], apps)


def main(argv):
    try:
        match argv:
            case ["packages", xml]:
                print("\n".join(sorted({a["package"] for a in read_fedora(xml).values()})))
            case ["siblings", files]:
                packages = read_files(files)
                print("\n".join(sorted(set().union(*map(needed, packages.values())) - set(packages))))
            case ["make", data, flathub, files, release, out]:
                make(data, flathub, files, release, out)
            case ["install", source, dest, *menu] if len(menu) < 2:
                install(source, dest, set(sys.stdin.read().split()), *map(Path, menu))
            case _:
                print(__doc__.split("\n\n")[1], file=sys.stderr)
                return 2
    except Wrong as error:
        print(f"make-fedora-apps: error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
