#!/usr/bin/env python3
"""Make cities.tsv, the offline list behind Settings > Appearance > "Sun times for".

    make-cities.py GEONAMES_DIR OUT
        GEONAMES_DIR holds cities15000.txt, admin1CodesASCII.txt and countryInfo.txt from
        https://download.geonames.org/export/dump/ (cities15000.zip unpacked)

Source: GeoNames (https://www.geonames.org), licensed CC BY 4.0. Places with 15,000 or more
people, and some smaller capitals. The list ships in the image so choosing a city sends nothing over the network.

One place per line, most people first, tab-separated:
    name  search  region  country  code  latitude  longitude
search is lower-case ASCII names to match against, separated by "|": the ASCII name, and for
places of a million or more people their other ASCII names of four letters or more (Madras,
Bombay), so old names find them; all-capital codes (airport codes) are left out.
code is the two-letter country code (as in the tz database's zone.tab, so Settings can put the
places of the computer's own country first). Latitude and longitude have two decimals (about 1 km), plenty for sunrise times.
"""
import sys
from pathlib import Path

src, out = Path(sys.argv[1]), Path(sys.argv[2])

regions = {}
for line in (src / "admin1CodesASCII.txt").read_text(encoding="utf-8").splitlines():
    f = line.split("\t")
    if len(f) >= 2:
        regions[f[0]] = f[1]
countries = {}
for line in (src / "countryInfo.txt").read_text(encoding="utf-8").splitlines():
    if line.startswith("#"):
        continue
    f = line.split("\t")
    if len(f) >= 5:
        countries[f[0]] = f[4]


def clean(s):
    return " ".join(s.replace("\t", " ").split())


rows = []
for line in (src / "cities15000.txt").read_text(encoding="utf-8").splitlines():
    f = line.split("\t")
    name, ascii_name, alternates, lat, lon, cc, admin1, pop = f[1], f[2], f[3], f[4], f[5], f[8], f[10], f[14]
    people = int(pop or 0)
    search = {ascii_name.lower()}
    if people >= 1_000_000:
        for a in alternates.split(","):
            if a.isascii() and any(c.isalpha() for c in a) and 4 <= len(a) <= 40 and not a.isupper():
                search.add(a.lower())
    search.discard(name.lower())
    rows.append((people, clean(name), "|".join(sorted(clean(s) for s in search)), clean(regions.get(f"{cc}.{admin1}", "")),
                 clean(countries.get(cc, cc)), cc, "%.2f" % float(lat), "%.2f" % float(lon)))

rows.sort(key=lambda r: (-r[0], r[1]))
with open(out, "w", encoding="utf-8") as o:
    o.write("# Places with 15,000 or more people and some smaller capitals, from GeoNames (https://www.geonames.org), CC BY 4.0.\n")
    o.write("# Made by desktop/wallpapers/dynamic/make-cities.py. name, search, region, country, code, latitude, longitude\n")
    for r in rows:
        o.write("\t".join(r[1:]) + "\n")
print("%d places" % len(rows))
