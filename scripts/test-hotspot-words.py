#!/usr/bin/env python3
"""The words of the hotspot have one source: nizho-shell/nizho-hotspot/words.json. Settings reads that file.
The menu of the top bar has a copy, because QML has no include: write it with

    python3 scripts/test-hotspot-words.py --write

Without --write this checks the copy, that every word the menu asks for exists, that the sentences of the service
are the same ones, and that nothing here promises more than blocking an address can do.
"""
import json, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCE = ROOT / "nizho-shell/nizho-hotspot/words.json"
UI = ROOT / "desktop/plasma-quicksettings/contents/ui"
COPY = UI / "HotspotWords.js"
HEAD = """// The words of the hotspot. Written by scripts/test-hotspot-words.py --write from
// nizho-shell/nizho-hotspot/words.json, which Settings reads too: change them there.
//
// SPDX-License-Identifier: GPL-3.0-or-later
.pragma library

"""
TAIL = """
// {name} and the like are filled in one pass: a device's own name that holds "{n}" stays as it is.
function fill(text, values) {
    return text.replace(/\\{(\\w+)\\}/g, function (whole, key) { return values && values[key] !== undefined ? String(values[key]) : whole })
}
"""

raw = SOURCE.read_text(encoding="utf-8")
words = json.loads(raw)
copy = HEAD + "var words = " + raw.strip() + "\n" + TAIL
if "--write" in sys.argv:
    COPY.write_text(copy, encoding="utf-8")

fails = []
def check(ok, what):
    if not ok:
        fails.append(what)
        print("FAIL", what)

check(COPY.is_file() and COPY.read_text(encoding="utf-8") == copy, "HotspotWords.js is not the copy of words.json: run this with --write")
check(len(re.findall(r'^  "\w+":', raw, re.M)) == len(words), "a word is in words.json twice")

for key, text in words.items():
    check(isinstance(text, str) and text.strip() == text and text, f"{key}: empty, or a space at an end")
    check("\u2014" not in text and "\u2013" not in text, f"{key}: a dash")
    low = text.lower()
    for never in ("secure", "safe", "protect", "permanent", "forever", "banned", "private", "anonymous", "verified", "100 %"):
        check(never not in low or key == "error_OwnNetwork" and never == "private", f"{key}: says {never!r}")
for key in ("still", "still_text", "still_unknown", "still_unknown_text", "blocked_text", "keep_out"):
    check("disconnected" not in words[key].lower(), f"{key}: says disconnected")
check("still connected" in words["still"], "traffic stopped is not shown as still connected")
check("not known" in words["still_unknown_text"], "a block that failed does not say that its result is not known")
check("change its address" in words["keep_out"], "the blocked list does not say that a phone can change its address")

# Every word the menu asks for exists: w("key" ...) and the families it builds.
used = set()
for f in UI.rglob("*.qml"):
    for call in re.findall(r'\bw\(([^{)]*)', f.read_text(encoding="utf-8")):
        used |= set(re.findall(r'"([a-z]\w*)"(?! *\+)(?! *[=!]==)', re.sub(r'[=!]== *"\w*"', "", call)))
check(len(used) > 60, "the words the menu asks for were not found")
for key in sorted(used):
    check(key in words, f"the menu asks for {key!r}, which is not in words.json")

# The sentences the service sends with an error, and the words of LastError.
lib = (ROOT / "nizho-shell/nizho-hotspot/src/lib.rs").read_text(encoding="utf-8")
names = {}
for variant, word in re.findall(r"Error::(\w+)(?:\([^)]*\))? => \"(\w+)\"", lib):
    names[variant] = word
sent = dict(re.findall(r"Error::(\w+) => write!\(f, \"([^\"]+)\"\)", lib))
check(len(names) > 15 and len(sent) > 15, "the errors in lib.rs were not found")
for variant, word in names.items():
    check(f"error_{word}" in words, f"no sentence for the error {word}")
    if variant in sent:
        check(sent[variant] == words.get(f"error_{word}"), f"{word}: the service says {sent[variant]!r}")
check("error_Internal" in words, "no sentence for Internal")

print(f"{len(words)} words, {len(used)} used by the menu:", "FAILED" if fails else "OK")
sys.exit(bool(fails))
