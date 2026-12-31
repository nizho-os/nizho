#!/usr/bin/env python3
"""Tests for nizho-wallpaper: coordinates from the time zone, the Plasma scripts it would send
(dry-run only, nothing touches D-Bus), and what it writes before Plasma starts."""
import json
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(os.path.dirname(HERE), "system", "nizho-wallpaper")
ZONEINFO = "/usr/share/zoneinfo"
FAILS = []
# "prepare" leaves a note for the desktop in the session's folder. Not in the real one: the next desktop there would read it.
os.environ.update(XDG_RUNTIME_DIR=tempfile.mkdtemp(), DBUS_SESSION_BUS_ADDRESS="unix:path=/nonexistent")


# A stand-in for KDE's kreadconfig6, so the test does not depend on KDE being installed (CI runners lack it).
# It reads one key from an INI file: kreadconfig6 --file F --group G [--group H] --key K.
FAKEBIN = tempfile.mkdtemp()
with open(os.path.join(FAKEBIN, "kreadconfig6"), "w") as _f:
    _f.write("""#!/bin/sh
g=
while [ $# -gt 0 ]; do case "$1" in --file) f=$2; shift 2;; --group) g="${g:+$g][}$2"; shift 2;; --key) k=$2; shift 2;; *) shift;; esac; done
[ -f "$f" ] || exit 0
awk -v g="[$g]" -v k="$k" '$0==g{s=1;next} /^\\[/{s=0} s && index($0,k"=")==1{print substr($0,length(k)+2); exit}' "$f"
""")
os.chmod(os.path.join(FAKEBIN, "kreadconfig6"), 0o755)
# kwriteconfig6 --file F --group G --key K VALUE, or --key K --delete: a small INI writer.
with open(os.path.join(FAKEBIN, "kwriteconfig6"), "w") as _f:
    _f.write("""#!/usr/bin/env python3
import sys, configparser
a = sys.argv[1:]
# Like the real tool: a value that starts with "-" is an unknown option unless -- comes first.
opts = a[:a.index("--")] if "--" in a else a
if any(x.startswith("-") and x not in ("--file", "--group", "--key", "--delete") for x in opts):
    sys.exit(1)
f, k = a[a.index("--file") + 1], a[a.index("--key") + 1]
g = "][".join(a[i + 1] for i, x in enumerate(a) if x == "--group")   # nested groups
c = configparser.ConfigParser(interpolation=None)
c.optionxform = str
c.read(f)
if "--delete" in a:
    if c.has_section(g): c.remove_option(g, k)
else:
    if not c.has_section(g): c.add_section(g)
    c.set(g, k, a[-1])
with open(f, "w") as o:
    c.write(o, space_around_delimiters=False)
""")
os.chmod(os.path.join(FAKEBIN, "kwriteconfig6"), 0o755)
# dbus-send: plasmashell is always there; each script sent is appended to $DBUS_RECORD.
with open(os.path.join(FAKEBIN, "dbus-send"), "w") as _f:
    _f.write("""#!/bin/sh
[ -n "$NO_PLASMA" ] && exit 1
for a in "$@"; do case "$a" in string:org.kde.plasmashell) echo "   boolean true"; exit 0;; string:*) [ -n "$NO_SCRIPT" ] && exit 1; printf '%s\\n' "${a#string:}" >> "$DBUS_RECORD";; esac; done
exit 0
""")
os.chmod(os.path.join(FAKEBIN, "dbus-send"), 0o755)


def run(args, env_extra=None, home=None):
    env = dict(os.environ)
    env["PATH"] = FAKEBIN + os.pathsep + env.get("PATH", "")
    env.pop("NIZHO_TZ", None)
    env["NIZHO_ZONEINFO"] = ZONEINFO
    env["HOME"] = home or tempfile.mkdtemp()
    env.update(env_extra or {})
    p = subprocess.run(["bash", SCRIPT] + args, env=env, cwd=env["HOME"], capture_output=True, text=True, timeout=60)
    return p.returncode, p.stdout, p.stderr


def check(name, cond, detail=""):
    print(("ok   " if cond else "FAIL ") + name + ("" if cond else "  " + detail))
    if not cond:
        FAILS.append(name)


def coords(zone, **env):
    rc, out, _ = run(["coords"], dict(NIZHO_TZ=zone, **env))
    return rc, out.strip()


for f in ("zone1970.tab", "zone.tab", "tzdata.zi"):
    if not os.path.exists(os.path.join(ZONEINFO, f)):
        print("missing", f, "in", ZONEINFO)
        sys.exit(1)

expect = {
    "Asia/Kolkata": "22.53 88.37",
    "Europe/Berlin": "52.50 13.37",
    "America/Argentina/Buenos_Aires": "-34.60 -58.45",
    "America/New_York": "40.71 -74.01",
    "Asia/Calcutta": "22.53 88.37",
}
for zone, want in expect.items():
    rc, out = coords(zone)
    check("coords " + zone, rc == 0 and out == want, f"rc={rc} out={out!r} want={want!r}")

for zone in ("UTC", "Etc/UTC", "Etc/GMT+5", "Nowhere/Land", "../etc/passwd"):
    rc, out = coords(zone)
    check("coords " + zone + " fails", rc == 1 and out == "", f"rc={rc} out={out!r}")

for loc in ("de_DE.UTF-8", "fr_FR.UTF-8"):
    rc, out = coords("Europe/Berlin", LC_ALL=loc, LANG=loc)
    check("dot decimals under " + loc, rc == 0 and out == "52.50 13.37", out)

# Fake zoneinfo: seconds form and an alias, independent of the host tzdata.
with tempfile.TemporaryDirectory() as zi:
    with open(os.path.join(zi, "zone1970.tab"), "w") as f:
        f.write("# test\nXX,YY\t+404251-0740023\tTest/Real\tx\n")
    with open(os.path.join(zi, "tzdata.zi"), "w") as f:
        f.write("L Test/Real Test/Alias\n")
    for z in ("Test/Real", "Test/Alias"):
        rc, out = coords(z, NIZHO_ZONEINFO=zi)
        check("fake zoneinfo " + z, rc == 0 and out == "40.71 -74.01", out)

# The two wallpapers Nizho sets: the Ribbon that changes through the day in Light, Emerald Waves in Dark.
RIBBON = "file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif"
EMERALD = RIBBON + "#emerald"
DYNAMIC, IMAGE = "com.github.zzag.dynamic", "org.kde.image"
NODE = shutil.which("node")

# Dry-run scripts.
with tempfile.TemporaryDirectory() as home:
    # Plugin present (a temp dir stands in for it): the dynamic script.
    with tempfile.TemporaryDirectory() as plug:
        pe = dict(NIZHO_TZ="Asia/Kolkata", NIZHO_WALLPAPER_PLUGIN_DIR=plug)
        rc, js, _ = run(["--print-js", "apply", "dark"], pe, home)
        check("plugin present: sets the dynamic plugin", rc == 0 and "d.wallpaperPlugin='com.github.zzag.dynamic'" in js, js)
        check("plugin present: the Nizho Ribbon file", "file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif" in js, js)
        check("plugin present: coordinates and AutoDetect off", "'ManualLatitude',22.53" in js and "'ManualLongitude',88.37" in js and "'AutoDetectLocation',false" in js, js)
        check("plugin present: no plain image set", "d.wallpaperPlugin='org.kde.image'" not in js, js)
        check("apply js has ownership guard", "/usr/share/nizho/wallpapers/default" in js and "Nizho-Dark" in js and "Nizho-Light" in js and "Nizho-Dot-" in js and "var force=0" in js, js)
        check("ownership guard leaves the Ribbon moods alone", "Nizho-Ribbon-" not in js, js)
        check("no arka names left", "arka" not in js.lower(), js)
        check("apply js single quotes only", '"' not in js.strip(), js)
        # Light has the Ribbon, Dark has Emerald Waves.
        rc, jsl, _ = run(["--print-js", "apply", "light"], pe, home)
        check("light: the Ribbon", rc == 0 and f"writeConfig('Image','{RIBBON}')" in jsl and EMERALD not in jsl, jsl)
        check("dark: Emerald Waves", f"writeConfig('Image','{EMERALD}')" in js and f"writeConfig('Image','{RIBBON}')" not in js, js)
        rc, jsf, _ = run(["--print-js", "apply", "--force", "dark"], pe, home)
        check("force: replaces every desktop", "var force=1" in jsf and "d.wallpaperPlugin='com.github.zzag.dynamic'" in jsf, jsf)
    # With a stamp, a non-force apply writes the stamp's coordinates; --force the fresh ones.
    with tempfile.TemporaryDirectory() as plug, tempfile.TemporaryDirectory() as h2:
        os.makedirs(os.path.join(h2, ".config"))
        with open(os.path.join(h2, ".config/nizhowallpaperrc"), "w") as f:
            f.write("[Location]\nLatitude=10.00\nLongitude=20.00\n")
        pe = dict(NIZHO_TZ="Asia/Kolkata", NIZHO_WALLPAPER_PLUGIN_DIR=plug)
        rc, js, _ = run(["--print-js", "apply", "dark"], pe, h2)
        check("stamp: non-force apply writes stamp coordinates", "'ManualLatitude',10.00" in js and "'ManualLongitude',20.00" in js and "22.53" not in js, js)
        rc, js, _ = run(["--print-js", "apply", "--force", "dark"], pe, h2)
        check("stamp: force writes fresh coordinates", "'ManualLatitude',22.53" in js, js)
    # Plugin absent: plain image fallback, the Nizho package for the look.
    pe = dict(NIZHO_TZ="Asia/Kolkata", NIZHO_WALLPAPER_PLUGIN_DIR="/nonexistent/plugin")
    rc, js, _ = run(["--print-js", "apply", "dark"], pe, home)
    check("plugin absent: plain Nizho-Dark package", rc == 0 and "d.wallpaperPlugin='org.kde.image'" in js and "file:///usr/share/wallpapers/Nizho-Dark'" in js and "d.wallpaperPlugin='com.github.zzag.dynamic'" not in js, js)
    rc, js, _ = run(["--print-js", "apply", "light"], pe, home)
    check("plugin absent: plain Nizho-Light package", rc == 0 and "file:///usr/share/wallpapers/Nizho-Light'" in js, js)
    check("dry-run wrote no stamp", not os.path.exists(os.path.join(home, ".config/nizhowallpaperrc")))

    rc, js, _ = run(["--print-js", "apply", "--force", "dark"], pe, home)
    check("force js sets force=1", "var force=1" in js, js)

    # A wallpaper the user picked: non-force apply does nothing, force bypasses.
    os.makedirs(os.path.join(home, ".config/nizho"))
    rec = os.path.join(home, ".config/nizho/wallpaper")
    with open(rec, "w") as f:
        f.write("/home/u/Pictures/mine.png\n")
    rc, js, _ = run(["--print-js", "apply", "dark"], pe, home)
    check("custom wallpaper: apply prints nothing", rc == 0 and js == "", repr(js))
    rc, js, _ = run(["--print-js", "apply", "--force", "dark"], pe, home)
    check("custom wallpaper: --force still applies", rc == 0 and "Nizho-Dark" in js, js)
    # What Nizho itself recorded: the old default paths still count as not picked.
    for rec_text in ("/usr/share/nizho/wallpapers/default-dark.png\n", "/usr/share/wallpapers/Nizho-Light\n", "/usr/share/wallpapers/Nizho-Dot-Dark\n", ""):
        with open(rec, "w") as f:
            f.write(rec_text)
        rc, js, _ = run(["--print-js", "apply", "dark"], pe, home)
        check("default wallpaper in file %r: apply proceeds" % rec_text, rc == 0 and "Nizho-Dark" in js, js)
    # A Ribbon mood picked by hand is a picture of the user's choice, not a default.
    with open(rec, "w") as f:
        f.write("/usr/share/wallpapers/Nizho-Ribbon-Morning/contents/images/3840x2160.jpg\n")
    rc, js, _ = run(["--print-js", "apply", "dark"], pe, home)
    check("a Ribbon mood picked by hand: apply prints nothing", rc == 0 and js == "", repr(js))
    # The Ribbon that changes through the day picked by hand: recorded as "ribbon", kept on a look change.
    with open(rec, "w") as f:
        f.write("ribbon")
    rc, js, _ = run(["--print-js", "apply", "light"], pe, home)
    check("ribbon picked by hand: apply prints nothing", rc == 0 and js == "", repr(js))

    rc, js, _ = run(["--print-js", "location"], dict(NIZHO_TZ="Asia/Kolkata"), home)
    check("location js has AutoDetect skip", "String(d.readConfig('AutoDetectLocation'))==='true'" in js, js)
    check("location js has 0.005 comparison", "<0.005" in js and "ManualLatitude',22.53" in js, js)
    check("location js: no stamp uses unmatchable values", "-(1000)" in js, js)
    rc, js, _ = run(["location"], dict(NIZHO_TZ="Asia/Kolkata", NIZHO_WALLPAPER_DRY_RUN="1"), home)
    check("env dry-run works for location", rc == 0 and "writeConfig" in js, js)
    rc, js, _ = run(["--print-js", "location"], dict(NIZHO_TZ="UTC"), home)
    check("location with UTC does nothing", rc == 0 and js == "", repr(js))

# A place chosen in Settings wins over the time zone; clearing it goes back to the zone.
with tempfile.TemporaryDirectory() as home:
    rec = os.path.join(home, "sent")
    pe = dict(NIZHO_TZ="Asia/Kolkata", DBUS_RECORD=rec)
    rc, out, _ = run(["place"], pe, home)
    check("no place chosen: place exits 1", rc == 1 and out == "", f"rc={rc} {out!r}")
    rc, out, _ = run(["place", "set", "13.09", "80.28", "Chennai, Tamil Nadu, India"], pe, home)
    sent = open(rec).read() if os.path.exists(rec) else ""
    check("place set moves the wallpaper to the place", rc == 0 and "ManualLatitude',13.09" in sent and "ManualLongitude',80.28" in sent, sent)
    rc, out, _ = run(["coords"], pe, home)
    check("coords prefer the chosen place", rc == 0 and out.strip() == "13.09 80.28", out)
    rc, out, _ = run(["place"], pe, home)
    check("place prints the name, then the coordinates", rc == 0 and out.splitlines() == ["Chennai, Tamil Nadu, India", "13.09 80.28"], repr(out))
    stamp = open(os.path.join(home, ".config/nizhowallpaperrc")).read()
    check("location stamp follows the place", "Latitude=13.09" in stamp.split("[Location]")[1], stamp)
    rc, out, err = run(["place", "set", "91.00", "80.28", "Nowhere"], pe, home)
    check("a latitude out of range is refused", rc == 2 and "not a latitude" in err, f"rc={rc}")
    rc, out, _ = run(["place", "set", "13.1", "80.28", "x"], pe, home)
    check("coordinates need two decimals", rc == 2, f"rc={rc}")
    rc, out, _ = run(["place", "set", "13.09", "80.28", "Two\nlines"], pe, home)
    rc, out, _ = run(["place"], pe, home)
    check("a name is kept to one line", out.splitlines()[0] == "Twolines", repr(out))
    open(rec, "w").close()
    rc, out, _ = run(["place", "clear"], pe, home)
    sent = open(rec).read()
    check("place clear goes back to the time zone", rc == 0 and "ManualLatitude',22.53" in sent and "-(13.09)" in sent, sent)
    rc, out, _ = run(["coords"], pe, home)
    check("after clear coords are the zone's", out.strip() == "22.53 88.37", out)
    # West of Greenwich and south of the equator: the values start with a minus sign.
    for name, lat, lon in (("Sydney", "-33.87", "151.21"), ("New York", "40.71", "-74.01"), ("Lima", "-12.04", "-77.03")):
        open(rec, "w").close()
        rc, out, _ = run(["place", "set", lat, lon, name], pe, home)
        sent = open(rec).read()
        check("place set " + name, rc == 0 and f"ManualLatitude',{lat})" in sent and f"ManualLongitude',{lon})" in sent, sent)
        check("coords after " + name, run(["coords"], pe, home)[1].strip() == f"{lat} {lon}")
        check("stamp after " + name, f"Latitude={lat}\nLongitude={lon}" in open(os.path.join(home, ".config/nizhowallpaperrc")).read().split("[Location]")[1])
    check("a chosen place replaces the desktop's own coordinates", "var force=1;" in sent and "'AutoDetectLocation',false" in sent, sent)
    rc, out, _ = run(["place", "set", "13.09", "80.28", "Chennai"], dict(pe, NO_PLASMA="1"), home)
    check("desktop not reachable: stored, exit 3", rc == 3 and run(["coords"], pe, home)[1].strip() == "13.09 80.28", f"rc={rc}")
    open(rec, "w").close()
    rc, out, _ = run(["place", "clear"], dict(pe, NIZHO_TZ="UTC"), home)
    check("clear with no zone place: back to the shipped values", rc == 0 and "ManualLatitude',0.00)" in open(rec).read(), open(rec).read())
    open(rec, "w").close()
    run(["location"], pe, home)
    check("the sign-in run does not force", "var force=0;" in open(rec).read(), open(rec).read())
    rc, out, _ = run(["--print-js", "place", "set", "13.09", "80.28", "Chennai"], pe, home)
    check("dry run of place set changes nothing", rc == 0 and out.strip() == "place set 13.09 80.28 Chennai" and run(["coords"], pe, home)[1].strip() == "22.53 88.37", out)

# prepare: the saved settings get today's place before Plasma reads them, so the first picture is right.
GROUP = "[Containments][%s][Wallpaper][com.github.zzag.dynamic][General]"
DESKTOPS = """[Containments][1]
plugin=org.kde.plasma.folder
wallpaperplugin=com.github.zzag.dynamic

""" + GROUP % 1 + """
AutoDetectLocation=false
FillMode=2
Image=file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif
NizhoDefault=file:///usr/share/wallpapers/Nizho-Ribbon/contents/images/dynamic.avif
ManualLatitude=22.53
ManualLongitude=88.37

[Containments][2][Wallpaper][org.kde.image][General]
Image=file:///home/u/mine.png

""" + GROUP % 3 + """
Image=file:///x.avif
ManualLatitude=59.33
ManualLongitude=18.07

""" + GROUP % 4 + """
AutoDetectLocation=true
ManualLatitude=22.53
ManualLongitude=88.37

""" + GROUP % 5 + """
Image=file:///x.avif
"""


def prepared(zone, text=DESKTOPS, stamp="[Location]\nLatitude=22.53\nLongitude=88.37\n", link=False, look="light", record=None, style=None, **env):
    """Run prepare on a home with these saved settings; returns (settings, stamp, folder listing, D-Bus traffic)."""
    with tempfile.TemporaryDirectory() as home, tempfile.TemporaryDirectory() as plug:
        conf = os.path.join(home, ".config")
        os.makedirs(os.path.join(conf, "nizho"))
        for name, value in (("nizho-look", look), ("nizho/wallpaper", record), ("nizho-style", style)):
            if value is not None:
                with open(os.path.join(conf, name), "w") as f:
                    f.write(value + "\n")
        src = os.path.join(conf, "plasma-org.kde.plasma.desktop-appletsrc")
        if text is not None:
            real = os.path.join(home, "elsewhere") if link else src
            with open(real, "w") as f:
                f.write(text)
            os.chmod(real, 0o600)
            if link:
                os.symlink(real, src)
        if stamp is not None:
            with open(os.path.join(conf, "nizhowallpaperrc"), "w") as f:
                f.write(stamp)
        rec = os.path.join(home, "sent")
        before = os.stat(src).st_ino if text is not None else None
        rc, out, err = run(["prepare"], dict({"NIZHO_TZ": zone, "NIZHO_WALLPAPER_PLUGIN_DIR": plug, "DBUS_RECORD": rec}, **env), home)
        check("prepare exits 0, quietly", rc == 0 and out == "" and err == "", f"rc={rc} {out!r} {err!r}")
        check("prepare asks Plasma nothing", not os.path.exists(rec))
        read = lambda n: open(os.path.join(conf, n)).read() if os.path.exists(os.path.join(conf, n)) else None
        return dict(settings=read("plasma-org.kde.plasma.desktop-appletsrc"), stamp=read("nizhowallpaperrc"),
                    files=sorted(set(os.listdir(conf)) - {"nizho", "nizho-look", "nizho-style"}), link=os.path.islink(src), mode=os.stat(src).st_mode & 0o777 if text is not None else None,
                    rewritten=text is not None and os.stat(src).st_ino != before)


def group(text, n):
    return text.split(GROUP % n + "\n")[1].split("\n[")[0].strip().split("\n")


# A dry run writes nothing, and a run stopped halfway leaves no copy behind.
with tempfile.TemporaryDirectory() as home:
    conf = os.path.join(home, ".config"); slow = os.path.join(home, "bin"); plug = os.path.join(home, "plug")
    for d in (conf, slow, plug): os.mkdir(d)
    saved = os.path.join(conf, "plasma-org.kde.plasma.desktop-appletsrc")
    with open(saved, "w") as f: f.write(DESKTOPS)
    with open(os.path.join(slow, "sync"), "w") as f: f.write("#!/bin/sh\nsleep 20\n")
    os.chmod(os.path.join(slow, "sync"), 0o755)
    env = dict(os.environ, HOME=home, PATH=FAKEBIN + ":" + os.environ["PATH"], NIZHO_TZ="Europe/Berlin", NIZHO_ZONEINFO=ZONEINFO, NIZHO_WALLPAPER_PLUGIN_DIR=plug)
    dry = subprocess.run(["bash", SCRIPT, "prepare"], env=dict(env, NIZHO_WALLPAPER_DRY_RUN="1"), cwd=home, capture_output=True, text=True)
    check("prepare: a dry run says the place", dry.stdout == "prepare 52.50 13.37\n", repr(dry.stdout))
    check("prepare: a dry run writes nothing", os.listdir(conf) == [os.path.basename(saved)] and open(saved).read() == DESKTOPS, str(os.listdir(conf)))
    subprocess.run(["timeout", "1", "bash", SCRIPT, "prepare"], env=dict(env, PATH=slow + ":" + env["PATH"]), cwd=home, capture_output=True)
    check("prepare: stopped halfway leaves no copy", set(os.listdir(conf)) <= {os.path.basename(saved), "nizhowallpaperrc"} and open(saved).read() == DESKTOPS, str(os.listdir(conf)))
r = prepared("Europe/Berlin")
check("prepare: our coordinates follow the time zone", group(r["settings"], 1)[-2:] == ["ManualLatitude=52.50", "ManualLongitude=13.37"], r["settings"])
check("prepare: the rest of that desktop's settings stay", group(r["settings"], 1)[:4] == group(DESKTOPS, 1)[:4], r["settings"])
check("prepare: a desktop without coordinates gets them", "ManualLatitude=52.50" in group(r["settings"], 5), r["settings"])
check("prepare: coordinates typed by hand stay", group(r["settings"], 3) == group(DESKTOPS, 3), r["settings"])
check("prepare: automatic location stays", group(r["settings"], 4) == group(DESKTOPS, 4), r["settings"])
check("prepare: the person's own picture stays", "Image=file:///home/u/mine.png" in r["settings"] and r["settings"].count("ManualLatitude=52.50") == 2, r["settings"])
check("prepare: the stamp follows", "Latitude=52.50" in r["stamp"], r["stamp"])
check("prepare: no other file left, same mode", r["files"] == ["nizhowallpaperrc", "plasma-org.kde.plasma.desktop-appletsrc"] and r["mode"] == 0o600, str(r["files"]))
again = prepared("Europe/Berlin", r["settings"], r["stamp"])
check("prepare: nothing to change, nothing written", again["settings"] == r["settings"] and not again["rewritten"])
r = prepared("Europe/Berlin", stamp="[Place]\nLatitude=13.09\nLongitude=80.28\nName=x\n[Location]\nLatitude=22.53\nLongitude=88.37\n")
check("prepare: the city chosen in Settings wins", "ManualLatitude=13.09" in group(r["settings"], 1), r["settings"])
r = prepared("America/Lima")
check("prepare: south and west keep their signs", {"ManualLatitude=-12.05", "ManualLongitude=-77.05"} <= set(group(r["settings"], 1)), r["settings"])
r = prepared("Europe/Berlin", text=None, stamp=None)
check("prepare: a new account gets the stamp the layout reads, and no settings file",
      r["files"] == ["nizhowallpaperrc"] and "Latitude=52.50" in r["stamp"], str(r))
r = prepared("UTC")
check("prepare: a zone without a place changes nothing", r["settings"] == DESKTOPS and "22.53" in r["stamp"])
r = prepared("Europe/Berlin", NIZHO_WALLPAPER_PLUGIN_DIR="/nonexistent")
check("prepare: without the plugin nothing changes", r["settings"] == DESKTOPS)
r = prepared("Europe/Berlin", link=True)
check("prepare: a linked settings file stays a link", r["link"] and "ManualLatitude=52.50" in r["settings"])

# prepare and the picture: one we set goes with the look, one the person chose stays.
def one(image, note=None):
    lines = ["Image=" + image] + (["NizhoDefault=" + note] if note is not None else []) + ["ManualLatitude=52.50", "ManualLongitude=13.37"]
    return "[Containments][1]\nlastScreen=0\nplugin=org.kde.plasma.folder\nwallpaperplugin=%s\n\n%s\n%s\n" % (DYNAMIC, GROUP % 1, "\n".join(lines))


def pictured(text, **kw):
    r = prepared("Europe/Berlin", text, **kw)
    got = dict(x.split("=", 1) for x in group(r["settings"], 1))
    return got["Image"], got.get("NizhoDefault"), r


OLD, NOTED = "[Location]\nLatitude=52.50\nLongitude=13.37\n", "[Location]\nLatitude=52.50\nLongitude=13.37\n[Default]\nNoted=true\n"
got = pictured(one(RIBBON), stamp=OLD, look="dark")
check("update, dark, nothing chosen: Emerald Waves", got[:2] == (EMERALD, EMERALD), str(got))
check("update: noted once, and the layout's picture is stored", "Noted=true" in got[2]["stamp"] and "Image=" + EMERALD in got[2]["stamp"], got[2]["stamp"])
got = pictured(one(RIBBON), stamp=OLD, look=None)
check("update, no look stored counts as dark, as in setup", got[0] == EMERALD, str(got))
check("update, light, nothing chosen: the Ribbon stays", pictured(one(RIBBON), stamp=OLD)[:2] == (RIBBON, RIBBON))
got = pictured(one(RIBBON), stamp=OLD, look="dark", record="ribbon")
check("update, dark, the Ribbon chosen in Settings: it stays", got[:2] == (RIBBON, None), str(got))
got = pictured(one("file:///home/u/own.avif"), stamp=OLD, look="dark")
check("update, dark, a changing picture of the person's: it stays", got[:2] == ("file:///home/u/own.avif", None), str(got))
check("update, Dot style: nothing changes", pictured(one(RIBBON), stamp=OLD, look="dark", style="dot")[:2] == (RIBBON, None))
got = pictured(one(RIBBON), stamp=NOTED, look="dark")
check("later: the Ribbon picked in Plasma's dialog stays in dark", got[:2] == (RIBBON, None), str(got))
check("later: the Ribbon picked over Emerald Waves stays too", pictured(one(RIBBON, EMERALD), stamp=NOTED, look="dark")[:2] == (RIBBON, EMERALD))
check("later: the look changed while Plasma was away", pictured(one(EMERALD, EMERALD), stamp=NOTED)[:2] == (RIBBON, RIBBON))
got = prepared("UTC", one(RIBBON), stamp=None, look="dark")
check("no place known: the picture still goes with the look", "Image=" + EMERALD in got["settings"] and "ManualLatitude=52.50" in got["settings"], got["settings"])
got = prepared("Europe/Berlin", text=None, stamp=None, look="dark")
check("a new account: the layout reads Emerald Waves", "Image=" + EMERALD in got["stamp"], got["stamp"])


# The Plasma scripts, run in node against made-up desktops.
def play(js, desks):
    harness = """
const desks = JSON.parse(process.argv[2]).map(d => {
    const o = { wallpaperPlugin: d.plugin, config: d.config || {}, currentConfigGroup: [], reloads: 0 };
    const g = () => o.config[o.currentConfigGroup[1]] || (o.config[o.currentConfigGroup[1]] = {});
    o.readConfig = k => g()[k]; o.writeConfig = (k, v) => { g()[k] = v; }; o.reloadConfig = () => { o.reloads++; };
    return o; });
require('vm').runInNewContext(process.argv[1], { desktops: () => desks });
console.log(JSON.stringify(desks.map(d => ({ plugin: d.wallpaperPlugin, config: d.config, reloads: d.reloads }))));"""
    out = subprocess.run([NODE, "-e", harness, js, json.dumps(desks)], capture_output=True, text=True, timeout=30)
    return json.loads(out.stdout) if out.returncode == 0 else out.stderr


if NODE:
    with tempfile.TemporaryDirectory() as home, tempfile.TemporaryDirectory() as plug:
        pe = dict(NIZHO_TZ="Asia/Kolkata", NIZHO_WALLPAPER_PLUGIN_DIR=plug)
        os.makedirs(os.path.join(home, ".config"))
        with open(os.path.join(home, ".config/nizhowallpaperrc"), "w") as f:
            f.write("[Default]\nNoted=true\n")
        js = {k: run(["--print-js", *k.split()], pe, home)[1] for k in ("apply light", "apply dark", "pick ribbon", "pick emerald", "apply --force dark")}
        dyn = lambda image, **more: {"plugin": DYNAMIC, "config": {DYNAMIC: dict(Image=image, **more)}}
        still = lambda image: {"plugin": IMAGE, "config": {IMAGE: {"Image": image} if image else {}}}
        shown = lambda d: d["config"][d["plugin"]].get("Image")

        day = play(js["apply light"], [still("")])
        check("a new desktop in light: the Ribbon, noted as ours", shown(day[0]) == RIBBON and day[0]["config"][DYNAMIC]["NizhoDefault"] == RIBBON, str(day))
        night = play(js["apply dark"], day)
        check("light to dark: Emerald Waves", shown(night[0]) == EMERALD and night[0]["reloads"] == 1, str(night))
        back = play(js["apply light"], night)
        check("and back: the Ribbon", shown(back[0]) == RIBBON, str(back))
        check("the same look again changes nothing", play(js["apply light"], back)[0]["reloads"] == 0)
        hand = dict(NizhoDefault=RIBBON, ManualLatitude=1.5, AutoDetectLocation=True)
        got = play(js["apply dark"], [dyn(RIBBON, **hand)])[0]["config"][DYNAMIC]
        check("a place typed by hand and automatic location stay", got["ManualLatitude"] == 1.5 and got["AutoDetectLocation"] is True and got["Image"] == EMERALD, str(got))
        for name, d in (("the Ribbon picked in Plasma's dialog in dark", dyn(RIBBON, NizhoDefault=EMERALD)), ("the Ribbon without a note", dyn(RIBBON)),
                        ("Emerald Waves picked in light", dyn(EMERALD, NizhoDefault=RIBBON)), ("their own changing picture", dyn("file:///home/u/x.avif")),
                        ("their own picture", still("file:///home/u/mine.png")), ("a Ribbon mood", still("file:///usr/share/wallpapers/Nizho-Ribbon-Night/"))):
            for look in ("light", "dark"):
                check(f"{name} stays: {look}", shown(play(js["apply " + look], [d])[0]) == shown(d))
        for name in ("Nizho-Dark", "Nizho-Light", "Nizho-Dot-Dark"):
            check(f"a plain {name} becomes the look's", shown(play(js["apply dark"], [still(f"file:///usr/share/wallpapers/{name}")])[0]) == EMERALD)
        both = play(js["apply dark"], [dyn(RIBBON, NizhoDefault=RIBBON), still("file:///home/u/mine.png")])
        check("two screens: only the one with our picture changes", [shown(d) for d in both] == [EMERALD, "file:///home/u/mine.png"], str(both))
        for kind, url in (("ribbon", RIBBON), ("emerald", EMERALD)):
            picked = play(js["pick " + kind], night)
            check(f"pick {kind}: shown", shown(picked[0]) == url, str(picked))
            check(f"pick {kind}: both looks leave it", [shown(play(js["apply " + l], picked)[0]) for l in ("light", "dark")] == [url, url])
        check("Reset: ours again", play(js["apply --force dark"], picked)[0]["config"][DYNAMIC]["NizhoDefault"] == EMERALD)
        dot = run(["--print-js", "apply-image", "/usr/share/wallpapers/Nizho-Dot-Dark"], pe, home)[1]
        check("into Dot from Emerald Waves", shown(play(dot, night)[0]) == "file:///usr/share/wallpapers/Nizho-Dot-Dark")
        check("into Dot: a Ribbon picked by hand stays", shown(play(dot, [dyn(RIBBON)])[0]) == RIBBON)
        check("and back from Dot", shown(play(js["apply light"], play(dot, night))[0]) == RIBBON)
        with open(os.path.join(home, ".config/nizhowallpaperrc"), "w") as f:
            f.write("[Location]\n")
        got = play(run(["--print-js", "apply", "dark"], pe, home)[1], [dyn(RIBBON)])
        check("before the first sign-in after the update, the Ribbon without a note is ours", shown(got[0]) == EMERALD, str(got))
check("pick needs one of the two", run(["pick", "blue"])[0] == 2 and run(["pick"])[0] == 2)

# The desktop takes no script: what the person chose by hand is reported as not done, so Settings keeps the old choice.
with tempfile.TemporaryDirectory() as plug:
    for args in (["pick", "ribbon"], ["apply", "--force", "dark"]):
        rc = run(args, {"NIZHO_WALLPAPER_PLUGIN_DIR": plug, "NO_SCRIPT": "1", "DBUS_RECORD": os.devnull})[0]
        check("not done is reported: " + " ".join(args), rc == 3, f"rc={rc}")
    rc = run(["apply", "dark"], {"NIZHO_WALLPAPER_PLUGIN_DIR": plug, "NO_SCRIPT": "1", "DBUS_RECORD": os.devnull})[0]
    check("a change of the look stays quiet", rc == 0, f"rc={rc}")

# The zone is read from the /etc/localtime link; timedatectl, which starts a service, is only asked without one.
with tempfile.TemporaryDirectory() as d:
    link = os.path.join(d, "localtime")
    os.symlink("../usr/share/zoneinfo/Europe/Berlin", link)
    rc, out, _ = run(["coords"], {"NIZHO_LOCALTIME": link})
    check("the zone comes from the localtime link", rc == 0 and out.strip() == "52.50 13.37", out)

# The lock screen gets the Ribbon unless the user chose its picture; the animation can be switched off.
AVIF = RIBBON
with tempfile.TemporaryDirectory() as plug:
    pe = dict(NIZHO_TZ="Asia/Kolkata", NIZHO_WALLPAPER_PLUGIN_DIR=plug)

    def lock_rc(before, env=pe):
        home = tempfile.mkdtemp()
        rc_path = os.path.join(home, "kscreenlockerrc")
        # The stand-ins take --file as given, so run in the home to stand in for ~/.config.
        with open(rc_path, "w") as f:
            f.write(before)
        e = dict(os.environ, PATH=FAKEBIN + os.pathsep + os.environ.get("PATH", ""), HOME=home,
                 NIZHO_ZONEINFO=ZONEINFO, **env)
        p = subprocess.run(["bash", SCRIPT, "lock"], env=e, cwd=home, capture_output=True, text=True, timeout=60)
        return p.returncode, open(rc_path).read()

    for name, before in (("nothing set", ""),
                         ("the old Nizho still", "[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///usr/share/nizho/wallpapers/default.png\n"),
                         # kde-settings sets this one for every account that has no choice of its own.
                         ("Fedora's own default", "[Greeter]\nWallpaperPlugin=org.kde.image\n[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///usr/share/wallpapers/Fedora/\n")):
        rc, after = lock_rc(before)
        check("lock, %s: the Ribbon" % name, rc == 0 and "WallpaperPlugin=com.github.zzag.dynamic" in after and AVIF in after
              and "ManualLatitude=22.53" in after and "AutoDetectLocation=false" in after and "NizhoReveal" not in after, after)
    for name, before in (("a picture of the user's", "[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///home/u/mine.png\n"),
                         # One of KDE's own pictures, chosen for the lock screen: a choice like any other (test VM, 26 to 28 December).
                         ("a picture of KDE's that the user chose", "[Greeter]\nWallpaperPlugin=org.kde.image\n[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///usr/share/wallpapers/Patak/\n"),
                         ("another plugin", "[Greeter]\nWallpaperPlugin=org.kde.slideshow\n"),
                         ("the user's own dynamic file", "[Greeter]\nWallpaperPlugin=com.github.zzag.dynamic\n[Greeter][Wallpaper][com.github.zzag.dynamic][General]\nImage=file:///home/u/x.avif\n")):
        rc, after = lock_rc(before)
        check("lock leaves %s" % name, rc == 0 and after == before, after)
    rc, after = lock_rc("", dict(pe, NIZHO_WALLPAPER_PLUGIN_DIR="/nonexistent/plugin"))
    check("lock without the plugin changes nothing", rc == 0 and after == "", after)

    # The lock screen follows the desktop's picture until the user gives it its own.
    home = tempfile.mkdtemp()
    os.mkdir(os.path.join(home, ".config"))
    applets = os.path.join(home, ".config", "plasma-org.kde.plasma.desktop-appletsrc")

    def desktop(kind, image):
        open(applets, "w").write("[Containments][3]\nlastScreen=0\nplugin=org.kde.panel\nwallpaperplugin=org.kde.image\n\n"
                                 "[Containments][7]\nlastScreen=0\nplugin=org.kde.plasma.folder\nwallpaperplugin=%s\n\n"
                                 "[Containments][7][Wallpaper][%s][General]\nImage=%s\n" % (kind, kind, image))

    def lock(*args):
        rc, out, err = run(["lock", *args], pe, home)
        return out.split("\n")[:-1] if rc == 0 else (rc, err)

    mine, other = "file:///home/u/my%20picture.png", "file:///home/u/other.png"
    check("lock status without settings, dark: the desktop's, Emerald Waves", lock("status") == ["desktop", "emerald"], str(lock("status")))
    with open(os.path.join(home, ".config/nizho-look"), "w") as f:
        f.write("light\n")
    check("lock status without settings, light: the desktop's, the Ribbon", lock("status") == ["desktop", "ribbon"], str(lock("status")))
    desktop("org.kde.image", mine)
    lock()
    check("lock takes the desktop's picture", lock("status") == ["desktop", mine] and mine in open(os.path.join(home, "kscreenlockerrc")).read(), lock("status"))
    lock("follow", other)
    check("lock follows a new desktop picture", other in open(os.path.join(home, "kscreenlockerrc")).read())
    lock("own", mine)
    check("lock own is kept", lock("status")[0] == mine, lock("status"))
    lock("follow", other); lock()
    check("the desktop changes, the own one stays", lock("status")[0] == mine, lock("status"))
    lock("desktop")
    check("lock desktop goes back", lock("status") == ["desktop", mine], lock("status"))
    desktop("com.github.zzag.dynamic", AVIF)
    lock()
    check("the desktop's Ribbon: the lock screen's too", "WallpaperPlugin=com.github.zzag.dynamic" in open(os.path.join(home, "kscreenlockerrc")).read())
    desktop("com.github.zzag.dynamic", EMERALD)
    lock()
    check("the desktop's Emerald Waves: the lock screen's too", "Image=" + EMERALD in open(os.path.join(home, "kscreenlockerrc")).read() and lock("status") == ["desktop", "emerald"], str(lock("status")))
    lock("follow", "ribbon")
    check("and back to the Ribbon", "Image=" + RIBBON + "\n" in open(os.path.join(home, "kscreenlockerrc")).read() and lock("status")[0] == "desktop")
    before = open(os.path.join(home, "kscreenlockerrc")).read()
    desktop("org.kde.slideshow", "x")
    lock()
    check("a slideshow leaves the lock screen alone", open(os.path.join(home, "kscreenlockerrc")).read() == before)
    for bad in (["own", "/etc/x"], ["own"], ["follow"], ["bogus"], ["status", "x"]):
        check("lock refuses %s" % bad, run(["lock", *bad], pe, home)[0] == 2)

    home = tempfile.mkdtemp()
    rec = os.path.join(home, "sent")
    e = dict(pe, DBUS_RECORD=rec)
    check("reveal is on by default", run(["reveal"], e, home)[1].strip() == "on")
    rc, _, _ = run(["reveal", "off"], e, home)
    check("reveal off is sent and kept", rc == 0 and "'NizhoReveal',false" in open(rec).read() and run(["reveal"], e, home)[1].strip() == "off")
    rc, js, _ = run(["--print-js", "apply", "--force", "dark"], e, home)
    check("apply keeps the animation off", "'NizhoReveal',false" in js, js)
    rc, _, _ = run(["reveal", "on"], dict(e, NO_PLASMA="1"), home)
    check("desktop not reachable: stored, exit 3", rc == 3 and run(["reveal"], e, home)[1].strip() == "on", f"rc={rc}")
    check("reveal refuses other words", run(["reveal", "maybe"], e, home)[0] == 2)

    # Only the first desktop after a start opens the Ribbon.
    home, run_dir = tempfile.mkdtemp(), tempfile.mkdtemp()
    boot, note = os.path.join(home, "boot"), os.path.join(run_dir, "nizho-start.ini")

    def started(boot_id, **more):
        open(boot, "w").write(boot_id + "\n")
        rc, _, _ = run(["prepare"], dict(pe, NIZHO_BOOT_ID=boot, XDG_RUNTIME_DIR=run_dir, **more), home)
        return rc == 0 and open(note).read()

    check("first sign-in after a start: opens", started("a") == "[General]\nplay=true\n")
    check("signing in again: does not", started("a") == "[General]\nplay=false\n")
    check("after the next start: opens again", started("b") == "[General]\nplay=true\n")
    run(["reveal", "off"], dict(pe, DBUS_RECORD=os.path.join(home, "sent")), home)
    check("switched off: does not", started("c") == "[General]\nplay=false\n")
    rc, _, _ = run(["prepare"], dict(pe, NIZHO_BOOT_ID=boot, XDG_RUNTIME_DIR="/nonexistent"), home)
    check("no runtime folder: prepare still works", rc == 0)

for args in (["place", "set", "1.00"], ["place", "bogus"], ["place", "clear", "x"]):
    rc, _, err = run(args)
    check("usage error " + " ".join(args), rc == 2 and "usage" in err, f"rc={rc}")
# apply-image: the Dot wallpapers go through the same "is it ours" test as apply.
rc, js, _ = run(["--print-js", "apply-image", "/usr/share/wallpapers/Nizho-Dot-Dark"], pe, home)
check("apply-image: sets the image plugin with the given package", rc == 0 and "org.kde.image" in js and "'file:///usr/share/wallpapers/Nizho-Dot-Dark'" in js, js)
check("apply-image: keeps a wallpaper the user picked (same ownership test as apply)",
      "var force=0" in js and "mine=(img===''" in js and "Nizho-Dot-" in js and "Nizho-Light" in js and "default" in js, js)
check("apply-image: does not touch the dynamic wallpaper settings", "ManualLatitude" not in js and "AutoDetectLocation" not in js, js)
check("apply-image: single quotes only", '"' not in js.strip(), js)
for bad in (["apply-image"], ["apply-image", "relative.png"], ["apply-image", "/tmp/a b.png"], ["apply-image", "/tmp/x'; evil('"],
            ["apply-image", "/tmp/a.png", "extra"]):
    rc, _, _ = run(["--print-js"] + bad, pe, home)
    check("apply-image rejects %r" % bad, rc == 2, str(rc))

# Into the Dot style and back: a lock screen that follows the desktop goes along, one with its own picture stays.
with tempfile.TemporaryDirectory() as home2:
    dot, night = "/usr/share/wallpapers/Nizho-Dot-Dark", "file:///home/u/night.png"
    os.mkdir(os.path.join(home2, ".config"))
    applets = os.path.join(home2, ".config", "plasma-org.kde.plasma.desktop-appletsrc")
    de = dict(pe, DBUS_RECORD=os.path.join(home2, "sent"), NIZHO_WALLPAPER_PLUGIN_DIR=home2)

    def shows(kind, image):
        open(applets, "w").write("[Containments][7]\nlastScreen=0\nplugin=org.kde.plasma.folder\nwallpaperplugin=%s\n\n"
                                 "[Containments][7][Wallpaper][%s][General]\nImage=%s\n" % (kind, kind, image))

    def locked():
        return open(os.path.join(home2, "kscreenlockerrc")).read() if os.path.exists(os.path.join(home2, "kscreenlockerrc")) else ""

    shows("com.github.zzag.dynamic", AVIF)
    run(["apply-image", dot], de, home2)
    check("into Dot: the lock screen gets the dotted Ribbon", "Image=file://%s\n" % dot in locked() and "WallpaperPlugin=org.kde.image" in locked(), locked())
    shows("org.kde.image", "file://" + dot)
    run(["apply", "dark"], de, home2)
    check("back to Nizho in dark: the lock screen gets Emerald Waves", "WallpaperPlugin=com.github.zzag.dynamic" in locked() and "Image=" + EMERALD in locked(), locked())
    shows("com.github.zzag.dynamic", EMERALD + "\nNizhoDefault=" + EMERALD)
    run(["apply", "light"], de, home2)
    check("dark to light: the lock screen follows", "Image=" + RIBBON + "\n" in locked(), locked())
    shows("com.github.zzag.dynamic", RIBBON + "\nNizhoDefault=" + EMERALD)
    run(["apply", "dark"], de, home2)
    check("the Ribbon picked by hand: the lock screen keeps it as well", "Image=" + RIBBON + "\n" in locked(), locked())
    shows("com.github.zzag.dynamic", RIBBON + "\nNizhoDefault=" + RIBBON)
    run(["lock", "own", night], de, home2)
    run(["apply-image", dot], de, home2)
    check("a lock screen picture of the user's stays", night in locked() and dot not in locked().split("[Greeter][Wallpaper][org.kde.image][General]")[1].split("[")[0], locked())
    os.remove(os.path.join(home2, "kscreenlockerrc"))
    shows("org.kde.image", "file:///home/u/mine.png")
    run(["apply-image", dot], de, home2)
    check("a desktop picture of the user's: the lock screen is left alone", locked() == "", locked())

for args in (["apply"], ["apply", "dim"], ["apply", "green", "dark"], ["apply", "dark", "light"], ["login-place", "/tmp/x"], ["bogus"], []):
    rc, _, err = run(args)
    check("usage error " + " ".join(args), rc == 2 and "usage" in err, f"rc={rc}")

print("FAILED: " + ", ".join(FAILS) if FAILS else "all passed")
sys.exit(1 if FAILS else 0)
