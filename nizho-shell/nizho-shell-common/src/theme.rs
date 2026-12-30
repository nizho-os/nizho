//! Shared Nizho design system — single source of truth for the shell's look.
//!
//! GTK4 CSS quirks this works around:
//!   - no `var(--x)`        → palette via `@define-color`
//!   - no `backdrop-filter` → near-opaque solid panels instead of blur
//!   - no `text-transform`  → uppercase labels in Rust before display
//!   - no per-glyph emoji   → symbolic icon-theme names, recolored via `color:`
//!
//! Every component prepends [`TOKENS`] to its own CSS so colors stay consistent.
//! Spacing follows a strict 4px grid; radii: 4 / 6 / 10 / 14; one shadow direction.

/// Palette for the Dark look: neutral graphite, matching the Nizho Dark
/// Plasma colour scheme (Nizho.colors).
pub const PALETTE_DARK: &str = "
@define-color bg_base    #17191d;
@define-color bg_raised  #1b1d22;
@define-color bg_overlay #202329;
@define-color bg_sunken  #121418;
@define-color border_sub  #22252b;
@define-color border_ui   #2a2d34;
@define-color border_emph #3b3e45;
@define-color text_hi    #f1f1f1;
@define-color text_lo    #a6a6a6;
@define-color text_muted #8c8c8c;
@define-color ok         #4db491;
@define-color seg_on     #202329;
@define-color bg_side    #131518;
@define-color bg_field   #1c1f24;
@define-color field_edge #767b83;
@define-color row_hover  rgba(255,255,255,0.04);
@define-color row_sel    rgba(255,255,255,0.075);
@define-color secondary  #60a5fa;
@define-color danger     #ff8074;
@define-color warn       #fbbf5c;
@define-color info       #60a5fa;
";

/// Palette for the Light look, matching NizhoLight.colors. Text-coloured
/// greens are darker than the brand green so they stay readable on white.
pub const PALETTE_LIGHT: &str = "
@define-color bg_base    #ffffff;
@define-color bg_raised  #f6f7f9;
@define-color bg_overlay #f2f4f7;
@define-color bg_sunken  #eceff3;
@define-color border_sub  #eceff3;
@define-color border_ui   #e3e6ea;
@define-color border_emph #c9d0d9;
@define-color text_hi    #111111;
@define-color text_lo    #5c5c5c;
@define-color text_muted #737373;
@define-color ok         #1f7a5c;
@define-color seg_on     #ffffff;
@define-color bg_side    #f4f5f7;
@define-color bg_field   #e9ecf0;
@define-color field_edge #868c94;
@define-color row_hover  rgba(0,0,0,0.035);
@define-color row_sel    rgba(0,0,0,0.065);
@define-color secondary  #0f6cbd;
@define-color danger     #b42318;
@define-color warn       #b45309;
@define-color info       #0f6cbd;
";

/// Base widget styling shared by every shell surface (uses a PALETTE_*).
/// Prepend to a component's local CSS: `format!("{}{}", theme::TOKENS, LOCAL)`.
pub const TOKENS: &str = "
/* ── base surfaces ───────────────────────────────────── */
window { background-color: @bg_base; color: @text_hi; }
.surface-transparent { background: transparent; }

/* scrollbars — 4px, sunken track, emph thumb */
scrollbar { background: transparent; }
scrollbar trough { background-color: @bg_sunken; border-radius: 4px; min-width: 4px; min-height: 4px; }
scrollbar slider { background-color: @border_emph; border-radius: 4px; min-width: 4px; min-height: 4px; }
scrollbar slider:hover { background-color: @text_muted; }

/* ── shared primitives ───────────────────────────────── */
.card {
    background-color: @bg_overlay;
    border: 1px solid @border_ui;
    border-radius: 10px;
}
.row-flat {
    background: transparent;
    border-bottom: 1px solid @border_sub;
}

/* status dots: `ok` is a fixed status green, it does not follow the accent */
.dot { min-width: 6px; min-height: 6px; border-radius: 999px; }
.dot-ok   { background-color: @ok; }
.dot-warn { background-color: @warn; }
.dot-off  { background-color: @text_muted; }

/* badges — small, neutral (the accent is for small marks, not labels) */
.badge {
    font-size: 10px; font-weight: 600;
    padding: 2px 7px; border-radius: 4px;
    background-color: @bg_sunken; color: @text_lo;
}
.badge-foss { background-color: alpha(@info, 0.12); color: @info; }

/* loading placeholder (see motion::skeleton_block) */
.skeleton { background: @bg_overlay; border-radius: 6px; }

/* mono helper for technical values / logs */
.mono { font-family: 'JetBrains Mono', monospace; }

/* label scale */
.label-xs    { font-size: 10px; font-weight: 600; color: @text_muted; }
.label-meta  { font-size: 12px; color: @text_lo; }
.label-body  { font-size: 13px; color: @text_hi; }
.label-row   { font-size: 15px; font-weight: 600; color: @text_hi; }
.label-head  { font-size: 20px; font-weight: 600; color: @text_hi; }

/* toggle — 38x22 (36x20 plus the hairline), smooth */
.nizho-toggle { min-width: 36px; min-height: 20px; border-radius: 999px; background-color: @bg_sunken; border: 1px solid @border_ui; }
.nizho-toggle:checked { background-color: @accent; border-color: @accent; }
.nizho-toggle slider { min-width: 18px; min-height: 18px; border-radius: 999px; background: #ffffff; margin: 1px; }
/* the Adwaita switch matches: 38x22 with an 18px knob */
switch { min-width: 38px; min-height: 22px; margin: 0; padding: 0; }
switch slider { min-width: 18px; min-height: 18px; margin: 1px; }

/* ── Nizho page language (same as setup + Privacy dashboard) ──────────
   Serif page titles, flat rows split by hairlines instead of cards, quiet
   ink-coloured buttons instead of bright fills. */
.nizho-title { font-family: 'Noto Serif', serif; font-size: 30px; font-weight: 500; color: @text_hi; }
.nizho-sub   { font-size: 14px; color: @text_lo; }
list.boxed-list {
    background: transparent; box-shadow: none; border-radius: 0;
    border: none; border-top: 1px solid @border_ui; border-bottom: 1px solid @border_ui;
}
list.boxed-list > row { background: transparent; border-radius: 0; border-bottom: 1px solid @border_sub; }
list.boxed-list > row:last-child { border-bottom: none; }
list.boxed-list > row:hover { background-color: alpha(@text_hi, 0.04); }
preferencesgroup > box > box > box > label.heading,
preferencesgroup .heading { font-size: 13px; font-weight: 600; color: @text_lo; }
button.suggested-action, button.pill.suggested-action {
    background-color: @text_hi; color: @bg_base; box-shadow: none; border-radius: 999px;
}
button.suggested-action:hover { background-color: alpha(@text_hi, 0.85); }
button.destructive-action { background-color: transparent; color: @danger; box-shadow: inset 0 0 0 1px alpha(@danger, 0.5); }
";

/// libadwaita named-color overrides — repaints Adwaita apps (Settings,
/// Dashboard) in the Nizho palette. Adwaita resolves these names internally,
/// so overriding them is the supported way to re-skin without fighting the
/// stylesheet. The accent tokens come from [`accent_tokens`] (brand green unless
/// the user picked another KDE accent); everything else stays neutral.
pub const ADW_OVERRIDES: &str = "
@define-color window_bg_color    #17191d;
@define-color window_fg_color    #f1f1f1;
@define-color view_bg_color      #1b1d22;
@define-color view_fg_color      #f1f1f1;
@define-color headerbar_bg_color #17191d;
@define-color headerbar_fg_color #f1f1f1;
@define-color sidebar_bg_color   #121418;
@define-color sidebar_fg_color   #f1f1f1;
@define-color card_bg_color      #202329;
@define-color card_fg_color      #f1f1f1;
@define-color dialog_bg_color    #1b1d22;
@define-color popover_bg_color   #202329;
@define-color popover_fg_color   #f1f1f1;
@define-color destructive_color  #ff8074;
@define-color destructive_bg_color #e5484d;
@define-color destructive_fg_color #ffffff;
@define-color borders            #2a2d34;
";

/// libadwaita overrides for the Light look.
pub const ADW_OVERRIDES_LIGHT: &str = "
@define-color window_bg_color    #ffffff;
@define-color window_fg_color    #111111;
@define-color view_bg_color      #ffffff;
@define-color view_fg_color      #111111;
@define-color headerbar_bg_color #f6f7f9;
@define-color headerbar_fg_color #111111;
@define-color sidebar_bg_color   #f6f7f9;
@define-color sidebar_fg_color   #111111;
@define-color card_bg_color      #f6f7f9;
@define-color card_fg_color      #111111;
@define-color dialog_bg_color    #ffffff;
@define-color popover_bg_color   #ffffff;
@define-color popover_fg_color   #111111;
@define-color destructive_color  #b42318;
@define-color destructive_bg_color #c42b1c;
@define-color destructive_fg_color #ffffff;
@define-color borders            #e3e6ea;
/* libadwaita fades secondary text to 55 %, which is 4.2:1 on white; 4.5:1 is the least that is asked for. */
:root { --dim-opacity: 63%; }
/* and draws the keyboard ring at half strength, 2.2:1 on white; 3:1 is the least. */
window *:focus-visible, window entry:focus-within, window spinbutton:focus-within { outline-color: @accent_color; }
";

// ── Accent: follow the user's KDE accent, brand green by default ───────────

/// An sRGB colour.
pub type Rgb = (u8, u8, u8);

/// The Nizho brand green, used when the user has not picked another accent.
pub const BRAND_GREEN: Rgb = (77, 180, 145);

/// The darkest-contrast surface text can sit on in each look (bg_overlay in
/// dark, bg_sunken in light); text-role colours are checked against these.
pub const WORST_DARK: Rgb = (0x20, 0x23, 0x29);
pub const WORST_LIGHT: Rgb = (0xec, 0xef, 0xf3);
const INK: Rgb = (0x07, 0x08, 0x0e);
const WHITE: Rgb = (0xff, 0xff, 0xff);
/// Text-role colours must reach this contrast against the look's base.
pub const MIN_TEXT_CONTRAST: f64 = 4.5;
/// How long to wait after the last change before reloading the stylesheet.
pub const DEBOUNCE_MS: u64 = 200;

pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

pub fn parse_hex(s: &str) -> Option<Rgb> {
    let h = s.trim().strip_prefix('#')?;
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some(((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

/// `r,g,b` (0-255) or `#rrggbb`.
fn parse_color(s: &str) -> Option<Rgb> {
    let s = s.trim();
    if s.starts_with('#') {
        return parse_hex(s);
    }
    let mut it = s.split(',').map(|p| p.trim().parse::<u8>());
    let (r, g, b) = (it.next()?.ok()?, it.next()?.ok()?, it.next()?.ok()?);
    if it.next().is_some() {
        return None;
    }
    Some((r, g, b))
}

/// The accent the user chose in KDE: `[General] AccentColor`, else the
/// selection colour `[Colors:Selection] BackgroundNormal`. None means the
/// caller uses [`BRAND_GREEN`]. A present-but-malformed AccentColor counts as
/// missing.
pub fn accent_from_kdeglobals(text: &str) -> Option<Rgb> {
    let (accent, selection) = kde_colors(text);
    accent.or(selection)
}

/// (`[General] AccentColor`, `[Colors:Selection] BackgroundNormal`), each None
/// when missing or malformed.
fn kde_colors(text: &str) -> (Option<Rgb>, Option<Rgb>) {
    let (mut accent, mut selection) = (None, None);
    let mut section = "";
    for line in text.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix('[') {
            section = rest.strip_suffix(']').unwrap_or("");
        } else if let Some((k, v)) = line.split_once('=') {
            match (section, k.trim()) {
                ("General", "AccentColor") => accent = parse_color(v),
                ("Colors:Selection", "BackgroundNormal") => selection = parse_color(v),
                _ => {}
            }
        }
    }
    (accent, selection)
}

/// Whether the desktop's colours are light ones, from the window colour in kdeglobals: what is on the screen, also
/// after a change in System Settings or a switch that was cut off. None when the file does not say.
pub fn is_light_scheme(kdeglobals: &str) -> Option<bool> {
    let mut in_window = false;
    for line in kdeglobals.lines().map(str::trim) {
        if line.starts_with('[') {
            in_window = line == "[Colors:Window]";
        } else if let Some(v) = line.strip_prefix("BackgroundNormal=").filter(|_| in_window) {
            return parse_color(v).map(|c| luminance(c) > 0.18);
        }
    }
    None
}

fn lin(c: u8) -> f64 {
    let c = c as f64 / 255.0;
    if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn luminance(c: Rgb) -> f64 {
    0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
}

/// WCAG contrast ratio, 1.0 to 21.0.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn to_hsl(c: Rgb) -> (f64, f64, f64) {
    let (r, g, b) = (c.0 as f64 / 255.0, c.1 as f64 / 255.0, c.2 as f64 / 255.0);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let l = (mx + mn) / 2.0;
    if mx == mn {
        return (0.0, 0.0, l);
    }
    let d = mx - mn;
    let s = if l > 0.5 { d / (2.0 - mx - mn) } else { d / (mx + mn) };
    let h = if mx == r { (g - b) / d + if g < b { 6.0 } else { 0.0 } } else if mx == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    (h * 60.0, s, l)
}

fn from_hsl(h: f64, s: f64, l: f64) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let q = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    (q(r), q(g), q(b))
}

/// Move the lightness of `c` by `delta` (hue and saturation kept).
fn shift_lightness(c: Rgb, delta: f64) -> Rgb {
    let (h, s, l) = to_hsl(c);
    from_hsl(h, s, (l + delta).clamp(0.0, 1.0))
}

/// A text-role version of `c`: the same hue, with lightness moved (lighter on
/// a dark base, darker on a light one) only as far as needed to reach
/// [`MIN_TEXT_CONTRAST`] against `bg`.
pub fn text_role(c: Rgb, bg: Rgb, dark: bool) -> Rgb {
    let (h, s, l0) = to_hsl(c);
    let mut cur = c;
    let mut l = l0;
    while contrast(cur, bg) < MIN_TEXT_CONTRAST {
        l += if dark { 0.005 } else { -0.005 };
        if !(0.0..=1.0).contains(&l) {
            return if dark { WHITE } else { (0, 0, 0) };
        }
        cur = from_hsl(h, s, l);
    }
    cur
}

/// OKLCH to sRGB, chroma reduced until the colour is inside the gamut.
pub fn oklch(l: f64, c: f64, h_deg: f64) -> Rgb {
    let h = h_deg.to_radians();
    let to = |c: f64| -> Option<(f64, f64, f64)> {
        let (a, b) = (c * h.cos(), c * h.sin());
        let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
        let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
        let s_ = l - 0.0894841775 * a - 1.2914855480 * b;
        let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
        let r = 4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3;
        let g = -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3;
        let bl = -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3;
        let ok = |v: f64| (-0.0005..=1.0005).contains(&v);
        if ok(r) && ok(g) && ok(bl) { Some((r, g, bl)) } else { None }
    };
    let mut ch = c;
    let lin = loop {
        if let Some(v) = to(ch) { break v; }
        ch -= 0.001;
        if ch <= 0.0 { break to(0.0).unwrap_or((l, l, l)); }
    };
    let enc = |v: f64| {
        let v = v.clamp(0.0, 1.0);
        let e = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (e * 255.0).round() as u8
    };
    (enc(lin.0), enc(lin.1), enc(lin.2))
}

/// Nizho's own accent choices: one perceptual weight (OKLCH L 0.66, C 0.12 in
/// dark), eight hues. Green is the brand colour, kept exactly.
pub const PRESET_HUES: [(&str, f64); 7] =
    [("teal", 195.0), ("blue", 250.0), ("indigo", 280.0), ("purple", 315.0), ("pink", 355.0), ("red", 25.0), ("orange", 55.0)];

/// The curated accent list shared with the shell scripts: `name #rrggbb` per line
/// (also installed as /usr/share/nizho/accents.list).
pub const ACCENT_LIST: &str = include_str!("../accents.list");

/// The shared list, parsed: (name, colour) in file order.
pub fn listed_accents() -> Vec<(&'static str, Rgb)> {
    ACCENT_LIST
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            Some((it.next()?, parse_hex(it.next()?)?))
        })
        .collect()
}

/// The 8 curated accents as (name, colour): brand green, then the seven hues.
pub fn presets() -> Vec<(&'static str, Rgb)> {
    let mut v = vec![("green", BRAND_GREEN)];
    v.extend(PRESET_HUES.iter().map(|(n, h)| (*n, oklch(0.66, 0.12, *h))));
    v
}

/// Black-ish or white, whichever reads better on `bg`.
fn on_color(bg: Rgb) -> Rgb {
    if contrast(INK, bg) >= contrast(WHITE, bg) { INK } else { WHITE }
}

/// The five accent tokens for one look, as `@define-color` lines. The brand
/// green reproduces the hand-tuned values the shell shipped with; any other
/// accent is derived (text-role tokens lightened or darkened to 4.5:1 against
/// the look's base background, `accent_bg_color` kept as picked).
pub fn accent_tokens(rgb: Rgb, dark: bool) -> String {
    let (accent, dim, color, bg, fg) = if rgb == BRAND_GREEN {
        let g = |s: &str| parse_hex(s).unwrap();
        if dark {
            (g("#4db491"), g("#0e8f5d"), g("#3ddc97"), g("#4db491"), g("#07080e"))
        } else {
            (g("#1f7a5c"), g("#0b6e4b"), g("#1f7a5c"), g("#4db491"), g("#07080e"))
        }
    } else {
        let base = if dark { WORST_DARK } else { WORST_LIGHT };
        let accent = text_role(rgb, base, dark);
        let color = if dark { text_role(shift_lightness(rgb, 0.08), base, dark) } else { accent };
        let dim = shift_lightness(accent, if dark { -0.2 } else { -0.07 });
        (accent, dim, color, rgb, on_color(rgb))
    };
    format!(
        "@define-color accent     {};\n@define-color accent_dim {};\n@define-color accent_color       {};\n@define-color accent_bg_color    {};\n@define-color accent_fg_color    {};\n",
        hex(accent), hex(dim), hex(color), hex(bg), hex(fg)
    )
}

fn config_dir() -> Option<std::path::PathBuf> {
    Some(match std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        Some(d) => std::path::PathBuf::from(d),
        None => std::path::PathBuf::from(std::env::var_os("HOME")?).join(".config"),
    })
}

pub fn kdeglobals_path() -> Option<std::path::PathBuf> {
    Some(config_dir()?.join("kdeglobals"))
}

/// Pick the accent from kdeglobals texts: the user's AccentColor, then a
/// system one (`$XDG_CONFIG_DIRS`), then the user's selection colour, then the
/// system's. None means the caller uses [`BRAND_GREEN`].
pub fn pick_accent(user: Option<&str>, system: &[String]) -> Option<Rgb> {
    let u = user.map(kde_colors);
    let sys: Vec<_> = system.iter().map(|t| kde_colors(t)).collect();
    u.as_ref().and_then(|c| c.0)
        .or_else(|| sys.iter().find_map(|c| c.0))
        .or_else(|| u.as_ref().and_then(|c| c.1))
        .or_else(|| sys.iter().find_map(|c| c.1))
}

fn system_kdeglobals() -> Vec<std::path::PathBuf> {
    let dirs = std::env::var("XDG_CONFIG_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| "/etc/xdg".into());
    dirs.split(':').filter(|d| !d.is_empty()).map(|d| std::path::Path::new(d).join("kdeglobals")).collect()
}

/// The accent to use now: `NIZHO_ACCENT=#rrggbb` (previews, tests), else the
/// user's KDE accent (then the system's), else the brand green.
pub fn resolve_accent() -> Rgb {
    if let Some(c) = std::env::var("NIZHO_ACCENT").ok().and_then(|v| parse_hex(&v)) {
        return c;
    }
    let user = kdeglobals_path().and_then(|p| std::fs::read_to_string(p).ok());
    let system: Vec<String> = system_kdeglobals().iter().filter_map(|p| std::fs::read_to_string(p).ok()).collect();
    pick_accent(user.as_deref(), &system).unwrap_or(BRAND_GREEN)
}

/// Does a directory-monitor event concern kdeglobals or the saved style (`nizho-style`)? For renames the
/// new name arrives as the "other" file.
pub fn event_touches_kdeglobals(file: Option<&str>, other: Option<&str>) -> bool {
    let ours = |n: Option<&str>| n == Some("kdeglobals") || n == Some("nizho-style");
    ours(file) || ours(other)
}

/// Trailing-edge debounce on a caller-supplied millisecond clock.
pub struct Debounce {
    wait: u64,
    last: Option<u64>,
}

impl Debounce {
    pub fn new(wait: u64) -> Self {
        Self { wait, last: None }
    }
    pub fn poke(&mut self, now: u64) {
        self.last = Some(now);
    }
    /// Milliseconds until the debounced action is due; 0 when due or idle.
    pub fn remaining(&self, now: u64) -> u64 {
        self.last.map_or(0, |t| (t + self.wait).saturating_sub(now))
    }
    pub fn clear(&mut self) {
        self.last = None;
    }
}

/// Install the Dark palette and shared tokens as a low-priority base provider.
/// Components still add their own provider on top for local styling.
#[cfg(feature = "gtk")]
pub fn install_base() {
    install(&stylesheet_base_dark(&resolve_accent()), gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION - 1);
}

/// Dark-only libadwaita palette + tokens (kept for callers that force dark).
/// One provider carries everything.
#[cfg(feature = "gtk")]
pub fn install_adw() {
    install(&stylesheet(true, resolve_accent()), gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION - 1);
}

#[cfg(feature = "gtk")]
fn stylesheet_base_dark(accent: &Rgb) -> String {
    format!("{PALETTE_DARK}{}{TOKENS}", accent_tokens(*accent, true))
}


// ── The Dot style: grey, hairlines, dot-matrix type, one signal-orange mark ──────────
// Chosen with `nizho-apply-look --style dot` (saved in ~/.config/nizho-style). It has no accent:
// every accent token is ink, and the only colour is `mark` (signal orange or Nizho green, see [`Mark`]), on the
// selected-row bar and focus marks.
// Palette from arka-design-system's dot mock: bg, surface, sunk, ink, ink2, ink3 and the line.

/// Dot palette, Dark look. Same token names as [`PALETTE_DARK`], so every app keeps working.
pub const DOT_PALETTE_DARK: &str = "
@define-color bg_base    #0a0a0a;
@define-color bg_raised  #141414;
@define-color bg_overlay #141414;
@define-color bg_sunken  #1e1e1e;
@define-color border_sub  rgba(255,255,255,0.14);
@define-color border_ui   rgba(255,255,255,0.14);
@define-color border_emph #6a6a67;
@define-color text_hi    #f2f2f0;
@define-color text_lo    #a4a4a0;
@define-color text_muted #6a6a67;
@define-color ok         #f2f2f0;
@define-color seg_on     #1e1e1e;
@define-color bg_side    #1e1e1e;
@define-color bg_field   #1e1e1e;
@define-color field_edge #6a6a67;
@define-color row_hover  rgba(242,242,240,0.04);
@define-color row_sel    rgba(242,242,240,0.075);
@define-color secondary  #a4a4a0;
@define-color danger     #ff6b66;
@define-color warn       #a4a4a0;
@define-color info       #a4a4a0;
@define-color accent     #f2f2f0;
@define-color accent_dim #a4a4a0;
@define-color accent_color       #f2f2f0;
@define-color accent_bg_color    #f2f2f0;
@define-color accent_fg_color    #0a0a0a;
@define-color window_bg_color    #0a0a0a;
@define-color window_fg_color    #f2f2f0;
@define-color view_bg_color      #141414;
@define-color view_fg_color      #f2f2f0;
@define-color headerbar_bg_color #0a0a0a;
@define-color headerbar_fg_color #f2f2f0;
@define-color sidebar_bg_color   #1e1e1e;
@define-color sidebar_fg_color   #f2f2f0;
@define-color card_bg_color      #141414;
@define-color card_fg_color      #f2f2f0;
@define-color dialog_bg_color    #141414;
@define-color popover_bg_color   #141414;
@define-color popover_fg_color   #f2f2f0;
@define-color destructive_color  #ff6b66;
@define-color destructive_bg_color #c8161e;
@define-color destructive_fg_color #ffffff;
@define-color borders            rgba(255,255,255,0.14);
";

/// Dot palette, Light look.
pub const DOT_PALETTE_LIGHT: &str = "
@define-color bg_base    #eeeeec;
@define-color bg_raised  #f7f7f5;
@define-color bg_overlay #f7f7f5;
@define-color bg_sunken  #e6e6e3;
@define-color border_sub  rgba(0,0,0,0.14);
@define-color border_ui   rgba(0,0,0,0.14);
@define-color border_emph #9a9a97;
@define-color text_hi    #111111;
@define-color text_lo    #5c5c5a;
@define-color text_muted #9a9a97;
@define-color ok         #111111;
@define-color seg_on     #f7f7f5;
@define-color bg_side    #e6e6e3;
@define-color bg_field   #e6e6e3;
@define-color field_edge #5c5c5a;
@define-color row_hover  rgba(0,0,0,0.035);
@define-color row_sel    rgba(0,0,0,0.065);
@define-color secondary  #5c5c5a;
@define-color danger     #b3141c;
@define-color warn       #5c5c5a;
@define-color info       #5c5c5a;
@define-color accent     #111111;
@define-color accent_dim #5c5c5a;
@define-color accent_color       #111111;
@define-color accent_bg_color    #111111;
@define-color accent_fg_color    #eeeeec;
@define-color window_bg_color    #eeeeec;
@define-color window_fg_color    #111111;
@define-color view_bg_color      #f7f7f5;
@define-color view_fg_color      #111111;
@define-color headerbar_bg_color #eeeeec;
@define-color headerbar_fg_color #111111;
@define-color sidebar_bg_color   #e6e6e3;
@define-color sidebar_fg_color   #111111;
@define-color card_bg_color      #f7f7f5;
@define-color card_fg_color      #111111;
@define-color dialog_bg_color    #f7f7f5;
@define-color popover_bg_color   #f7f7f5;
@define-color popover_fg_color   #111111;
@define-color destructive_color  #b3141c;
@define-color destructive_bg_color #b3141c;
@define-color destructive_fg_color #ffffff;
@define-color borders            rgba(0,0,0,0.14);
";

/// What the Dot style changes on top of [`TOKENS`]: dot-matrix type for titles, Geist for text and Geist Mono
/// for `.mono` (named on windows, popovers and dialogs only, never `*`, so titles and the setup apps keep their
/// fonts), hairline borders, and the one
/// signal-orange mark (the selected-row bar in the Settings sidebar, and keyboard focus there). The selectors are longer
/// than the apps' own, so these win whatever order the providers load in.
pub const DOT_TOKENS: &str = "
/* ── Dot style ───────────────────────────────────────── */
window, popover, dialog { font-family: \"Geist\", \"Inter\", sans-serif; }
.mono { font-family: \"Geist Mono\", \"JetBrains Mono\", monospace; }
.nizho-title { font-family: \"Nizho Dot\", \"Doto\", monospace; font-size: 30px; font-weight: 400; }
.card { border: 1px solid @border_ui; border-radius: 6px; box-shadow: none; }
.row-flat { border-bottom: 1px solid @border_ui; }
list.boxed-list { border-top: 1px solid @border_ui; border-bottom: 1px solid @border_ui; }
list.boxed-list > row { border-bottom: 1px solid @border_ui; }
";

/// The two styles of Nizho's own apps. Nizho is the default; Dot is grey with dot-matrix type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Nizho,
    Dot,
}

/// The style from the environment value and the saved file text: `NIZHO_STYLE` wins when set, else the text of
/// `~/.config/nizho-style`. "dot" means Dot, anything else Nizho.
fn style_from(env: Option<&str>, saved: Option<&str>) -> Style {
    match env.or(saved).map(str::trim) {
        Some("dot") => Style::Dot,
        _ => Style::Nizho,
    }
}

/// The style to use now. Needs no GTK.
pub fn current_style() -> Style {
    let env = std::env::var("NIZHO_STYLE").ok().filter(|v| !v.is_empty());
    let saved = config_dir().and_then(|d| std::fs::read_to_string(d.join("nizho-style")).ok());
    style_from(env.as_deref(), saved.as_deref())
}

/// The Dot style's one colour, chosen in Settings (`~/.config/nizho/dot-accent`): signal orange (default) or
/// Nizho green. Used for small marks (the selected-row bar, keyboard focus), so on a Light look it is the darker
/// shade that keeps 3:1 against the light surface; fills and the Dark look use the fill colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Orange,
    Green,
}

/// The mark from the environment value (`NIZHO_DOT_ACCENT`) and the saved file text: "green" means Nizho green,
/// anything else signal orange.
fn mark_from(env: Option<&str>, saved: Option<&str>) -> Mark {
    match env.or(saved).map(str::trim) {
        Some("green") => Mark::Green,
        _ => Mark::Orange,
    }
}

/// The mark to use now. Needs no GTK.
pub fn current_mark() -> Mark {
    let env = std::env::var("NIZHO_DOT_ACCENT").ok().filter(|v| !v.is_empty());
    let saved = config_dir().and_then(|d| std::fs::read_to_string(d.join("nizho").join("dot-accent")).ok());
    mark_from(env.as_deref(), saved.as_deref())
}

/// The mark colour for a look: Orange #C2410C on Light and #F05A24 on Dark; Green #1F7A5C on Light and #4DB491 on Dark.
pub fn mark_hex(mark: Mark, dark: bool) -> &'static str {
    match (mark, dark) {
        (Mark::Orange, false) => "#C2410C",
        (Mark::Orange, true) => "#F05A24",
        (Mark::Green, false) => "#1F7A5C",
        (Mark::Green, true) => "#4DB491",
    }
}

/// The stylesheet for a style and look, with the Dot style's mark in signal orange. Nizho is exactly
/// [`stylesheet`]. Dot has its own palette and ignores the accent.
pub fn stylesheet_for(style: Style, dark: bool, accent: Rgb) -> String {
    stylesheet_for_mark(style, dark, accent, Mark::Orange)
}

/// [`stylesheet_for`] with the Dot style's chosen mark (ignored by the Nizho style).
pub fn stylesheet_for_mark(style: Style, dark: bool, accent: Rgb, mark: Mark) -> String {
    match style {
        Style::Nizho => stylesheet(dark, accent),
        Style::Dot => {
            let palette = if dark { DOT_PALETTE_DARK } else { DOT_PALETTE_LIGHT };
            format!("{palette}@define-color mark {};\n{TOKENS}{DOT_TOKENS}", mark_hex(mark, dark))
        }
    }
}

/// The full stylesheet for one look: libadwaita overrides, palette, accent
/// tokens, shared tokens.
pub fn stylesheet(dark: bool, accent: Rgb) -> String {
    let tokens = accent_tokens(accent, dark);
    if dark {
        format!("{ADW_OVERRIDES}{PALETTE_DARK}{tokens}{TOKENS}")
    } else {
        format!("{ADW_OVERRIDES_LIGHT}{PALETTE_LIGHT}{tokens}{TOKENS}")
    }
}

/// Our CSS gives text sizes in px, and GTK never changes those: the desktop's text size had no effect on Nizho's own
/// apps. In `rem` they follow it. 1 rem is the desktop's font size, 10 pt (13.33 px) unless the user changes it, so
/// nothing moves at the standard size.
pub fn sizes_follow_font(css: &str) -> String {
    const KEY: &str = "font-size:";
    let mut out = String::with_capacity(css.len() + 256);
    let mut rest = css;
    while let Some(i) = rest.find(KEY) {
        let (before, after) = rest.split_at(i + KEY.len());
        out.push_str(before);
        let end = after.find([';', '}']).unwrap_or(after.len());
        match after[..end].trim().strip_suffix("px").and_then(|n| n.trim().parse::<f64>().ok()) {
            Some(px) => out.push_str(&format!(" {:.4}rem", px * 0.075)),
            None => out.push_str(&after[..end]),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// How much larger than the standard 10 pt the desktop's text is, from a GTK font name such as "Inter 15". Never
/// below 1: smaller text needs less room, so the standard layout still fits.
pub fn text_scale_of(font: &str) -> f64 {
    let size = font.rsplit(' ').next().map(|s| s.trim_end_matches("px")).and_then(|s| s.parse::<f64>().ok());
    (size.unwrap_or(10.0) / 10.0).clamp(1.0, 4.0)
}

/// The same for the font in use now. A window that shares out its width by it reads it once, when it opens.
#[cfg(feature = "gtk")]
pub fn text_scale() -> f64 {
    gtk4::Settings::default().and_then(|s| s.gtk_font_name()).map_or(1.0, |font| text_scale_of(&font))
}

#[cfg(feature = "gtk")]
fn install(css: &str, priority: u32) {
    if let Some(display) = gtk4::gdk::Display::default() {
        let provider = gtk4::CssProvider::new();
        provider.load_from_data(&sizes_follow_font(css));
        gtk4::style_context_add_provider_for_display(&display, &provider, priority);
    }
}

/// Dot rules that must beat an app's own stylesheet (apps add theirs at APPLICATION priority, above the shared
/// theme): page titles in dots, names in the text font, the mark on the selected sidebar row and its focus ring, and
/// a switch knob that shows on the light track of Dark. follow_look() loads them into a second provider just above
/// APPLICATION; empty for the Nizho style.
pub fn dot_overrides(style: Style) -> &'static str {
    match style {
        Style::Nizho => "",
        Style::Dot => "list.nizho-nav > row:selected .side-bar { background-color: @mark; }\n\
                       list.nizho-nav > row:focus-visible { outline: 2px solid @mark; outline-offset: -2px; }\n\
                       .t-list-title { font-family: \"Nizho Dot\", \"Doto\", monospace; font-size: 26px; font-weight: 400; }\n\
                       .t-name, .t-big { font-family: \"Geist\", \"Inter\", sans-serif; }\n\
                       switch:checked > slider { background-color: @accent_fg_color; }\n\
                       .kbd { font-family: \"Geist Mono\", \"JetBrains Mono\", monospace; }\n",
    }
}

/// Follow the desktop's Light or Dark look (chosen in setup, changeable in
/// Settings) and repaint live when it changes. Call once from an adwaita app's
/// activate handler, instead of forcing dark. NIZHO_LOOK=light|dark overrides
/// the system for previews and tests.
#[cfg(feature = "adw")]
pub fn follow_look() {
    use libadwaita as adw;
    let manager = adw::StyleManager::default();
    manager.set_color_scheme(match std::env::var("NIZHO_LOOK").as_deref() {
        Ok("light") => adw::ColorScheme::ForceLight,
        Ok("dark") => adw::ColorScheme::ForceDark,
        _ => adw::ColorScheme::Default,
    });
    let Some(display) = gtk4::gdk::Display::default() else { return };
    crate::motion::apply();
    // One provider for the whole app; every reload goes through it.
    let provider = gtk4::CssProvider::new();
    provider.load_from_data(&sizes_follow_font(&stylesheet_for_mark(current_style(), manager.is_dark(), resolve_accent(), current_mark())));
    gtk4::style_context_add_provider_for_display(&display, &provider, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION - 1);
    let overrides = gtk4::CssProvider::new();
    overrides.load_from_data(&sizes_follow_font(dot_overrides(current_style())));
    gtk4::style_context_add_provider_for_display(&display, &overrides, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    {
        let provider = provider.clone();
        manager.connect_dark_notify(move |m| provider.load_from_data(&sizes_follow_font(&stylesheet_for_mark(current_style(), m.is_dark(), resolve_accent(), current_mark()))));
    }
    watch_kdeglobals(move || {
        let style = current_style();
        provider.load_from_data(&sizes_follow_font(&stylesheet_for_mark(style, adw::StyleManager::default().is_dark(), resolve_accent(), current_mark())));
        overrides.load_from_data(&sizes_follow_font(dot_overrides(style)));
        crate::motion::apply();
    });
}

/// Watch the user's kdeglobals and call `reload` (debounced) when it is
/// rewritten. KDE saves by writing a temp file and renaming it over
/// kdeglobals, so a file monitor on kdeglobals itself would lose the inode;
/// the config directory is monitored instead and events are filtered by name.
#[cfg(feature = "adw")]
pub fn watch_kdeglobals(reload: impl Fn() + 'static) {
    use gtk4::gio;
    use gtk4::gio::prelude::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    let Some(path) = kdeglobals_path() else { return };
    let Some(dir) = path.parent() else { return };
    let Ok(monitor) = gio::File::for_path(dir).monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) else { return };
    let reload = Rc::new(reload);
    let debounce = Rc::new(RefCell::new(Debounce::new(DEBOUNCE_MS)));
    let armed = Rc::new(Cell::new(false));
    monitor.connect_changed(move |_, file, other, event| {
        use gio::FileMonitorEvent as E;
        if !matches!(event, E::Changed | E::ChangesDoneHint | E::Created | E::Moved | E::Renamed | E::MovedIn) {
            return;
        }
        let name = |f: &gio::File| f.basename().map(|p| p.to_string_lossy().into_owned());
        if !event_touches_kdeglobals(name(file).as_deref(), other.and_then(name).as_deref()) {
            return;
        }
        let now = (gtk4::glib::monotonic_time() / 1000) as u64;
        debounce.borrow_mut().poke(now);
        if armed.replace(true) {
            return;
        }
        let (debounce, armed, reload) = (debounce.clone(), armed.clone(), reload.clone());
        fn arm(debounce: Rc<RefCell<Debounce>>, armed: Rc<Cell<bool>>, reload: Rc<dyn Fn()>, wait: u64) {
            gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(wait.max(1)), move || {
                let now = (gtk4::glib::monotonic_time() / 1000) as u64;
                let left = debounce.borrow().remaining(now);
                if left == 0 {
                    debounce.borrow_mut().clear();
                    armed.set(false);
                    reload();
                } else {
                    arm(debounce, armed, reload, left);
                }
            });
        }
        arm(debounce, armed, reload, DEBOUNCE_MS);
    });
    // The monitor must live as long as the app.
    std::mem::forget(monitor);
}

/// Preview hook for design review: with NIZHO_SHOT=<file.png> set, render
/// `window` to that PNG after NIZHO_SHOT_MS (default 2500) and quit the app.
/// Does nothing otherwise.
#[cfg(feature = "adw")]
pub fn preview_shot(window: &impl gtk4::prelude::IsA<gtk4::Window>) {
    use gtk4::prelude::*;
    let Ok(path) = std::env::var("NIZHO_SHOT") else { return };
    let wait = std::env::var("NIZHO_SHOT_MS").ok().and_then(|s| s.parse().ok()).unwrap_or(2500);
    let w: gtk4::Window = window.clone().upcast();
    gtk4::glib::timeout_add_local_once(std::time::Duration::from_millis(wait), move || {
        let paintable = gtk4::WidgetPaintable::new(Some(&w));
        let snap = gtk4::Snapshot::new();
        paintable.snapshot(&snap, w.width() as f64, w.height() as f64);
        if let (Some(node), Some(r)) = (snap.to_node(), w.native().and_then(|n| n.renderer())) {
            let _ = r.render_texture(&node, None).save_to_png(&path);
        }
        if let Some(app) = w.application() { app.quit() } else { std::process::exit(0) }
    });
}

/// Layout probe for design review: with NIZHO_LAYOUT_PROBE=<file> set, record the bounds of every
/// mapped label and list row (relative to `window`) every 100 ms for 3 s, write them as tab-separated
/// lines `t_ms ptr kind x y w h text`, then quit the app. NIZHO_LAYOUT_PROBE_SECS (default 3) sets how long. A widget whose y differs between samples
/// moved while the page was loading. Does nothing otherwise.
#[cfg(feature = "adw")]
pub fn layout_probe(window: &impl gtk4::prelude::IsA<gtk4::Window>) {
    use gtk4::glib::object::ObjectType;
    use gtk4::prelude::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;
    let Ok(path) = std::env::var("NIZHO_LAYOUT_PROBE") else { return };
    let w: gtk4::Window = window.clone().upcast();
    let lines = Rc::new(RefCell::new(String::new()));
    let n = Rc::new(Cell::new(0u32));
    let steps: u32 = std::env::var("NIZHO_LAYOUT_PROBE_SECS").ok().and_then(|v| v.parse::<u32>().ok()).unwrap_or(3) * 10;
    fn walk(widget: &gtk4::Widget, root: &gtk4::Window, t: u32, out: &mut String) {
        if !widget.is_mapped() {
            return;
        }
        let kind = if widget.is::<gtk4::Label>() { Some("label") } else if widget.is::<gtk4::ListBoxRow>() { Some("row") } else { None };
        if let (Some(kind), Some(r)) = (kind, widget.compute_bounds(root)) {
            let text = widget.downcast_ref::<gtk4::Label>().map(|l| l.text().replace(['\t', '\n'], " ")).unwrap_or_default();
            out.push_str(&format!("{t}\t{:x}\t{kind}\t{:.1}\t{:.1}\t{:.1}\t{:.1}\t{text}\n",
                widget.as_ptr() as usize, r.x(), r.y(), r.width(), r.height()));
        }
        let mut c = widget.first_child();
        while let Some(child) = c {
            walk(&child, root, t, out);
            c = child.next_sibling();
        }
    }
    gtk4::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
        let t = n.get() * 100;
        walk(w.upcast_ref(), &w, t, &mut lines.borrow_mut());
        n.set(n.get() + 1);
        if n.get() < steps {
            return gtk4::glib::ControlFlow::Continue;
        }
        let _ = std::fs::write(&path, lines.borrow().as_bytes());
        if let Some(app) = w.application() { app.quit() } else { std::process::exit(0) }
        gtk4::glib::ControlFlow::Break
    });
}

/// The shared page header: serif title + one-line explanation, left-aligned,
/// exactly as on the setup screens and the Privacy dashboard.
#[cfg(feature = "gtk")]
pub fn page_header(title: &str, sub: &str) -> gtk4::Box {
    use gtk4::prelude::*;
    let b = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    b.set_margin_bottom(8);
    let t = gtk4::Label::new(Some(title));
    t.add_css_class("nizho-title");
    t.set_xalign(0.0);
    let s = gtk4::Label::new(Some(sub));
    s.add_css_class("nizho-sub");
    s.set_xalign(0.0);
    s.set_wrap(true);
    b.append(&t);
    b.append(&s);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREEN_DARK: &str = "@define-color accent     #4db491;\n@define-color accent_dim #0e8f5d;\n@define-color accent_color       #3ddc97;\n@define-color accent_bg_color    #4db491;\n@define-color accent_fg_color    #07080e;\n";
    const GREEN_LIGHT: &str = "@define-color accent     #1f7a5c;\n@define-color accent_dim #0b6e4b;\n@define-color accent_color       #1f7a5c;\n@define-color accent_bg_color    #4db491;\n@define-color accent_fg_color    #07080e;\n";

    #[test]
    fn the_text_scale_comes_from_the_font_name() {
        for (font, scale) in [("Inter 10", 1.0), ("Inter 15", 1.5), ("Noto Sans Bold 20", 2.0), ("Inter 8", 1.0), ("Inter", 1.0), ("", 1.0)] {
            assert_eq!(text_scale_of(font), scale, "{font}");
        }
    }

    #[test]
    fn text_sizes_follow_the_desktop_font() {
        assert_eq!(
            sizes_follow_font(".a { font-size: 13.5px; padding: 4px; } .b{font-size:20px} .c { font-size: 90%; }"),
            ".a { font-size: 1.0125rem; padding: 4px; } .b{font-size: 1.5000rem} .c { font-size: 90%; }"
        );
        // 16 px at the standard 10 pt (13.33 px) is still 16 px.
        assert!((1.2_f64 * 40.0 / 3.0 - 16.0).abs() < 1e-9);
        assert!(!sizes_follow_font(&stylesheet(false, BRAND_GREEN)).split("font-size:").skip(1).any(|t| t.split([';', '}']).next().unwrap().contains("px")));
    }

    #[test]
    fn parse_general_accent() {
        let t = "[General]\nname=Nizho\nAccentColor=61,174,233\n\n[Colors:Selection]\nBackgroundNormal=1,2,3\n";
        assert_eq!(accent_from_kdeglobals(t), Some((61, 174, 233)));
    }

    #[test]
    fn parse_hex_and_spaces() {
        assert_eq!(accent_from_kdeglobals("[General]\nAccentColor=#E93A58\n"), Some((233, 58, 88)));
        assert_eq!(accent_from_kdeglobals("[General]\nAccentColor = 246, 116, 0 \n"), Some((246, 116, 0)));
    }

    #[test]
    fn parse_missing_gives_none() {
        assert_eq!(accent_from_kdeglobals(""), None);
        assert_eq!(accent_from_kdeglobals("[General]\nname=x\n"), None);
        // AccentColor under the wrong section is not read.
        assert_eq!(accent_from_kdeglobals("[Other]\nAccentColor=1,2,3\n"), None);
    }

    #[test]
    fn parse_malformed_falls_back_to_selection() {
        let t = "[General]\nAccentColor=banana\n[Colors:Selection]\nBackgroundNormal=61,174,233\n";
        assert_eq!(accent_from_kdeglobals(t), Some((61, 174, 233)));
        assert_eq!(accent_from_kdeglobals("[General]\nAccentColor=1,2\n"), None);
        assert_eq!(accent_from_kdeglobals("[General]\nAccentColor=1,2,3,4\n"), None);
        assert_eq!(accent_from_kdeglobals("[General]\nAccentColor=300,2,3\n"), None);
        assert_eq!(accent_from_kdeglobals("[General]\nAccentColor=#12345\n"), None);
        assert_eq!(accent_from_kdeglobals("[General]\nAccentColor=#ééé\n"), None);
    }

    #[test]
    fn scheme_fallback_when_no_accent() {
        let t = "[Colors:Selection]\nBackgroundNormal=147,206,233\n[General]\nname=x\n";
        assert_eq!(accent_from_kdeglobals(t), Some((147, 206, 233)));
        // AccentColor wins over the scheme.
        let t = "[Colors:Selection]\nBackgroundNormal=1,2,3\n[General]\nAccentColor=9,8,7\n";
        assert_eq!(accent_from_kdeglobals(t), Some((9, 8, 7)));
    }

    #[test]
    fn system_kdeglobals_is_checked_before_the_selection_colour() {
        let user_sel = "[Colors:Selection]\nBackgroundNormal=1,2,3\n".to_string();
        let sys = vec!["[General]\nAccentColor=9,8,7\n".to_string()];
        // No user AccentColor: the system AccentColor beats the user's selection colour.
        assert_eq!(pick_accent(Some(&user_sel), &sys), Some((9, 8, 7)));
        // A user AccentColor beats the system one.
        assert_eq!(pick_accent(Some("[General]\nAccentColor=4,5,6\n"), &sys), Some((4, 5, 6)));
        // Nothing anywhere but a selection colour: user's first, then system's.
        assert_eq!(pick_accent(Some(&user_sel), &[]), Some((1, 2, 3)));
        assert_eq!(pick_accent(None, &["[Colors:Selection]\nBackgroundNormal=7,7,7\n".into()]), Some((7, 7, 7)));
        assert_eq!(pick_accent(None, &[]), None);
    }

    #[test]
    fn brand_light_text_green_passes_on_every_light_surface() {
        for bg in [(255, 255, 255), (0xf6, 0xf7, 0xf9), (0xf2, 0xf4, 0xf7), (0xec, 0xef, 0xf3)] {
            assert!(contrast((0x1f, 0x7a, 0x5c), bg) >= 4.5, "{bg:?}");
        }
    }

    #[test]
    fn the_shared_accent_list_matches_the_oklch_recipe() {
        let listed = listed_accents();
        assert_eq!(listed.len(), 8);
        assert_eq!(listed, presets(), "accents.list and presets() must agree");
    }

    #[test]
    fn curated_presets_print_and_pass() {
        for (n, c) in presets() {
            println!("PRESET {n} {}", hex(c));
            check(c);
        }
        assert_eq!(presets().len(), 8);
        assert_eq!(presets()[0].1, BRAND_GREEN);
        // The hues really are spread and the weight is even: lightness within a hair of 0.66.
        for (_, h) in PRESET_HUES {
            let c = oklch(0.66, 0.12, h);
            assert!(luminance(c) > 0.1 && luminance(c) < 0.4);
        }
    }

    #[test]
    fn print_token_values() {
        for (n, c) in [("green", BRAND_GREEN), ("blue", (61, 174, 233)), ("red", (233, 58, 88)), ("amber", (246, 116, 0)), ("purple", (155, 89, 182))] {
            for dark in [true, false] {
                println!("TOKENS {n} {}:\n{}", if dark { "dark" } else { "light" }, accent_tokens(c, dark));
            }
        }
    }

    #[test]
    fn brand_green_reproduces_todays_values() {
        assert_eq!(accent_tokens(BRAND_GREEN, true), GREEN_DARK);
        assert_eq!(accent_tokens(BRAND_GREEN, false), GREEN_LIGHT);
        // The whole stylesheet still carries every line it had before the refactor.
        let dark = stylesheet(true, BRAND_GREEN);
        for l in GREEN_DARK.lines().chain(["@define-color bg_base    #17191d;", "@define-color ok         #4db491;", "@define-color window_bg_color    #17191d;"]) {
            assert!(dark.contains(l), "{l}");
        }
        let light = stylesheet(false, BRAND_GREEN);
        for l in GREEN_LIGHT.lines().chain(["@define-color bg_base    #ffffff;", "@define-color ok         #1f7a5c;", "@define-color secondary  #0f6cbd;"]) {
            assert!(light.contains(l), "{l}");
        }
        assert_eq!(dark.matches("@define-color accent ").count(), 1);
        assert_eq!(light.matches("@define-color accent_color").count(), 1);
    }

    fn tokens_of(rgb: Rgb, dark: bool) -> (Rgb, Rgb, Rgb) {
        let t = accent_tokens(rgb, dark);
        let get = |name: &str| {
            let line = t.lines().find(|l| l.starts_with(&format!("@define-color {name} "))).unwrap();
            parse_hex(line.rsplit(' ').next().unwrap().trim_end_matches(';')).unwrap()
        };
        (get("accent"), get("accent_color"), get("accent_bg_color"))
    }

    fn check(rgb: Rgb) {
        for dark in [true, false] {
            let base = if dark { WORST_DARK } else { WORST_LIGHT };
            let (accent, color, bg) = tokens_of(rgb, dark);
            assert!(contrast(accent, base) >= 4.5, "accent {rgb:?} dark={dark}: {}", contrast(accent, base));
            assert!(contrast(color, base) >= 4.5, "accent_color {rgb:?} dark={dark}: {}", contrast(color, base));
            assert_eq!(bg, rgb);
            let t = accent_tokens(rgb, dark);
            let fg = parse_hex(t.lines().last().unwrap().rsplit(' ').next().unwrap().trim_end_matches(';')).unwrap();
            assert!(fg == INK || fg == WHITE);
            let other = if fg == INK { WHITE } else { INK };
            assert!(contrast(fg, bg) >= contrast(other, bg));
        }
    }

    #[test]
    fn kde_preset_accents_reach_4_5() {
        // Plasma's accent presets (Breeze) plus Nizho's blue.
        let presets = [
            (233, 58, 88), (246, 116, 0), (242, 193, 46), (46, 204, 113), (29, 153, 243), (61, 174, 233),
            (155, 89, 182), (232, 67, 147), (127, 140, 141), (0, 0, 0), (255, 255, 255), (79, 134, 255),
        ];
        for p in presets {
            check(p);
        }
    }

    #[test]
    fn seeded_random_colours_reach_4_5() {
        let mut x: u64 = 0x2545F4914F6CDD1D;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for _ in 0..1000 {
            let v = next();
            check(((v >> 8) as u8, (v >> 24) as u8, (v >> 40) as u8));
        }
    }

    #[test]
    fn tokens_are_valid_hex_for_every_preset() {
        for dark in [true, false] {
            for l in accent_tokens((61, 174, 233), dark).lines() {
                assert!(l.starts_with("@define-color ") && l.ends_with(';'));
                assert!(parse_hex(l.rsplit(' ').next().unwrap().trim_end_matches(';')).is_some(), "{l}");
            }
        }
    }

    #[test]
    fn env_override_beats_everything() {
        // Single test touching the env so parallel tests cannot race on it.
        std::env::set_var("NIZHO_ACCENT", "#E93A58");
        assert_eq!(resolve_accent(), (233, 58, 88));
        std::env::set_var("NIZHO_ACCENT", "nonsense");
        let fallback = resolve_accent();
        std::env::remove_var("NIZHO_ACCENT");
        assert_eq!(fallback, resolve_accent());
    }

    #[test]
    fn path_filter_catches_atomic_rename() {
        assert!(event_touches_kdeglobals(Some("kdeglobals"), None)); // Created / MovedIn / Changed
        assert!(event_touches_kdeglobals(Some("kdeglobals.WP4521"), Some("kdeglobals"))); // Renamed
        assert!(!event_touches_kdeglobals(Some("kdeglobals.WP4521"), None)); // temp file churn
        assert!(!event_touches_kdeglobals(Some("kdeglobals.lock"), None));
        assert!(!event_touches_kdeglobals(Some("kwinrc"), Some("kwinrc.bak")));
    }

    #[test]
    fn the_style_file_also_triggers_a_reload() {
        assert!(event_touches_kdeglobals(Some("nizho-style"), None));
        assert!(event_touches_kdeglobals(Some("nizho-style.tmp"), Some("nizho-style")));
        assert!(!event_touches_kdeglobals(Some("nizho-look"), None));
    }

    #[test]
    fn nizho_style_is_exactly_the_old_stylesheet() {
        for dark in [true, false] {
            for accent in [BRAND_GREEN, (233, 58, 88)] {
                assert_eq!(stylesheet_for(Style::Nizho, dark, accent), stylesheet(dark, accent));
            }
        }
    }

    #[test]
    fn dot_style_has_no_accent() {
        for dark in [true, false] {
            let base = stylesheet_for(Style::Dot, dark, BRAND_GREEN);
            assert_eq!(base, stylesheet_for(Style::Dot, dark, (233, 58, 88)));
            let lower = base.to_lowercase();
            for (name, rgb) in listed_accents() {
                assert!(!lower.contains(&hex(rgb)), "{name} in the Dot stylesheet");
            }
            assert!(!lower.contains("#4db491") && !lower.contains("#3ddc97") && !lower.contains("#1f7a5c"));
        }
    }

    #[test]
    fn the_mark_follows_the_choice_and_is_the_only_colour_that_does() {
        assert_eq!(mark_from(None, None), Mark::Orange);
        assert_eq!(mark_from(None, Some("green\n")), Mark::Green);
        assert_eq!(mark_from(None, Some("orange\n")), Mark::Orange);
        assert_eq!(mark_from(None, Some("Green")), Mark::Orange);
        assert_eq!(mark_from(Some("green"), Some("orange")), Mark::Green, "the environment wins");
        assert_eq!(mark_hex(Mark::Orange, false), "#C2410C");
        assert_eq!(mark_hex(Mark::Orange, true), "#F05A24");
        assert_eq!(mark_hex(Mark::Green, false), "#1F7A5C");
        assert_eq!(mark_hex(Mark::Green, true), "#4DB491");
        for dark in [true, false] {
            let orange = stylesheet_for_mark(Style::Dot, dark, BRAND_GREEN, Mark::Orange);
            let green = stylesheet_for_mark(Style::Dot, dark, BRAND_GREEN, Mark::Green);
            assert_eq!(orange, stylesheet_for(Style::Dot, dark, BRAND_GREEN));
            // The two sheets differ in exactly the mark line.
            let diff: Vec<(&str, &str)> = orange.lines().zip(green.lines()).filter(|(a, b)| a != b).collect();
            assert_eq!(diff.len(), 1, "{diff:?}");
            assert!(diff[0].0.starts_with("@define-color mark ") && diff[0].1.starts_with("@define-color mark "));
            assert!(diff[0].1.contains(mark_hex(Mark::Green, dark)));
            assert_eq!(orange.lines().count(), green.lines().count());
            // Nizho's own accent colour appears in the green sheet only in that line.
            let lower = green.to_lowercase();
            assert_eq!(lower.matches(&mark_hex(Mark::Green, dark).to_lowercase()).count(), 1);
            // The Nizho style ignores the mark.
            assert_eq!(stylesheet_for_mark(Style::Nizho, dark, BRAND_GREEN, Mark::Green), stylesheet(dark, BRAND_GREEN));
        }
    }

    #[test]
    fn mark_only_marks_the_selected_bar_and_focus() {
        for dark in [true, false] {
            let css = stylesheet_for(Style::Dot, dark, BRAND_GREEN);
            let mark_lines: Vec<&str> = css.lines().filter(|l| l.contains(mark_hex(Mark::Orange, dark))).collect();
            assert_eq!(mark_lines.len(), 1, "{mark_lines:?}");
            assert!(mark_lines[0].contains("@define-color mark"));
            // The rules that use it sit in dot_overrides(), above the apps' own stylesheets.
            assert!(!css.lines().any(|l| l.contains("@mark") && !l.contains("@define-color")));
            let users: Vec<&str> = dot_overrides(Style::Dot).lines().filter(|l| l.contains("@mark")).collect();
            assert_eq!(users.len(), 2, "{users:?}");
            assert!(users.iter().all(|l| l.contains("list.nizho-nav")));
            assert_eq!(dot_overrides(Style::Nizho), "");
            // Errors and destructive buttons keep a red of their own, so they still stand out.
            let danger = css.lines().find(|l| l.starts_with("@define-color danger")).unwrap();
            assert!(danger.contains("#ff6b66") || danger.contains("#b3141c"), "{danger}");
        }
    }

    #[test]
    fn dot_names_geist_and_nizho_does_not() {
        for dark in [true, false] {
            let dot = stylesheet_for(Style::Dot, dark, BRAND_GREEN);
            assert!(dot.contains("\"Geist\"") && dot.contains("\"Geist Mono\""));
            assert!(dot.contains(".nizho-title { font-family: \"Nizho Dot\""));
            assert!(!dot.lines().any(|l| l.trim_start().starts_with("* ")));
            let nizho = stylesheet_for(Style::Nizho, dark, BRAND_GREEN);
            assert!(!nizho.contains("Geist"));
        }
        assert!(dot_overrides(Style::Dot).contains(".kbd { font-family: \"Geist Mono\""));
        assert!(dot_overrides(Style::Dot).contains("switch:checked > slider { background-color: @accent_fg_color; }"));
    }

    #[test]
    fn dot_type_is_dot_matrix_and_every_nizho_token_name_is_defined() {
        let css = stylesheet_for(Style::Dot, true, BRAND_GREEN);
        assert!(css.contains("font-family: \"Nizho Dot\", \"Doto\", monospace"));
        let defined = |css: &str, name: &str| css.contains(&format!("@define-color {name} "));
        let nizho = stylesheet(true, BRAND_GREEN);
        for line in nizho.lines().filter(|l| l.starts_with("@define-color ")) {
            let name = line.split_whitespace().nth(1).unwrap();
            assert!(defined(&css, name), "{name} missing from the Dot palette");
        }
        // The edge of a text field needs 3:1 against the side bar it stands on.
        for palette in [PALETTE_DARK, PALETTE_LIGHT, DOT_PALETTE_DARK, DOT_PALETTE_LIGHT] {
            let color = |name: &str| parse_hex(palette.lines().find(|l| l.contains(&format!("-color {name} "))).unwrap().split_whitespace().last().unwrap().trim_end_matches(';')).unwrap();
            assert!(contrast(color("field_edge"), color("bg_side")) >= 3.0);
        }
    }

    #[test]
    fn env_picks_the_style() {
        assert_eq!(style_from(None, None), Style::Nizho);
        assert_eq!(style_from(None, Some("dot\n")), Style::Dot);
        assert_eq!(style_from(None, Some("nizho\n")), Style::Nizho);
        assert_eq!(style_from(None, Some("garbage")), Style::Nizho);
        assert_eq!(style_from(Some("nizho"), Some("dot")), Style::Nizho);
        assert_eq!(style_from(Some("dot"), Some("nizho")), Style::Dot);
        // The one test that sets NIZHO_STYLE, so parallel tests cannot race on it.
        std::env::set_var("NIZHO_STYLE", "dot");
        assert_eq!(current_style(), Style::Dot);
        std::env::set_var("NIZHO_STYLE", "nizho");
        assert_eq!(current_style(), Style::Nizho);
        std::env::remove_var("NIZHO_STYLE");
    }

    #[test]
    fn debounce_waits_for_quiet() {
        let mut d = Debounce::new(DEBOUNCE_MS);
        assert_eq!(d.remaining(0), 0); // idle
        d.poke(1000);
        assert_eq!(d.remaining(1000), 200);
        assert_eq!(d.remaining(1150), 50);
        d.poke(1150); // a second write restarts the wait
        assert_eq!(d.remaining(1300), 50);
        assert_eq!(d.remaining(1350), 0);
        d.clear();
        assert_eq!(d.remaining(1351), 0);
    }
}
