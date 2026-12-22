#!/usr/bin/env python3
"""Tests for nizho-wallpaper: coordinates from the time zone, and the Plasma
scripts it would send (dry-run only, nothing touches D-Bus)."""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(os.path.dirname(HERE), "system", "nizho-wallpaper")
ZONEINFO = "/usr/share/zoneinfo"
FAILS = []


# A stand-in for KDE's kreadconfig6, so the test does not depend on KDE being installed (CI runners lack it).
# It reads one key from an INI file: kreadconfig6 --file F --group G --key K.
FAKEBIN = tempfile.mkdtemp()
with open(os.path.join(FAKEBIN, "kreadconfig6"), "w") as _f:
    _f.write("""#!/bin/sh
while [ $# -gt 0 ]; do case "$1" in --file) f=$2; shift 2;; --group) g=$2; shift 2;; --key) k=$2; shift 2;; *) shift;; esac; done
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
f, g, k = a[a.index("--file") + 1], a[a.index("--group") + 1], a[a.index("--key") + 1]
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
for a in "$@"; do case "$a" in string:org.kde.plasmashell) echo "   boolean true"; exit 0;; string:*) printf '%s\\n' "${a#string:}" >> "$DBUS_RECORD";; esac; done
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
    p = subprocess.run(["bash", SCRIPT] + args, env=env, capture_output=True, text=True, timeout=60)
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
        check("apply js has ownership guard", "/usr/share/nizho/wallpapers/default" in js and "Nizho-Dark" in js and "Nizho-Light" in js and "var force=0" in js, js)
        check("ownership guard leaves the Ribbon moods alone", "Nizho-Ribbon" not in js.partition("if(mine){")[0], js)
        check("no arka names left", "arka" not in js.lower(), js)
        check("apply js single quotes only", '"' not in js.strip(), js)
        # Light and Dark: the dynamic wallpaper is the same for both.
        rc, jsl, _ = run(["--print-js", "apply", "light"], pe, home)
        check("light and dark give the same dynamic script", rc == 0 and jsl == js, jsl)
        # Non-force: an already dynamic desktop is left alone (fix: hand-set location kept).
        check("non-force: already-dynamic branch leaves desktop", "else if(p==='com.github.zzag.dynamic'){d.currentConfigGroup=['Wallpaper','com.github.zzag.dynamic','General'];" in js and "mine=false;}}" in js, js)
        guard, _, rest = js.partition("if(mine){")
        check("non-force: Manual*/AutoDetect written only under if(mine)", "writeConfig" not in guard and "ManualLatitude" in rest, js)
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
    for rec_text in ("/usr/share/nizho/wallpapers/default-dark.png\n", "/usr/share/wallpapers/Nizho-Light\n", ""):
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

for args in (["place", "set", "1.00"], ["place", "bogus"], ["place", "clear", "x"]):
    rc, _, err = run(args)
    check("usage error " + " ".join(args), rc == 2 and "usage" in err, f"rc={rc}")

for args in (["apply"], ["apply", "dim"], ["apply", "green", "dark"], ["apply", "dark", "light"], ["login-place", "/tmp/x"], ["bogus"], []):
    rc, _, err = run(args)
    check("usage error " + " ".join(args), rc == 2 and "usage" in err, f"rc={rc}")

print("FAILED: " + ", ".join(FAILS) if FAILS else "all passed")
sys.exit(1 if FAILS else 0)
