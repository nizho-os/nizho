#!/usr/bin/env python3
"""Write ta-nizho.mim, the "by sound" Tamil typing table for m17n (used through ibus-m17n).

m17n's own Tamil tables expect a strict spelling: ta-phonetic turns "vanakkam" into வனக்கம் and
"nandri" into னன்ட்ரி. This table follows the way Tamil is usually written in English letters. It is a
fixed set of rules: nothing is learned, stored or looked up.

    python3 make-ta-nizho.py > ta-nizho.mim      (scripts/test-tamil-typing.py checks they match)
"""

PULLI = "்"

# Spelling -> (the vowel on its own, the sign it adds to a consonant).
VOWELS = {
    "a": ("அ", ""), "aa": ("ஆ", "ா"), "A": ("ஆ", "ா"),
    "i": ("இ", "ி"), "ii": ("ஈ", "ீ"), "ee": ("ஈ", "ீ"), "I": ("ஈ", "ீ"),
    "u": ("உ", "ு"), "uu": ("ஊ", "ூ"), "oo": ("ஊ", "ூ"), "U": ("ஊ", "ூ"),
    "e": ("எ", "ெ"), "E": ("ஏ", "ே"), "ae": ("ஏ", "ே"), "ea": ("ஏ", "ே"),
    "ai": ("ஐ", "ை"), "o": ("ஒ", "ொ"), "O": ("ஓ", "ோ"), "oa": ("ஓ", "ோ"), "au": ("ஔ", "ௌ"),
}

# Spelling -> the letters it stands for, the last one waiting for a vowel.
CONSONANTS = {
    "k": "க", "g": "க", "c": "ச", "ch": "ச", "s": "ச", "S": "ஸ", "j": "ஜ", "sh": "ஷ", "ksh": "க்ஷ",
    "h": "ஹ", "f": "ஃப", "t": "ட", "d": "ட", "T": "ட", "D": "ட", "th": "த", "dh": "த",
    "p": "ப", "b": "ப", "m": "ம", "y": "ய", "r": "ர", "R": "ற", "l": "ல", "L": "ள",
    "zh": "ழ", "z": "ழ", "v": "வ", "w": "வ", "n": "ன", "N": "ண", "n-": "ந", "ny": "ஞ", "gn": "ஞ",
    # Pairs whose spelling in Tamil is settled by the next letter.
    "ng": "ங்க", "ngk": "ங்க", "ngg": "ங்க", "nk": "ங்க", "nj": "ஞ்ச", "nch": "ஞ்ச",
    "nth": "ந்த", "ndh": "ந்த", "nd": "ண்ட", "nt": "ண்ட", "Nd": "ண்ட", "ndr": "ன்ற", "ntr": "ன்ற", "nR": "ன்ற",
    "tr": "ற்ற", "ttr": "ற்ற", "rr": "ற்ற", "tth": "த்த", "ddh": "த்த", "cch": "ச்ச",
    # The plural ending, as in avargal and neengal. "kal" stays கல்.
    "gal": "கள", "ngal": "ங்கள",
}

# Only at the start of a word.
START = {"n": "ந", "nj": "ஞ"}

# Common words whose usual spelling does not say which ண, ழ or ந is meant.
STEMS = {
    "vanakk": "வணக்க", "tamil": "தமிழ", "tamizh": "தமிழ", "thamil": "தமிழ", "thamizh": "தமிழ",
    "tamiln": "தமிழ்ந", "tamizhn": "தமிழ்ந", "thamiln": "தமிழ்ந", "thamizhn": "தமிழ்ந", "thann": "தண்ண",
}

HEAD = """\
;; ta-nizho.mim -- Tamil by sound, typed in English letters. Made by make-ta-nizho.py; do not edit.
;; SPDX-License-Identifier: GPL-3.0-or-later

(input-method ta nizho)

(description "Tamil by sound: type vanakkam for வணக்கம்.
Capitals pick the other letter: N ண, L ள, R ற. n- is ந inside a word, q is ஃ.")

(title "த")
"""


def rows(consonants):
    for latin, tamil in consonants.items():
        yield latin, tamil + PULLI
        for vowel, (_, sign) in VOWELS.items():
            yield latin + vowel, tamil + sign


def split(latin, start, inside):
    """Read latin the way m17n does, longest match first. Returns (Tamil before the last piece, its length)."""
    done, entries = "", start
    while True:
        size = next(n for n in range(len(latin), 0, -1) if latin[:n] in entries)
        if size == len(latin):
            return done, size
        done, latin, entries = done + entries[latin[:size]], latin[size:], inside


def fill(entries, start, inside):
    """Give every unfinished spelling its own meaning.

    m17n does not step back: with "tth" listed and "tt" not, "veettu" would leave "tt" in English letters.
    So each beginning of a longer spelling is added, with everything that can follow its last piece.
    """
    entries = dict(entries)
    todo = list(entries)
    while todo:
        latin = todo.pop()
        for end in range(1, len(latin)):
            part = latin[:end]
            if part in entries:
                continue
            done, size = split(part, start, inside)
            last, pieces = part[-size:], start if size == len(part) else inside
            for piece, tamil in pieces.items():
                new = part[:-size] + piece
                # "tt" goes on to "tta" and "tth", not to "ttt": that would never end.
                if piece.startswith(last) and not piece.startswith(last * 2) and new not in entries:
                    entries[new] = done + tamil
                    todo.append(new)
    return entries


def table(name, entries):
    lines = [f'  ("{latin}" "{tamil}")' for latin, tamil in entries.items()]
    return f" ({name}\n" + "\n".join(lines) + ")"


def main():
    vowels = {latin: alone for latin, (alone, _) in VOWELS.items()} | {"q": "ஃ"}
    inside = vowels | dict(rows(CONSONANTS))
    start = vowels | dict(rows(CONSONANTS | START | STEMS))
    start, inside = fill(start, start, inside), fill(inside, inside, inside)
    print(HEAD)
    print("(map")
    print(table("start", start))
    print(table("inside", inside) + ")")
    print("\n(state\n (init\n  (start (shift word)))\n (word\n  (inside)))")


if __name__ == "__main__":
    main()
