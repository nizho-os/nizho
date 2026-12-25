#!/usr/bin/env python3
"""Two changes to the dynamic wallpaper plugin: no location service while automatic location is off,
and no fade from black when it shows its first picture.

    patch-location.py UI_DIR      (the plugin's contents/ui folder)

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

Each change must match exactly once, so the image build fails if a
newer plugin changes these lines.
"""
import os
import sys

UI = sys.argv[1]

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

for name, changes in PATCHES.items():
    path = os.path.join(UI, name)
    text = open(path).read()
    for old, new in changes:
        if text.count(old) != 1:
            sys.exit(f"{path}: expected exactly one match for:\n{old}")
        text = text.replace(old, new)
    if "position.coordinate" in text.replace("automaticLocationProvider.item.position.coordinate", ""):
        sys.exit(f"{path}: an unpatched position read is left")
    open(path, "w").write(text)
    print(f"patched {path}")
