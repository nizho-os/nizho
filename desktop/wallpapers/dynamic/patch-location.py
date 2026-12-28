#!/usr/bin/env python3
"""Three changes to the dynamic wallpaper plugin: no location service while automatic location is off,
no fade from black when it shows its first picture, and Emerald Waves.

    patch-location.py UI_DIR MAIN_XML      (the plugin's contents/ui folder and contents/config/main.xml)

plasma-wallpapers-dynamic 5.0.1 always creates a QtPositioning PositionSource and only switches it
on and off with `active`. Creating one at all starts GeoClue, which then resolves its location
server (api.beacondb.net) even though no position is asked for. Measured in an ArkaOS VM (same Fedora Plasma and plugin build): every
login with this wallpaper started GeoClue; with a plain image wallpaper it did not.

This wraps each PositionSource in a Loader that only exists while automatic location is on, and
reads the position through it.

At start the plugin's fill mode is set before it knows which picture to show, and that made it put up
an empty picture first. The real one then faded in over it from black, at every sign-in (seen in a
hidden Plasma 6.7 session, 23 December). Now nothing is put up until there is a picture, and the first
one appears at once; later changes still blend.

Emerald Waves, the wallpaper of the dark look, is named "<the Ribbon's file>#emerald" in the settings: the plugin then
opens emerald-waves.avif beside it, and an older version of the system shows the Ribbon.

MAIN_XML is where automatic location is on by default; here it is turned off.

Each change must match exactly once, or nothing is written and this fails. The image is then built without
the plugin (moving-wallpaper in system/build/): unpatched, it would start the location service.
"""
import os
import re
import sys
import xml.etree.ElementTree as ET

UI, XML = sys.argv[1:3]

PATCHES = {
    "main.qml": [
        (
            "    PositionSource {\n"
            "        id: automaticLocationProvider\n"
            "        active: wallpaper.configuration.AutoDetectLocation\n"
            "    }\n",
            "    // Nizho: the PositionSource only exists while automatic location is on; creating one\n"
            "    // at all starts the location service.\n"
            "    Loader {\n"
            "        id: automaticLocationProvider\n"
            "        active: wallpaper.configuration.AutoDetectLocation\n"
            "        sourceComponent: PositionSource { active: true }\n"
            "    }\n",
        ),
        (
            "                return automaticLocationProvider.position.coordinate;\n",
            "                return automaticLocationProvider.item ? automaticLocationProvider.item.position.coordinate\n"
            "                                                      : manualLocationProvider.coordinate;\n",
        ),
        (
            "        source: wallpaper.configuration.Image\n",
            "        // Nizho: \"#emerald\" after the Ribbon's file is Emerald Waves, the file beside it (nizho-wallpaper).\n"
            "        source: String(wallpaper.configuration.Image).replace(/[^\\/]*#emerald$/, \"emerald-waves.avif\")\n",
        ),
    ],
    "config.qml": [
        (
            "    PositionSource {\n"
            "        id: automaticLocationProvider\n"
            "        active: autoDetectLocationCheckBox.checked\n"
            "    }\n",
            "    // Nizho: only exists while the automatic location box is ticked (see main.qml).\n"
            "    Loader {\n"
            "        id: automaticLocationProvider\n"
            "        active: autoDetectLocationCheckBox.checked\n"
            "        sourceComponent: PositionSource { active: true }\n"
            "    }\n",
        ),
        (
            "            value: automaticLocationProvider.position.coordinate.latitude\n",
            "            value: automaticLocationProvider.item ? automaticLocationProvider.item.position.coordinate.latitude : 0\n",
        ),
        (
            "            value: automaticLocationProvider.position.coordinate.longitude\n",
            "            value: automaticLocationProvider.item ? automaticLocationProvider.item.position.coordinate.longitude : 0\n",
        ),
    ],
    "WallpaperView.qml": [
        (
            "    function reload() {\n",
            "    function reload() {\n"
            "        // Nizho: an empty first picture would make the real one fade in from black.\n"
            "        if (String(bottomLayer) === \"\" && String(topLayer) === \"\")\n"
            "            return;\n"
            "\n",
        ),
    ],
}

done = {}
for name, changes in PATCHES.items():
    path = os.path.join(UI, name)
    try:
        text = open(path, encoding="utf-8").read()
    except OSError as error:
        sys.exit(f"{path}: {error.strerror}")
    for old, new in changes:
        if text.count(old) != 1:
            sys.exit(f"{path}: expected exactly one match for: {old.strip().splitlines()[0]}")
        text = text.replace(old, new)
    if "position.coordinate" in text.replace("automaticLocationProvider.item.position.coordinate", ""):
        sys.exit(f"{path}: an unpatched position read is left")
    done[path] = text
# Nothing else in the plugin may ask for a position: a new file would do it past the changes above.
for folder, _, names in os.walk(UI):
    for name in names:
        path = os.path.join(folder, name)
        if path not in done and name.endswith((".qml", ".js", ".mjs")):
            if re.search(r"QtPositioning|PositionSource", open(path, encoding="utf-8").read()):
                sys.exit(f"{path}: asks for a position, and this patch does not know it")

try:
    text = open(XML, encoding="utf-8").read()
except OSError as error:
    sys.exit(f"{XML}: {error.strerror}")
text, found = re.subn(r'(<entry name="AutoDetectLocation"(?:(?!</entry>).)*?<default>)true(</default>)', r"\1false\2", text, flags=re.S)
entries = [e for e in ET.fromstring(text.encode()).iter() if e.tag.endswith("}entry") and e.get("name") == "AutoDetectLocation"]
value = entries[0].find("{http://www.kde.org/standards/kcfg/1.0}default") if len(entries) == 1 else None
if found != 1 or value is None or value.text.strip() != "false":
    sys.exit(f"{XML}: AutoDetectLocation: expected exactly one entry that is on by default")
done[XML] = text

for path, text in done.items():
    open(path, "w", encoding="utf-8").write(text)
    print(f"patched {path}")
