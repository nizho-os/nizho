# Nizho Design System

Version 1.1 (2026-12-07): matches the shipped theme.

How Nizho looks, moves and sounds. The code is the source of truth: where this
file and the files in the implementation map disagree, the code wins and this
file is wrong.

Nizho ships two looks, Light and Dark. The setup asks which one to use and
opens in Dark. The tokens below come from `nizho-shell/nizho-shell-common/src/theme.rs`
(PALETTE_DARK, PALETTE_LIGHT) and the Plasma schemes `desktop/Nizho.colors` and
`desktop/NizhoLight.colors`.

---

## 1. Colors

Neutral graphite in Dark, white and cool grey in Light. The brand green is used
only for small marks.

| Token | Dark | Light | Use |
|---|---|---|---|
| `bg.base` | `#17191D` | `#FFFFFF` | App and window background |
| `bg.raised` | `#1B1D22` | `#F6F7F9` | Views, headerbars |
| `bg.overlay` | `#202329` | `#F2F4F7` | Cards, popovers, inputs |
| `bg.sunken` | `#121418` | `#ECEFF3` | Wells, scrollbar tracks |
| `border.sub` | `#22252B` | `#ECEFF3` | Row separators |
| `border.ui` | `#2A2D34` | `#E3E6EA` | Card and input borders |
| `border.emph` | `#3B3E45` | `#C9D0D9` | Hover borders, scrollbar thumbs |
| `text.hi` | `#F1F1F1` | `#111111` | Primary text |
| `text.lo` | `#A6A6A6` | `#5C5C5C` | Secondary text |
| `text.muted` | `#8C8C8C` | `#737373` | Placeholders, disabled |
| `ok` | `#4DB491` | `#1F7A5C` | Status dot "in place" |
| `secondary` / `info` | `#60A5FA` | `#0F6CBD` | Links, information |
| `danger` | `#FF8074` | `#B42318` | Destructive, errors |
| `warn` | `#FBBF5C` | `#B45309` | Attention |

**Accent.** The default accent is the brand green `#4DB491` (`BRAND_GREEN` in
`theme.rs`, `AccentColor=77,180,145` in the skeleton kdeglobals). Nizho also
builds a blue variant (`NizhoBlue.colors`, `NizhoLightBlue.colors`). GTK apps
follow the accent the user picked in KDE. The `ok` green is a fixed status
color and does not follow the accent.

**Rules.** Text on the accent is `#07080E` in the Dark scheme. The accent is for
small marks, not for labels or large fills. In Light, text-colored greens and
reds are darker than in Dark so they stay readable on white.

## 2. Typography

- **UI:** Inter (set in the skeleton kdeglobals, installed from `rsms-inter-fonts`).
  Body 13px, secondary 12px, meta 10px/600, row title 15px/600, heading 20px/600.
- **Page titles in first-party apps and the setup:** Noto Serif (`.nizho-title`, 30px in `theme.rs`).
- **Technical values:** JetBrains Mono (`.mono`).

## 3. Spacing

`theme.rs` documents a 4px grid. Rows are flat and split by hairlines; cards use
`bg.overlay` with a 1px `border.ui`.

## 4. Corner radius

| Radius | Use |
|---|---|
| 4 | Scrollbars, badges |
| 6 | Loading placeholders |
| 10 | Cards |
| 999 | Pills, toggles, status dots, primary buttons |
| 16 | Plasma panels (Nizho Plasma style, `desktop/plasma-style/`) |

## 5. Shadows

The GTK styles in `theme.rs` use borders, not shadows. The Nizho Plasma style
for panels has a soft shadow.

## 6. Animation

All first-party animation uses ease-out cubic (`nizho-shell/nizho-shell-common/src/motion.rs`).

| Motion | Duration |
|---|---|
| Hover, toggle, small state change | 150 ms |
| Most transitions | 180 ms |
| Things that travel or roll in | 250 ms |
| Setup page exit / enter | 240 ms / 560 ms, parts 70 ms apart |

The apps follow the Reduce motion setting in kdeglobals.

KWin: the wobbly windows and magic lamp effects are off by default and the scale
effect is on (`/etc/skel/.config/kwinrc` in the Containerfile). Users can change
this in Plasma Desktop Effects.

## 7. Iconography

The Nizho icon theme is in `desktop/nizho-icons/` (SVG, inherits `breeze-dark`).
Each icon is one clear object with a folded ribbon through it. `scalable/` is used
from 24 px up; `small/` holds simpler drawings without folds for 16 and 22 px.
`desktop/nizho-icons-light/` holds copies with a darker edge for the light look.
Shapes are cut for real: Qt's SVG renderer ignores clip paths.

## 8. Cursor

`NizhoCursor`: a white pointer with a green outline, generated at build. It
inherits `breeze_cursors` for the other shapes.

## 9. Sound

The `Nizho` sound theme is synthesized at build with sox (short sine tones, and a
short noise burst for the screenshot sound). Events: login, notification, error,
screenshot, device added and removed.

## 10. Wallpaper

One default wallpaper per look and accent (Dark, Light, green, blue), 3840×2160.
Each is a nearly flat field with the outline of the Nizho mark in the accent color
and three neutral contour lines around it. No text. Generated at build by
`desktop/wallpapers/make-default.sh`. Dark is the default.

## 11. Logo

- The mark is the ribbon N. The wallpaper and the boot splash are drawn from its outline.
- The boot splash shows the `NIZHO` name and the line `OPERATING SYSTEM`
  (`desktop/plymouth-theme-nizho/nizho.script`).
- Do not stretch or recolor the mark.

## 12. Shell surfaces

- **Top bar:** flat bar at the top of each screen, 36px requested (`BAR_HEIGHT` in
  `system/nizho-layout.js`; the real height follows the font).
- **Dock:** the Ribbon Dock (`desktop/nizho-ribbon-dock/`), which new accounts start with, or Classic: Crystal Dock with the Nizho patch (`desktop/crystal-dock/`). Each is a window of its own.
- **Launcher:** `desktop/plasma-launcher/`.
- **Toggles:** 36×20 with an 18px knob, filled with the accent when on.
- **Primary buttons:** `text.hi` background with `bg.base` text, pill shape.
- **Destructive buttons:** transparent with a `danger` text and outline.

## 13. Boot and login

- **Plymouth:** a point of light traces the mark, then the `NIZHO` name appears.
  A normal boot shows no spinner and no progress bar. System updates show a real
  progress bar. Theme in `desktop/plymouth-theme-nizho/`.
- **SDDM:** `desktop/sddm-theme-nizho/`. Two stages: a lock screen with the
  wallpaper and a large clock, then a sign-in stage with the account picture,
  name and password field. A Light variant is selected when the user picks Light
  in the setup.

## Implementation map

| Layer | File |
|---|---|
| GTK shell tokens | `nizho-shell/nizho-shell-common/src/theme.rs` |
| Plasma scheme | `desktop/Nizho.colors`, `desktop/NizhoLight.colors` (and the Blue variants) |
| Skeleton kdeglobals | written in the Containerfile to `/etc/skel/.config/kdeglobals` |
| Icons | `desktop/nizho-icons/` → `/usr/share/icons/Nizho` |
| Cursor | built in the Containerfile → `/usr/share/icons/NizhoCursor` |
| Sounds | built in the Containerfile → `/usr/share/sounds/Nizho` |
| Boot splash | `desktop/plymouth-theme-nizho/` |
| Login | `desktop/sddm-theme-nizho/` |
| Wallpaper | `desktop/wallpapers/make-default.sh` |

A change to a token starts here, then goes to every layer above.
