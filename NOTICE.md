# Notices

Nizho's own source is licensed under GPL-3.0 (see [LICENSE](LICENSE)). This file lists the
third-party and bundled material and says what the repository can prove about each. Where the
repository holds no record of where something came from, this file says so and does not guess.

## Third-party material in the repository

| Material | Where | Licence | What the repository shows |
|---|---|---|---|
| GeoNames places | `desktop/wallpapers/dynamic/cities.tsv` (installed as `/usr/share/nizho/cities.tsv`) | CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/) | Made by `make-cities.py` from GeoNames (https://www.geonames.org) `cities15000.txt`, `admin1CodesASCII.txt` and `countryInfo.txt`, downloaded 2026-12-21: names, regions, countries and coordinates of places with 15,000 or more people and some smaller capitals. Changes: columns cut, coordinates rounded to two decimals, other names kept only for places of a million or more. GeoNames gives the data "as is", without a promise of accuracy. |
| Crystal Dock | `desktop/crystal-dock/` | GPL-3.0-only, as stated in Fedora's `crystal-dock` package | The repository holds two patches and settings, and no copy of the dock's source. The image build rebuilds Fedora's source package with those patches. See [desktop/crystal-dock/README.md](desktop/crystal-dock/README.md). |
| Phosphor Icons 2.1.1, regular weight | `desktop/plasma-quicksettings/contents/icons/` | MIT, in `LICENSE` beside the icons | The SVG files of the top bar menu, copied without changes from the Phosphor set (https://phosphoricons.com). |
| Phosphor Icons 2.1.1, six icons | `desktop/grub-theme-nizho/icons/`, drawn into the start menu's pictures | MIT, in `PHOSPHOR-LICENSE.txt` beside the icons; the same text is installed as `/usr/share/licenses/nizho-phosphor/LICENSE.txt` | clock, clock-clockwise, clock-counter-clockwise, cpu, hard-drives and windows-logo-fill from the Phosphor set (https://phosphoricons.com), copied without changes. |
| Phosphor Icons, four shapes | `desktop/nizho-ribbon-dock/pictures.cpp` (part of `/usr/bin/nizho-ribbon-dock`) | MIT, in `nizho-shell/nizho-settings/icons/PHOSPHOR-LICENSE.txt`, installed as `/usr/share/licenses/nizho-phosphor/LICENSE.txt` | The path data of caret-left-bold, caret-right-bold, square and check-square-fill from the Phosphor set (https://phosphoricons.com), without changes. |
| Nizho app icons | `desktop/nizho-icons/`, `desktop/nizho-icons-light/` | GPL-3.0, as the rest of the source | Drawn for Nizho with a script that is not in the repository. The Bluetooth mark belongs to Bluetooth SIG. |
| Icons of twelve apps | `apps/first-apps-icons/` (installed as `/usr/share/nizho/first-apps-icons/`) | VLC and OBS Studio GPL-2.0-or-later; Bottles GPL-3.0-only; PDF Arranger and Foliate GPL-3.0-or-later; Audacity GPL-3.0; VSCodium MIT; KeePassXC LGPL-2.0; GIMP and Krita CC BY-SA 4.0; Inkscape CC BY-SA 4.0, and CC BY-SA 3.0 US as its branding page says; Shortwave CC BY-SA 4.0 and GPL-3.0-or-later. Texts in `apps/first-apps-licences/`, installed as `/usr/share/licenses/nizho-first-apps/` | Copied without changes; Krita's file is unpacked. Repository, commit and checksum of each are in `sources.json` in the folder. GIMP's icon is by Aryeom, CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/), not changed. Krita's is by Wolthera van Hövell tot Westerflier and Timothée Giet, CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/), unpacked. Shortwave's file names the GNOME Design Team as creator, in the template data it carries, CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/), not changed. KeePassXC's is by Lorenzo Stella. Inkscape's is by Andrew Michael (Andy) Fitzsimon, CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/), and CC BY-SA 3.0 United States (https://creativecommons.org/licenses/by-sa/3.0/us/) on the project's branding page, not changed. Inkscape and its logo are trademarks held by Software Freedom Conservancy. The names and logos belong to their owners and are shown only to name the apps. The makers have not approved or sponsored Nizho. VLC and the cone logo are trademarks of VideoLAN. OBS Studio and its logo are registered trademarks of Wizards of OBS LLC. |

## Rust crates built into Nizho's programs

`qrcodegen` 1.8.0 (MIT, Project Nayuki) draws the code on the Share page of Settings. Cargo
fetches it from crates.io; the lock file records its checksum. No copy is stored here.

## Installed from Fedora packages, not bundled

The image build installs these with `dnf`. No font file is stored in this repository. The licence
column is the licence field of each Fedora package, read from the package sources on
src.fedoraproject.org (rawhide branch) on 2026-11-10. The version a given image installs can
differ, and its own package metadata is the authority.

| Font | Fedora package | Licence field |
|---|---|---|
| Inter | `rsms-inter-fonts` | OFL-1.1 |
| JetBrains Mono | `jetbrains-mono-fonts` | OFL-1.1 |
| Liberation Sans, Serif and Mono | `liberation-sans-fonts`, `liberation-serif-fonts`, `liberation-mono-fonts` (source package `liberation-fonts`) | OFL-1.1-RFN |
| Carlito | `google-carlito-fonts` | OFL-1.1 |
| Caladea | `google-crosextra-caladea-fonts` | Apache-2.0 |

The image also contains the rest of the Fedora and KDE packages it installs. Each keeps its own
licence, recorded in its package.

## Made by the build

These are generated when the image is built, so the repository holds the recipe and no asset file.

| Asset | How it is made |
|---|---|
| Nizho sound theme | Synthesised with `sox` from sine tones and noise in the [Containerfile](Containerfile). No recording is used. |
| Blue-accent, login and lock wallpapers | Drawn by [desktop/wallpapers/make-default.sh](desktop/wallpapers/make-default.sh) during the build. |
| Start menu pictures, with words in Inter (`rsms-inter-vf-fonts`, OFL-1.1) and the icons listed above, and `sans.pf2`, the same Inter converted for GRUB (also OFL-1.1) | Drawn by [desktop/grub-theme-nizho/make-theme.py](desktop/grub-theme-nizho/make-theme.py) during the build. |
| Green desktop wallpapers, one per screen shape | Cut by [desktop/wallpapers/make-ribbon.sh](desktop/wallpapers/make-ribbon.sh) during the build from the two pictures in `desktop/wallpapers/ribbon-*.png`. |
| Small Trash icons in Nizho's icon folders | Copied during the build from Fedora's Breeze icon package, which keeps its own licence. |

## Mixed licence metadata

The repository is GPL-3.0, and most Plasma component metadata files say `GPL-3.0-or-later`.
Two component metadata files say MIT:

- `desktop/sddm-theme-nizho/metadata.desktop` (`License=MIT`)
- `desktop/kwin-scripts/nizho-showdesktop/metadata.json` (`"License": "MIT"`)

The repository does not record whether that is intended. Until the owner decides, both
statements stand as written in those files.

## Origin not recorded

For each item below, the origin is not recorded in the repository: no file names its author,
source or licence. These are open items for the owner.

| Asset | Where | Open question |
|---|---|---|
| Tour video | `media/nizho-tour.mp4` in [nizho-os/nizhoweb](https://github.com/nizho-os/nizhoweb) | Origin not recorded in the repository. Who made it, and from which footage. |
| Music and sound in the tour video | inside `media/nizho-tour.mp4` in [nizho-os/nizhoweb](https://github.com/nizho-os/nizhoweb) | Origin not recorded in the repository. Its source and licence. |
| DP1 screenshots | `assets/screenshots/dp1/` | Origin not recorded in the repository beyond [docs/DP2.md](docs/DP2.md), which says they were captured live on 2026-07-11. They are ArkaOS-era captures. |
| Wordmarks and marks | `assets/branding/nizho-wordmark*.svg`, `assets/branding/nizho-mark*.png` | Origin not recorded in the repository. The commit history says they were drawn for Nizho, and no file states the author or the tools. |
| Logo images used by the boot splash and login screen | `desktop/plymouth-theme-nizho/logo-src.png`, `desktop/sddm-theme-nizho/logo-*.png` | Origin not recorded in the repository. |
| Website and README images | `img/` in [nizho-os/nizhoweb](https://github.com/nizho-os/nizhoweb), `assets/branding/*.svg`, `assets/bar.gif` | Origin not recorded in the repository. |

No licence is claimed here for anything in this last table.
