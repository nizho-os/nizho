# Changelog

## Unreleased (after DP1)

The full list, with how each part was tested, is in [docs/FEATURES.md](docs/FEATURES.md).

### Added
- Backup page in Settings and `nizho-backup`: encrypted backups of your files to a
  drive you choose. Tested on a development computer and, for the page, in a VM; not
  with a real drive.
- `nizho-import`: copies files in from a Windows or macOS drive. Tested with
  temporary folders only.
- `nizho-hwreport` and `docs/HARDWARE.md`: a hardware report for bug reports, and
  the list of the tested laptops and what is untested.
- Phosphor tile icon set for the Nizho apps and common KDE apps. Firefox and Trash
  keep their own icons. A critic panel scored it about 6.7 against 6.5 for the old
  set, a small gain.
- Language and keyboard page in setup. Run in a VM and once on a laptop, with test builds; only the language and
  keyboard used there were tried.

- `docs/EVIDENCE.md`: one status, one test kind and one build family for every
  claim, the rule that ArkaOS results are never reported as Nizho results, and
  the current status of the ten main claims.
- `NOTICE.md`: third-party material, the fonts installed from Fedora packages,
  and the assets whose origin the repository does not record.
- Test log entry for the first checks on a published Nizho image (2026-11-09, in
  a VM only).

### Changed
- `docs/RELEASE-VALIDATION.md`, `docs/FIELD-NOTES.md` and `docs/DP2.md` now say
  that their older results come from ArkaOS builds. `docs/TESTING.md` no longer
  names a removed crate or a built-in login.
- Dependabot also watches `archon-service`.
- The Privacy dashboard no longer shows a privacy score. It lists each setting as
  Configured or not.

### Merged to main on 17 and 18 December 2026 (#16-#22)

What reached `main` in pull requests #16 to #22, with where each was tested, as the pull request says. At that time
Nizho had not run on real hardware, so none of these pull requests reports a hardware test of Nizho.

- **Hardware feedback fixes and smaller updates (#16):** dock, launcher, cursor, Firefox, clipboard, install percentage and
  frozen-browser fixes, and updates that keep unchanged layers identical. Tested in a VM with Secure Boot (desktop, dock, Privacy
  Dashboard, encrypted DNS, read-only root, services). Not tested on hardware. The Linux 7.4 test kernel was removed again; main keeps
  Fedora's kernel.
- **Wallet window after automatic login, hourly update status (#17):** checked by hand in a VM.
- **App Library, Windows programs, ribbon wallpaper (#18):** in a VM, App Library added Flathub, found and installed Bottles, and
  opening a `.exe` handed it to Bottles through the document portal. The ribbon wallpaper per screen size: not named in the test notes.
- **Download progress in App Library (#19):** in a VM, VS Code installed from App Library and the bar showed how much had downloaded
  and which part it was on. Not tested on hardware.
- **Real download size, one language (#21):** in a VM, App Library showed 1.2 GB for VS Code before Install and the time left while
  installing, and the translations download was 512 bytes (before, every language was fetched).
- **17 December batch (#22):** meeting mode (Do Not Disturb, screen and sleep holds, upkeep jobs wait) and focus priority (the front
  app gets a higher CPU weight) worked in a VM, as did setup, desktop, dashboard and the dynamic wallpaper in both looks. The gestures
  plugin failed to load in that VM; a later commit changed the build to load it the way KWin does, and the test notes do not say it
  was run again. Battery saver was not tested there. Developer tools, typing and Windows apps in this batch: not named in
  the test notes.

### Known Issues
- Most of the above has not been tried on real hardware. What has is in [docs/TEST-LOG.md](docs/TEST-LOG.md).

## v0.1.0-dp1 — Developer Preview 1 (2026-07-11)

### Added
- Immutable OS foundation: bootc image model, composefs read-only rootfs,
  atomic updates with rollback, TPM PCR 0–10 measurement.
- `nizhod` privacy daemon: MAC randomization, encrypted DNS (DoT/Quad9),
  hostname normalization, IPv6 privacy addresses; enforce-on-boot +
  re-verify every 60 s; privacy event log + D-Bus interface + privacy score.
- Firefox bubblewrap sandbox: tmpfs home, /etc allowlist, no D-Bus,
  Downloads-only passthrough.
- KDE Plasma desktop branded as Nizho: top panel + floating dock +
  full-screen launcher layout, dark + green design system throughout.
- Nizho Design System v1.0 (`desktop/nizho-design-system/`): tokens, typography,
  motion, components, privacy color mapping.
- Custom SDDM login theme, Plymouth boot animation (▲ → glow → NIZHO),
  Nizho icon pack (12 icons), NizhoCursor, Nizho sound theme, generated
  signature wallpaper, Inter/JetBrains Mono typography.
- First-party apps: Dashboard (privacy score, timeline, weekly report),
  Capsule (app store), Permissions, Settings, WiFi, Sound, Update, Welcome.
- Everyday features: power profiles, rich file previews, Bluetooth (bluedevil),
  KRunner search, Klipper clipboard.
- First-boot wizard (user creation, autologin choice) and first-login
  branding one-shot.
- Developer docs (`docs/`): architecture, building, testing. QA boot-loop
  harness (`scripts/qa-boot-loop.sh`).

### Fixed
- KDE package transaction failure on bootc base (`rootfiles` exclusion).
- Transient Fedora mirror failures during the 1500-package KDE layer
  (dnf retries=25 + fastestmirror).
- Small VM display (640×480) — first-login resolution bump via kscreen-doctor.
- GUI hangs in hardware-less VMs (all hw tool calls bounded by timeout).

### Known Issues
- GRUB is the active bootloader; measured UKI boot (PCRs 11–15) blocked until
  bootupd gains a systemd-boot component upstream.
- No per-file fs-verity pinning in composefs yet (structural immutability only).
- GTK apps (Adwaita) and Qt apps (Breeze) match in color/font but not in
  every widget metric — consistency audit in progress.
- Tested only in QEMU/KVM (virtio-vga); no bare-metal hardware matrix yet.
