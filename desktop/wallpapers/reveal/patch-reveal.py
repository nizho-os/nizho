#!/usr/bin/env python3
"""Add the opening of the Ribbon to the dynamic wallpaper plugin, at image build time.

    patch-reveal.py PLUGIN_DIR      (com.github.zzag.dynamic/contents; the reveal files are beside this script)

Copies the reveal into ui/nizho/, loads it from main.qml and adds its two settings. Only Plasma gets
it; the lock screen shows the wallpaper as it is. If loading fails, the wallpaper shows as before.
Each change must match exactly once, or nothing is written and this fails: the image is then built without the
opening (wallpaper-opening in system/build/).
"""
import os
import shutil
import sys

FILES = ("NizhoReveal.qml", "NizhoRevealState.qml", "NizhoRevealOverlay.qml", "wanted.js",
         "reveal.frag.qsb", "edges.png")

PATCHES = {
    "ui/main.qml": ((
        "    Component.onCompleted: {\n"
        "        wallpaper.loading = handler.status == DynamicWallpaperHandler.Ready;\n",
        "    // Nizho: the Ribbon opens above the picture, on the first desktop after a start.\n"
        "    Loader {\n"
        "        id: nizhoReveal\n"
        "        anchors.fill: parent\n"
        "        active: Qt.application.name === \"plasmashell\"\n"
        "        source: \"nizho/NizhoRevealOverlay.qml\"\n"
        "        onLoaded: {\n"
        "            item.wallpaperItem = root;\n"
        "            item.view = view;\n"
        "        }\n"
        "    }\n"
        "\n"
        "    Component.onCompleted: {\n"
        "        wallpaper.loading = handler.status == DynamicWallpaperHandler.Ready;\n",
    ),),
    "config/main.xml": ((
        "  </group>\n",
        "    <entry name=\"NizhoReveal\" type=\"Bool\">\n"
        "      <default>true</default>\n"
        "    </entry>\n"
        "\n"
        "    <entry name=\"NizhoDefault\" type=\"String\">\n"
        "      <default></default>\n"
        "    </entry>\n"
        "\n"
        "    <entry name=\"NizhoRevealStyle\" type=\"String\">\n"
        "      <default>expand</default>\n"
        "    </entry>\n"
        "  </group>\n",
    ),),
}


def main(plugin, here=os.path.dirname(os.path.abspath(__file__))):
    texts = {}
    for name, changes in PATCHES.items():
        path = os.path.join(plugin, name)
        text = open(path, encoding="utf-8").read()
        for old, new in changes:
            if text.count(old) != 1 or new in text:
                sys.exit(f"patch-reveal: {path}: expected exactly one unpatched match for:\n{old}")
            text = text.replace(old, new)
        texts[path] = text
    dest = os.path.join(plugin, "ui", "nizho")
    os.makedirs(dest, exist_ok=True)
    for f in FILES:
        shutil.copyfile(os.path.join(here, f), os.path.join(dest, f))
        os.chmod(os.path.join(dest, f), 0o644)
    for path, text in texts.items():
        open(path, "w", encoding="utf-8").write(text)
        print(f"patched {path}")


if __name__ == "__main__":
    main(sys.argv[1])
