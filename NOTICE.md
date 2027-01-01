# Notices

Nizho's own source is licensed under GPL-3.0 (see [LICENSE](LICENSE)). This file lists the
third-party and bundled material and says what the repository can prove about each. Where the
repository holds no record of where something came from, this file says so and does not guess.

## Third-party material in the repository

| Material | Where | Licence | What the repository shows |
|---|---|---|---|
| GeoNames places | `desktop/wallpapers/dynamic/cities.tsv` (installed as `/usr/share/nizho/cities.tsv`) | CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/) | Made by `make-cities.py` from GeoNames (https://www.geonames.org) `cities15000.txt`, `admin1CodesASCII.txt` and `countryInfo.txt`, downloaded 2026-12-21: names, regions, countries and coordinates of places with 15,000 or more people and some smaller capitals. Changes: columns cut, coordinates rounded to two decimals, other names kept only for places of a million or more. GeoNames gives the data "as is", without a promise of accuracy. |
| noble ciphers, curves and hashes 2.5.0 (Paul Miller), and x25519-dalek 3.0.0 with curve25519-dalek 5.1.0 | `nizho-shell/nizho-send-page/web/page.js` (built from the pinned npm packages by `web/build.sh`, and sent to the phone by *Phone Transfer*); the two Rust crates are compiled into `nizho-send-page` | MIT (noble); BSD-3-Clause (dalek) | The licence texts are in `nizho-shell/nizho-send-page/THIRD-PARTY-LICENSES.txt`, copied from the packages. `page.js` carries the noble-ciphers and noble-curves notices at its end. The image installs that file as `/usr/share/licenses/nizho-send-page/THIRD-PARTY-LICENSES.txt`. |
| Parts of quickie-core at commit `ebe60cb` (aarmn), and Google's message definitions for Quick Share | `nizho-shell/nizho-send-quick/`, compiled into `nizho-send-quick` and *Phone Transfer* only when the image is built with `NIZHO_QUICK_SHARE=1`, as the test images are | MIT (quickie-core, which offers MIT or Apache-2.0); Apache-2.0 (the definitions) | `nizho-shell/nizho-send-quick/NOTICE.md` lists what was taken and what was changed. The licence texts are in `THIRD-PARTY-LICENSES.txt` beside it. Such an image has both files in `/usr/share/licenses/nizho-send-quick/`. |
| Crystal Dock | `desktop/crystal-dock/` | GPL-3.0-only, as stated in Fedora's `crystal-dock` package | The repository holds two patches and settings, and no copy of the dock's source. The image build rebuilds Fedora's source package with those patches. See [desktop/crystal-dock/README.md](desktop/crystal-dock/README.md). |
| KDE Plasma's desktop (plasma-desktop) | `desktop/plasma-desktop-edit/main.qml.patch` | GPL-2.0-or-later, as stated in the file's header | A patch with a few lines of Plasma's `containments/desktop/package/contents/ui/main.qml` around our changes. The repository holds no copy of the file. The image build applies the patch to a copy of the installed package. |
| Phosphor Icons 2.1.1, regular weight | `desktop/plasma-quicksettings/contents/icons/` | MIT, in `LICENSE` beside the icons | The SVG files of the top bar menu, copied without changes from the Phosphor set (https://phosphoricons.com). |
| Phosphor Icons 2.1.1, regular weight, five icons | `desktop/plasma-launcher/contents/icons/` | MIT, in `LICENSE` beside the icons | The search sign and the four signs at the foot of the launcher, copied without changes from the Phosphor set (https://phosphoricons.com). |
| Phosphor Icons, four shapes | `desktop/nizho-ribbon-dock/pictures.cpp` (part of `/usr/bin/nizho-ribbon-dock`) | MIT, in `nizho-shell/nizho-settings/icons/PHOSPHOR-LICENSE.txt`, installed as `/usr/share/licenses/nizho-phosphor/LICENSE.txt` | The path data of caret-left-bold, caret-right-bold, square and check-square-fill from the Phosphor set (https://phosphoricons.com), without changes. |
| Phosphor Icons 2.1.1, seven icons | `desktop/grub-theme-nizho/icons/`, drawn into the start menu's pictures | MIT, in `PHOSPHOR-LICENSE.txt` beside the icons; the same text is installed as `/usr/share/licenses/nizho-phosphor/LICENSE.txt` | clock, clock-clockwise, clock-counter-clockwise, cpu, hard-drives, monitor and windows-logo-fill from the Phosphor set (https://phosphoricons.com), copied without changes. |
| Phosphor Icons 2.1.1, regular weight and four filled shapes | `desktop/plasma-ribbon-common/Icons.js` and `desktop/nizho-icons/scalable/apps/nizho-widget-*.svg` | MIT, in `nizho-shell/nizho-settings/icons/PHOSPHOR-LICENSE.txt`, installed as `/usr/share/licenses/nizho-phosphor/LICENSE.txt` | The path data of the desktop widgets' icons from the Phosphor set (https://phosphoricons.com), without changes; in the ten app list icons they are drawn on a card. |
| Phosphor Icons 2.1.1, regular weight | `nizho-shell/nizho-send/icons/` and `nizho-shell/nizho-settings/icons/hicolor/` | MIT, in `LICENSE` and `PHOSPHOR-LICENSE.txt` beside them, installed as `/usr/share/licenses/nizho-phosphor/LICENSE.txt` | The icons of Phone Transfer are copied without changes from the Phosphor set (https://phosphoricons.com). In Settings the path data is unchanged; `nizho-ring-symbolic.svg` there is Nizho's own. |
| Nizho app icons | `desktop/nizho-icons/`, `desktop/nizho-icons-light/` | GPL-3.0, as the rest of the source | Drawn for Nizho with a script that is not in the repository. The Bluetooth mark belongs to Bluetooth SIG. |
| Icons of twelve apps | `apps/first-apps-icons/` (installed as `/usr/share/nizho/first-apps-icons/`) | VLC and OBS Studio GPL-2.0-or-later; Bottles GPL-3.0-only; PDF Arranger and Foliate GPL-3.0-or-later; Audacity GPL-3.0; VSCodium MIT; KeePassXC LGPL-2.0; GIMP and Krita CC BY-SA 4.0; Inkscape CC BY-SA 4.0, and CC BY-SA 3.0 US as its branding page says; the Xournal++ icon CC BY-SA 4.0. Texts in `apps/first-apps-licences/`, installed as `/usr/share/licenses/nizho-first-apps/` | Copied without changes; Krita's file is unpacked. Repository, commit and checksum of each are in `sources.json` in the folder. GIMP's icon is by Aryeom, CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/), not changed. Krita's is by Wolthera van Hövell tot Westerflier and Timothée Giet, CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/), unpacked. Xournal++'s is by Luya Tshimbalanga, CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/), not changed. KeePassXC's is by Lorenzo Stella. Inkscape's is by Andrew Michael (Andy) Fitzsimon, CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/), and CC BY-SA 3.0 United States (https://creativecommons.org/licenses/by-sa/3.0/us/) on the project's branding page, not changed. Inkscape and its logo are trademarks held by Software Freedom Conservancy. The names and logos belong to their owners and are shown only to name the apps. The makers have not approved or sponsored Nizho. VLC and the cone logo are trademarks of VideoLAN. OBS Studio and its logo are registered trademarks of Wizards of OBS LLC. |
| Doto | `desktop/fonts/doto/` (font `Doto.ttf`, licence `OFL.txt`) | SIL Open Font License 1.1 | Copyright 2024 The Doto Project Authors, <https://github.com/oliverlalan/Doto>. `Doto.ttf` is stored unmodified. `NizhoDot.ttf` is a modified version of it under the same licence: weight 900 and round dots pinned, and renamed "Nizho Dot", generated by [desktop/fonts/doto/make-static.py](desktop/fonts/doto/make-static.py). The image installs both to `/usr/share/fonts/nizho-doto/` with the licence text in `/usr/share/licenses/nizho-doto/`. |
| Departure Mono | `desktop/fonts/departure-mono/` (font `DepartureMono-Regular.otf`, licence `OFL.txt`, `SOURCE`) | SIL Open Font License 1.1 | Copyright 2022-2024 Helena Zhang, <https://github.com/rektdeckard/departure-mono>, release 1.500. The font is stored unmodified; the release URL and sha256 are in `SOURCE`. The image installs it to `/usr/share/fonts/nizho-departure-mono/` with the licence text in `/usr/share/licenses/nizho-departure-mono/`. |
| Departure Mono cells | `desktop/plasma-dot-common/DotFont.js` | SIL Open Font License 1.1 | Generated by [make-glyphs.py](desktop/plasma-dot-common/make-glyphs.py) from Departure Mono above: for each character, the lit cells of its 7 x 14 pixel grid. A derived work under the same licence; the header carries the font's copyright line and points to `desktop/fonts/departure-mono/OFL.txt`. The font's licence states no Reserved Font Name. |
| pixelarticons | `desktop/nizho-icons-dot/glyphs/` and `desktop/plasma-dot-common/icons/` (23 icon glyphs and 15 widget glyphs from `pixelarticons` 2.4.2, `LICENSE`, `SOURCE`) | MIT | Copyright (c) 2019 Gerrit Halfmann. The SVGs are stored unmodified; the source URL and package integrity are in `glyphs/SOURCE`. [desktop/nizho-icons-dot/make-dot-icons.py](desktop/nizho-icons-dot/make-dot-icons.py) draws them onto tiles as the `Nizho-Dot` and `Nizho-Dot-Dark` icon themes. The image installs the licence text to `/usr/share/licenses/nizho-icons-dot/`. |
| App Library's lead picture and ten logos | `icons/lead/` and `icons/apps/` in [nizho-os/app-library](https://github.com/nizho-os/app-library), installed as `/usr/share/nizho-capsule/icons/lead` and `icons/apps` | Licences per file in `sources.json`, `SOURCE.txt` and `licences/` beside them | The lead picture shows a GIMP window with "ZeMarmot" by Aryeom (illustration CC BY-SA 4.0, https://creativecommons.org/licenses/by-sa/4.0/), saved as JPEG and cropped by the app. The names and logos belong to their owners. |

## Rust crates built into Nizho's programs

`qrcodegen` 1.8.0 (MIT, Project Nayuki) draws the code on the Share page of Settings. Cargo
fetches it from crates.io; the lock file records its checksum. No copy is stored here.

## Installed from Fedora packages, not bundled

The image build installs these with `dnf`. No file of these fonts is stored in this repository. The licence
column is the licence field of each Fedora package, read from the package sources on
src.fedoraproject.org (rawhide branch) on 2026-11-10 (the Geist row: read on 2026-12-19). The version a given image installs can
differ, and its own package metadata is the authority.

| Font | Fedora package | Licence field |
|---|---|---|
| Inter | `rsms-inter-fonts` | OFL-1.1 |
| JetBrains Mono | `jetbrains-mono-fonts` | OFL-1.1 |
| Liberation Sans, Serif and Mono | `liberation-sans-fonts`, `liberation-serif-fonts`, `liberation-mono-fonts` (source package `liberation-fonts`) | OFL-1.1-RFN |
| Carlito | `google-carlito-fonts` | OFL-1.1 |
| Caladea | `google-crosextra-caladea-fonts` | Apache-2.0 |
| Geist, Geist Mono | `vercel-geist-fonts`, `vercel-geist-mono-fonts` (source package `vercel-geist-fonts`) | OFL-1.1 |

The image also contains the rest of the Fedora and KDE packages it installs. Each keeps its own
licence, recorded in its package.

## Made by the build

These are generated when the image is built, so the repository holds the recipe and no asset file.

| Asset | How it is made |
|---|---|
| Nizho sound theme | Synthesised with `sox` from sine tones and noise in the [Containerfile](Containerfile). No recording is used. |
| Blue-accent, login and lock wallpapers | Drawn by [desktop/wallpapers/make-default.sh](desktop/wallpapers/make-default.sh) during the build. |
| Start menu pictures, with words in Inter (`rsms-inter-vf-fonts`, OFL-1.1) and the icons listed above, and `sans.pf2`, the same Inter converted for GRUB (also OFL-1.1) | Drawn by [desktop/grub-theme-nizho/make-theme.py](desktop/grub-theme-nizho/make-theme.py) during the build. |
| Dot wallpapers | Drawn by [desktop/wallpapers/make-dot.py](desktop/wallpapers/make-dot.py) during the build. No picture is used. |
| Dot icon themes and `desktop/plasma-dot-common/DotGlyphs.js` | Generated from the pixelarticons glyphs listed above. |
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
