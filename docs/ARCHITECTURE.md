# Nizho Architecture

Why each piece exists, how they talk to each other, and where to change things.
Read this before touching anything.

<p align="center">
  <img src="../assets/branding/architecture.svg" width="100%" alt="Component map: first-party apps and the Plasma desktop on top, nizhod on the right publishing read-only status on the system D-Bus, then the immutable image, then the Fedora kernel and hardware"/>
</p>

## The one-paragraph version

Nizho is a privacy-first desktop OS built as an **OCI container image** (bootc).
The rootfs is immutable at runtime (composefs/ostree); updates are atomic image
swaps with rollback. A Rust daemon (**nizhod**) enforces privacy invariants
continuously and exposes state over D-Bus. The desktop is **KDE Plasma** branded
into the Nizho design system, with a set of first-party GTK4 privacy apps
(dashboard, App Library, permissions, settings) that talk to nizhod. Firefox runs
inside a bubblewrap sandbox that hides the real home, /etc secrets, and D-Bus.

## Why these foundations

**Why bootc / immutable?** Image deployments make system changes reviewable and
provide atomic staging and a previous deployment for recovery. Read-only system
files reduce routine modification; writable `/etc`, `/var` and user files remain
persistence surfaces. Composefs alone is not a signed, end-to-end verified boot
chain. Successful rollback and data preservation need release testing.

**Why Fedora bootc?** The current candidate targets Fedora 44 for its kernel,
systemd and Plasma integration. Earlier DP1 findings used Fedora 42; they do not
validate a new image automatically.

**Why KDE Plasma, not a custom compositor?** We built a Hyprland shell first
(phases 5–12) and hit the long tail: window controls, session management,
lock screen, notifications, polkit, screen sharing… A compositor is a decade
of edge cases. Plasma gives us all of it, themable to the pixel, while we keep
our identity via the design system, custom SDDM/Plymouth themes, panel layout
scripting, and our own apps. "NizhoWM" today = branded KWin. A from-scratch WM
is deliberately deferred until the product is validated.

**Why D-Bus?** It's the desktop lingua franca. nizhod exposes
`org.nizho.nizhod` on the system bus; shell apps consume it with typed enums
(`nizho-shell-common`) that degrade gracefully (`Unknown(String)`) so old shells
survive new daemons.

## Components

```
Containerfile            — THE OS. Every byte of the image is declared here.
nizhod/                   — privacy daemon (Rust, static musl, no GTK)
  src/enforcers/         — mac, dns, hostname, ipv6, sandbox: one invariant each
  src/ipc/               — D-Bus interface (org.nizho.nizhod)
  src/score.rs           — computes the D-Bus property PrivacyScore (kept for compatibility);
                           nothing else in this repository reads it, and no app shows it
nizho-shell/              — GTK4/libadwaita first-party apps (one crate each)
  nizho-shell-common/     — design tokens (theme.rs) + typed IPC contract
  nizho-dashboard/        — status of each setting, timeline, weekly report
  nizho-capsule/          — app store front-end (flatpak)
  nizho-perms/            — permission manager
  nizho-settings/ etc.    — settings, wifi, sound, update, welcome, hotkeys
desktop/nizho-design-system/      — canonical design spec v1.0 (tokens, motion, rules)
desktop/nizho-icons/              — Nizho icon theme (SVG, inherits breeze-dark); nizho-icons-light/ holds the light look's copies
desktop/plymouth-theme-nizho/   — boot splash (script plugin)
desktop/sddm-theme-nizho/       — login screen (QML)
desktop/desktop-files/           — launcher entries for the nizho apps
nizho-layout.js           — Plasma scripting: top panel + floating dock layout
nizho-plasma-firstrun     — first-login one-shot: wallpaper, scheme, layout
nizho-firstboot         — first-boot TUI: user creation, how Nizho starts
```

## How nizhod works

On startup nizhod checks each control and applies what is wrong. The IPv6
and MAC address settings are applied at every start, because their check does not cover everything the
repair sets. A Tokio loop then checks each control on a
bounded 10–60 second interval; the firewall control runs its full check when firewalld
reports a change (debounced for one second) and at least every 10 minutes. The questions of that check go to firewalld over D-Bus, as `firewall-cmd` asks them; `firewall-cmd` itself is started for every change, for the saved rules of a network this computer shares (a hotspot), and for a question whose answer over D-Bus nizhod cannot read. If the watcher loses the bus it reconnects (1 s, doubling to 30 s) and the full check runs every minute until it is back. At every check nizhod also asks the kernel (`nft`) whether firewalld's chain for incoming connections is there and ends in a rejection; if it is missing, firewalld loads its rules again. Other direct nft edits, such as a rule added inside a chain, are not visible to this check. Manual and periodic reconciliation share a mutex;
subprocesses have timeouts. Failures stay unconfirmed. A repair that failed, or whose
result could not be checked, is tried again at every check. A repair that ran and did not help is
repeated when the check finds something else than it did right after that repair, when firewalld was
started again, when the user asks (Re-apply settings), and otherwise every 10 minutes. A
default zone, a phone link or remote login rule or an IPv6 value that is wrong is
put right at every check. The computer name is set only when none that can be used is saved, and once
after setup chose one; any other name stays. Selected
enforcement/drift/recovery events are appended to
`/var/log/nizho/privacy.jsonl` — that file supplies the
dashboard timeline and weekly event counts, not traffic or DNS uptime.
The file is mode 0644 because the dashboard and the tray read it as the desktop
user. It is rotated before it passes 5 MiB. One older file is kept as
`privacy.jsonl.1`, and the dashboard and the tray read only the current file.
If the log cannot be written, nizhod keeps running and reports the failure in
the system journal once per kind of failure.
Enforcement goes through well-known CLI
tools (nmcli, hostnamectl, sysctl, resolved drop-ins), never bespoke netlink:
auditable and boring on purpose. Config: `/etc/nizhod/nizhod.toml`
(serde+toml, secure defaults baked in; runs with no file present).

## The browser sandbox

`/usr/bin/firefox` → wrapper → bubblewrap → `/usr/bin/firefox-unwrapped`.
Home is a tmpfs (real home invisible), /etc is an allowlist (no NetworkManager
creds, no nizhod config, no machine-id), /run is a tmpfs (the host session and
system buses are not bound; a filtering proxy gives the browser the file
chooser, camera and screen sharing requests, and link hand-off), ~/Downloads is re-exposed rw, and files you have picked in
the file dialog arrive through the document portal. Wayland and audio sockets are passed through;
direct audio-server access includes recording capability. The wrapper ships
in the system image, but administrators and other browser installations can
bypass it. Test its boundary with a sentinel file in the real home:
`firefox --shell` uses identical bwrap arguments. Earlier observations are in
PHASE4-SANDBOX.md; repeat them on each release candidate.

`LastCheck` is a read-only D-Bus Unix timestamp updated only after a complete
reconcile, including one with failed controls. Zero means no completed check.
The tray polls every 30 seconds and accepts ages strictly below 90 seconds;
missing, zero, future or older timestamps display a neutral unknown state.
“Configured” describes settings found in place, not a general protection claim.

## Desktop branding pipeline (build → first login)

1. **Build time (Containerfile):** Nizho.colors (Plasma scheme), kdeglobals in
   /etc/skel (scheme, accent 77,180,145, Inter, icons=Nizho, sounds=Nizho,
   cursor via kcminputrc), SDDM theme, Plymouth theme + initramfs rebuild,
   wallpaper + icons + cursor + sounds generated/copied, KWin effects config.
2. **First boot (nizho-firstboot):** user creation, optional SDDM autologin,
   `systemctl set-default graphical.target`.
3. **First login (nizho-plasma-firstrun):** VM resolution bump, wallpaper +
   scheme apply via plasma-apply-*, panel layout via
   `PlasmaShell.evaluateScript(nizho-layout.js)` (top bar 36px + floating
   icons-only dock + the Nizho launcher, `desktop/plasma-launcher/`), then self-removes.

Why a first-login script instead of baking plasmashell config? Plasma's panel
config is per-user, versioned, and hostile to hand-written files; the scripting
API is the supported path. dbus-send is used because qdbus isn't in the image.

## Design system

`desktop/nizho-design-system/README.md` is canonical. Two enforcement points:
- GTK apps: `nizho-shell-common/src/theme.rs` (TOKENS + ADW_OVERRIDES css).
- Qt/Plasma: `Nizho.colors` + kdeglobals.
A token change happens in the spec first, then both implementation layers.

## Boot chain

GRUB (bootupd; systemd-boot blocked upstream, see PHASE3-FINDINGS.md) →
kernel + initramfs with Plymouth (nizho theme, rhgb quiet) →
composefs root pivot → systemd → sddm.service (nizho QML theme) →
Plasma Wayland session → nizhod already active (system service since early boot).

## Known platform limits (accepted, documented)

- PCRs 11–15 / measured UKI boot: needs systemd-boot as active bootloader;
  bootupd on this base has no systemd-boot component. PCRs 0–10 measured today.
- No per-file content check at boot. The root filesystem is XFS, and in the booted image (2026-11-01) XFS
  refused a request to enable fs-verity on a file ("Inappropriate ioctl for device"): the kernel has
  fs-verity, but XFS does not implement it. So composefs fixes the layout and keeps the root read-only, but
  nothing checks file contents by digest. Ext4 does support fs-verity; that route has not been tried.

## Archon development integration

See [Archon integration status](ARCHON-INTEGRATION.md) for the package transaction service,
pinned source, App Library status client, tests and unimplemented transaction work.
Archon is not yet an operational default package manager.
