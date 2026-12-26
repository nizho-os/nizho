#!/usr/bin/python3
"""vm-switch-compare.py: compare three vm-switch-snapshot.sh runs.

    python3 -I scripts/vm-switch-compare.py before.txt after.txt rollback.txt

before   = ArkaOS, before the switch
after    = Nizho, after the switch and a first login
rollback = ArkaOS again, after `bootc rollback` and a login

Every fact must be the same in all three, unless a rule below says why it may
differ (and for some, what the value must then be). A difference that no rule
explains is a failure: exit status 1. Exit 0 means every difference was
explained; it is a statement about this VM run only.

If <file>.paths exist next to the snapshots (path<TAB>sha256 for the whole home
folder), the changed, added and removed paths are checked against ALLOWED_PATHS.
"""
import re
import sys
from pathlib import Path

MISSING = "<missing>"

# (key regex, which comparison may differ, reason, optional regex the new value must match)
# which: "after" = before vs after, "rollback" = before vs rollback, "both".
RULES = [
    (r"^setup\.", "after", "Nizho locks and hides the ArkaOS setup account and keeps its own setup account, in Nizho's /etc only", None),
    (r"^setup\.sudoers-d$", "after", "the two ArkaOS setup sudo rules are moved aside on Nizho", None),
    (r"^disk\.(cmdline|kargs)$", "after", "Nizho's own boot options (the argument lists differ in name and content)", None),
    (r"^boot\.grub-theme$", "after", "Nizho's boot menu theme", None),
    (r"^boot\.grub-custom$", "both", "Nizho calls the Windows line Windows Boot Manager; the line starts the same file", None),
    (r"^boot\.entries$", "both", "both systems are listed while ArkaOS is kept as the previous system", None),
    (r"^net\.default-zone$", "after", "the default firewall zone is named nizho instead of arkaos", r"^nizho$"),
    (r"^net\.nizho-zone-open$", "after", "the nizho zone stays closed: ArkaOS's openings are listed in manifest.json, not carried over (mdns is not carried over; Nizho's settings have no switch for it yet)", r"^$"),
    (r"^net\.nm-conf-files$", "after", "ArkaOS's mac-random file is replaced by nizhod's own", None),
    (r"^net\.arkad-leftovers$", "after", "ArkaOS privacy files are moved aside on Nizho", r"^$"),
    (r"^look\.(kdeglobals|plasma-org\.kde\.plasma\.desktop-appletsrc|plasmashellrc|kscreenlockerrc|crystal-dock)$", "after",
     "the desktop takes the Nizho look; after going back the ArkaOS copies are put back (this is the test of arka-back-from-nizho)", None),
    (r"^look\.saved-copy$", "both", "Nizho's copy of the ArkaOS desktop settings stays on disk", None),
    (r"^apps\.firefox-nizho$", "both", "Nizho's Firefox gets a copy of the ArkaOS profile; the copy stays after going back", None),
    (r"^update\.image$", "after", "the computer follows ghcr.io/nizho-os/nizho", r"ghcr\.io/nizho-os/nizho"),
    (r"^update\.policy$", "after", "Nizho's own signature policy list", None),
    (r"^update\.greenboot-required$", "after", "Nizho's required health checks", None),
    (r"^update\.grubenv$", "both", "boot counter bookkeeping", None),
    (r"^update\.failed-units$", "both", "must be empty", r"^$"),
    (r"^update\.journal-errors$", "both", "must be zero", r"^0$"),
    (r"^update\.nizhod-enforcers$", "after", "only Nizho runs nizhod", None),
    (r"^update\.nizhod-properties$", "both", "recorded: read by hand; only Nizho runs nizhod, and its Firewall setting is expected not to say Needs attention, because the nizho zone stays closed", None),
    (r"^setup\.sudoers-contents$", "after", "the setup sudo rules are moved aside on Nizho", None),
    (r"^selinux\.nizhod-toml$", "both", "recorded: only Nizho has this file", None),
    (r"^boot\.efibootmgr$", "both", "recorded: boot order and the current entry differ between systems", None),
    (r"^boot\.esp$", "after", "recorded; explain any change in the run notes", None),
    (r"^selinux\.mode$", "both", "must be Enforcing", r"^Enforcing$"),
    (r"^accounts\.id-drift$", "after", "useradd gives the Nizho setup account the next free number; the image's list says 1000", r"^((passwd|group):nizhosetup:[0-9]+:[0-9]+ ?)*$"),
    (r"^accounts\.usr-owner-drift$", "after", "the copy of the setup profile in read-only /usr belongs to number 1000, which is arkasetup here", r"^(/usr/share/nizho/nizhosetup(/\S*)? ?)*$"),
    (r"^resources\.", "both", "recorded, not equal by design", None),
]

# Checks between two facts of the same run, given as (name, key A in snapshot, key B in snapshot, reason).
EQUALITIES = [
    ("after", "apps.firefox-nizho", "before", "apps.firefox-arka", "the Nizho Firefox profile equals the ArkaOS profile of before the switch"),
]

ALLOWED_PATHS = [
    (r"^\./\.config/(kdeglobals|plasma-org\.kde\.plasma\.desktop-appletsrc|plasmashellrc|plasmarc|kscreenlockerrc|kwinrc|kded5rc|kded6rc|kglobalshortcutsrc|plasma-localerc|kdedefaults/.*|crystal-dock/.*|autostart/.*|kconf_updaterc|ksplashrc|kcminputrc|kscreenlockerrc|plasmanotifyrc|nizho.*|arkaos.*|arka-.*)$", "Plasma files and look files"),
    (r"^\./\.cache/", "caches"),
    (r"^\./\.local/share/(baloo|kactivitymanagerd|recently-used\.xbel|klipper|plasma/.*|kscreen/.*|sddm/.*|dolphin/.*)", "KDE indexes and state"),
    (r"^\./\.local/share/nizho/", "Nizho's own folders (copies and saved ArkaOS settings)"),
    (r"^\./\.local/share/arkaos/", "ArkaOS's own folder (the restore backup and marker)"),
    (r"^\./\.local/state/", "session state"),
    (r"^\./\.local/share/applications/.*\.desktop$", "menu entries written by the desktop"),
    (r"^\./\.config/(session|Trolltech\.conf|gtk-[34]\.0/.*|dconf/.*|fcitx5/.*|xsettingsd/.*)$", "session settings written at login"),
]


def read(path):
    out = {}
    for line in Path(path).read_text().splitlines():
        if "\t" in line:
            key, value = line.split("\t", 1)
            out[key] = value
    return out


def read_paths(path):
    p = Path(str(path) + ".paths")
    if not p.exists():
        return None
    out = {}
    for line in p.read_text().splitlines():
        if "\t" in line:
            name, digest = line.rsplit("\t", 1)
            out[name] = digest
    return out


def rule_for(key, which):
    for regex, applies, reason, expect in RULES:
        if re.search(regex, key) and applies in (which, "both"):
            return reason, expect
    return None


def compare(before, after, rollback):
    """Returns (explained, unexplained): lists of text lines."""
    explained, unexplained = [], []
    for key in sorted(set(before) | set(after) | set(rollback)):
        b = before.get(key, MISSING)
        for which, other in (("after", after), ("rollback", rollback)):
            v = other.get(key, MISSING)
            rule = rule_for(key, which)
            if rule and rule[1] is not None:
                if not re.search(rule[1], v):
                    unexplained.append("%s (%s): value %r does not match what is required (%s)" % (key, which, v, rule[0]))
                elif v != b:
                    explained.append("%s (%s): differs, %s" % (key, which, rule[0]))
                continue
            if v == b:
                continue
            if rule:
                explained.append("%s (%s): differs, %s" % (key, which, rule[0]))
            else:
                unexplained.append("%s (%s): before %r, %s %r" % (key, which, b[:120], which, v[:120]))
    for run_a, key_a, run_b, key_b, reason in EQUALITIES:
        runs = {"before": before, "after": after, "rollback": rollback}
        va, vb = runs[run_a].get(key_a, MISSING), runs[run_b].get(key_b, MISSING)
        if va != vb:
            unexplained.append("%s.%s differs from %s.%s: %s" % (run_a, key_a, run_b, key_b, reason))
        else:
            explained.append("%s.%s equals %s.%s: %s" % (run_a, key_a, run_b, key_b, reason))
    return explained, unexplained


def compare_paths(before, after, rollback):
    explained, unexplained = [], []
    for which, other in (("after", after), ("rollback", rollback)):
        for name in sorted(set(before) | set(other)):
            if before.get(name) == other.get(name):
                continue
            kind = "added" if name not in before else "removed" if name not in other else "changed"
            reason = next((why for regex, why in ALLOWED_PATHS if re.search(regex, name)), None)
            line = "%s %s (%s)" % (kind, name, which)
            if reason:
                explained.append("%s: %s" % (line, reason))
            else:
                unexplained.append(line)
    return explained, unexplained


def main(argv):
    if len(argv) != 3:
        print(__doc__)
        return 2
    snaps = [read(a) for a in argv]
    explained, unexplained = compare(*snaps)
    paths = [read_paths(a) for a in argv]
    if all(p is not None for p in paths):
        e, u = compare_paths(*paths)
        explained += e
        unexplained += u
    else:
        print("note: no .paths lists next to the snapshots, the full-home path check was skipped")
    for line in explained:
        print("explained: " + line)
    for line in unexplained:
        print("UNEXPLAINED: " + line)
    print("%d explained, %d unexplained" % (len(explained), len(unexplained)))
    return 1 if unexplained else 0


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    sys.exit(main(sys.argv[1:]))
