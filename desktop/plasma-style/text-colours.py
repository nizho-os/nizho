#!/usr/bin/env python3
"""The colours of a Nizho Plasma style: Breeze's, with the text colours that cannot be read taken from our scheme.

Plasma's bar and popups take their colours from the style, not from the colour scheme. Breeze's grey, green and amber
stand at 2.5:1 to 3.7:1 on its light panels, so "in place" and "needs attention" were hard to read there. A text
colour under 4.5:1 (WCAG 1.4.3) on either background of its part becomes the one of our scheme, a little stronger where that is needed; the others stay.
Run when the image is built: text-colours.py BREEZE-COLORS SCHEME.colors > OUT
"""
import re
import sys

PARTS = ("[Colors:View]", "[Colors:Window]", "[Colors:Header]", "[Colors:Header][Inactive]", "[Colors:Button]", "[Colors:Tooltip]")
TEXT = ("Inactive", "Link", "Negative", "Neutral", "Positive", "Visited")


def luminance(rgb):
    r, g, b = (c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in (v / 255 for v in rgb))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast(a, b):
    a, b = sorted((luminance(a), luminance(b)), reverse=True)
    return (a + 0.05) / (b + 0.05)


def parts(text):
    """{part: {key: (r, g, b)}}"""
    found, part = {}, None
    for line in text.splitlines():
        if line.startswith("["):
            part = found.setdefault(line.strip(), {})
        elif part is not None and (m := re.fullmatch(r"(\w+)=(\d+),(\d+),(\d+)(,\d+)?\s*", line)):
            part[m[1]] = tuple(int(v) for v in m.groups()[1:4])
    return found


def grounds(name, colours):
    # A button's other background is the blue of a pressed one; Nizho's bar and popups draw no such text on it.
    keys = ("BackgroundNormal",) if name == "[Colors:Button]" else ("BackgroundNormal", "BackgroundAlternate")
    return [colours[k] for k in keys if k in colours]


def worst(text, under):
    return min((contrast(text, g) for g in under), default=21)


def pushed(text, under):
    """Our colour; Breeze's panels are a little greyer than our windows, so darker (or lighter) there until it can be read."""
    end = 0 if luminance(under[0]) > 0.18 else 255
    for _ in range(50):
        if worst(text, under) >= 4.5:
            break
        text = tuple(round(c + (end - c) * 0.04) if abs(end - c) > 12 else end for c in text)
    return text


def readable(style, scheme):
    theirs, ours, out, name = parts(style), parts(scheme), [], ""
    for line in style.splitlines():
        if line.startswith("["):
            name = line.strip()
        key = line.split("=")[0]
        # No selection colour in our copy, should Breeze's ever have one: the widgets take their accent from the
        # user's scheme only while it is missing.
        if name == "[Colors:Selection]" and key == "BackgroundNormal":
            continue
        if name in PARTS and key.startswith("Foreground") and key[10:] in TEXT and key in theirs[name] and key in ours.get(name, {}):
            under = grounds(name, theirs[name])
            if worst(theirs[name][key], under) < 4.5:
                line = "%s=%d,%d,%d" % ((key,) + pushed(ours[name][key], under))
        out.append(line)
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    with open(sys.argv[1]) as style, open(sys.argv[2]) as scheme:
        sys.stdout.write(readable(style.read(), scheme.read()))
