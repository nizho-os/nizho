#!/usr/bin/env python3
"""Let the wallpapers that nizho-first-picture can show say when they are on the screen, at image build time.

    patch-shown.py WALLPAPERS [PLUGIN...]      (/usr/share/plasma/wallpapers; NizhoShown.qml is beside this script)

Two plugins, or only the one that is named: the dynamic wallpaper (beside wallpapers/reveal/patch-reveal.py, before or after it) and Plasma's own
picture. Each change must match exactly once, or nothing is written and this fails: the image is then
built without the first picture (first-picture in system/build/).
"""
import os
import shutil
import sys

LOADER = """    // Nizho: ends the picture that nizho-first-picture shows until this one is there.
    Loader {
        id: nizhoShown
        active: Qt.application.name === "plasmashell"
        source: "nizho/NizhoShown.qml"
        onLoaded: {
            item.ready = Qt.binding(() => %s);
            item.done.connect(() => nizhoShown.active = false);
        }
    }

"""
# Plugin: the line it goes before, and what says that the picture is there.
PLUGINS = {
    "com.github.zzag.dynamic": (
        "    SystemClockMonitor {\n        active: handler.status == DynamicWallpaperHandler.Ready\n",
        "handler.status == DynamicWallpaperHandler.Error || (view.visible && view.status !== Image.Loading && view.status !== Image.Null)",
    ),
    "org.kde.image": (
        "    Component.onDestruction: {\n",
        "!root.loading && !!imageView.currentItem && imageView.currentItem.visible",
    ),
}


def main(wallpapers, here=os.path.dirname(os.path.abspath(__file__)), plugins=tuple(PLUGINS)):
    texts = {}
    for plugin in plugins:
        before, ready = PLUGINS[plugin]
        path = os.path.join(wallpapers, plugin, "contents", "ui", "main.qml")
        with open(path, encoding="utf-8") as f:
            text = f.read()
        if text.count(before) != 1 or "nizhoShown" in text:
            sys.exit(f"patch-shown: {path}: expected exactly one unpatched match for:\n{before}")
        texts[path] = text.replace(before, LOADER % ready + before)
    for path, text in texts.items():
        dest = os.path.join(os.path.dirname(path), "nizho", "NizhoShown.qml")
        os.makedirs(os.path.dirname(dest), exist_ok=True)
        shutil.copyfile(os.path.join(here, "NizhoShown.qml"), dest)
        os.chmod(dest, 0o644)
        # A new file: Fedora's is one file on the disk with the slide show's.
        with open(path + ".new", "w", encoding="utf-8") as f:
            f.write(text)
        os.chmod(path + ".new", 0o644)
        os.replace(path + ".new", path)
        print(f"patched {path}")


if __name__ == "__main__":
    main(sys.argv[1], plugins=sys.argv[2:] or tuple(PLUGINS))
