# Changelog

## Unreleased (after DP1)

The full list, with how each part was tested, is in [docs/FEATURES.md](docs/FEATURES.md).

### Added
- Meta + C shows and hides Crest. An account that ran Crest before gets the key once, if nothing else has it; a key
  you chose stays. With Crest's thin line always there, a click on it at the top bar's edge opens Crest, and so does
  resting the pointer on it. The line now has a thin rim there, so that it can be seen above a light window. Tried in a
  hidden session on a development computer, not yet in a Nizho image.
- A new account starts with the Ribbon Dock at the bottom centre. An account you already have keeps its dock, and
  Settings, Appearance, Dock changes it. Tried with stand-in docks on a development computer, not yet in a Nizho image.
- Printers on the network are found, on networks you marked as home only. For that the firewall now lets in the
  messages by which printers and other devices are found (mDNS) there, also on networks you marked before this
  version. You are told once after the update. `docs/PORTS.md` says how to take it out again. Tried in a virtual
  machine with a pretend printer; printing was not tried.
- Ten desktop widgets in Nizho's own look: Clock, analog clock, calendar, world clock, Battery, Power mode,
  Quick toggles, timer, Media and Privacy. A new account starts with the clock on its desktop, and files on
  that desktop line up from the right. Nothing changes on the desktop of an account you already have; the
  widgets are in Plasma's own widget list. Tried in a hidden session on a development computer, not yet in a
  Nizho image.
- "Edit widgets" in the desktop's menu, for accounts made with this version: move, resize, add and remove the
  desktop's widgets on a grid, with the pointer or the keyboard. The places are kept for each screen size.
  If it does not fit a new Plasma or does not load, the account has Plasma's own desktop. Tried in a hidden session
  on a development computer, not yet in a Nizho image.
- In Dark, the wallpaper is now Emerald Waves. In Light it is the same ribbon at the same place, in colours that
  change through the day, dark blue at night. The wallpaper changes with the look. A wallpaper you chose stays; an
  account that never chose one gets Emerald Waves in Dark at the next sign-in. The Ribbon chosen in Plasma's own
  window before this version counts as Nizho's own and changes once. Tried in hidden sessions on a development
  computer, not yet in a Nizho image.
- After sign-in the wallpaper comes first, then the top bar and the dock together. It is the Ribbon at the light of the
  hour, Emerald Waves, the Dot style's or your own picture; with a slide show, a colour, or different wallpapers
  on two screens the start looks as before. Tried in hidden sessions on a development computer, not yet in a Nizho
  image. The Nizho logo is meant to stay until the sign-in page or the desktop is there. Not yet seen on a real screen.
- A screen saver, on from the start: after 3 minutes without use, while plugged in, the Nizho mark and slow light cover
  every screen, and any input ends it. It is not a lock. Settings, Appearance has a switch for it. Tried in hidden
  sessions on a development computer, not yet in a Nizho image or on a real screen.
- Updates holds back a version you went back from until a newer one comes, and "Use it again" brings it back. Tested with
  stand-in programs, not yet tried in a Nizho image.
- `docs/FIX-IT.md` says what to do when something doesn't work, sorted by what you see, and `docs/PRINT-THIS.md` is two
  lists for paper. Checked against Nizho's own files; the steps with Windows have not been tried on a real computer.
- GitHub is meant to keep a public record of the commit and workflow that built each system image and installer.
  `docs/BUILD-ATTESTATION.md` says how to look it up. Not yet run on GitHub.
- Dot style, off unless you choose it in Settings, Appearance: black and white with a signal-orange or Nizho-green
  mark, the ribbon wallpaper drawn in dots, pixel icons, a dot-matrix clock in the top bar and thirteen widgets of its
  own. Going back to Nizho brings back your accent, icons, wallpaper and top bar clock and takes only its own
  widgets away. What was checked where is in `docs/FEATURES.md`; the switch has not yet run on a built image.
- Phone Transfer sends one file to a phone on the same network, with no app on the phone. The phone scans a
  code, and you choose on the computer the number that the phone shows. Tested with automated tests on a
  development computer, not yet tried in a Nizho image.
- A DNS server you set for a network yourself, with its automatic DNS turned off, is the only one asked there,
  also when it isn't encrypted. Settings shows it and can go back to Quad9. Tested with stand-ins, not yet tried in
  a Nizho image.
- Names of a company's VPN are found while it is on. A VPN that claims only its own domains is asked for names under them,
  inside the VPN, without DNS encryption unless its server offers it, and Settings lists the domains. All other names
  go where they went before. A VPN that claims a public ending such as `com` is not asked without encryption. Tried in
  a closed test network, not yet in a Nizho image or with a company's VPN.
- On a network that has only IPv6, Quad9 is asked at its IPv6 address, so names are found there. Tried in a closed test
  network, not on a real one.
- Settings names the ports that another program opened in the firewall, and asks if they stay open. It can't tell
  which app uses them. Tested with stand-ins, not yet tried in a Nizho image.
- Crest has pages for Clipboard, Timer, Files, Projects, System and Privacy beside its Home. Tried in hidden
  sessions on a development computer, not yet tried in a Nizho image.
- The Updates app says when no automatic check for updates has worked for two weeks, or when the
  checks work but the newest version they found is older than that. Tested with made-up times only.
- Backup page in Settings and `nizho-backup`: encrypted backups of your files to a
  drive you choose. Tested on a development computer and, for the page, in a VM; not
  with a real drive.
- Backup: a drive that goes away in the middle no longer counts as a finished backup, a wrong clock or a journey no
  longer makes an older copy "the newest" or removes the copy just made, and a drive with a new name is found again.
  Once a week the saved files are counted, and Settings says so when some are gone. One damaged file no longer holds back
  the others, and a restore that was cut off can be done again in the same folder. A daily backup that was missed starts
  three minutes after the drive is connected. Nizho opens that drive for it and closes it again, and the backup stops when
  you eject the drive. Tested with the real restic on a
  development computer, not yet in a Nizho image.
- `nizho-import`: copies files in from a Windows or macOS drive. Tested with
  temporary folders only.
- "Report a problem" in Settings: you write in the window, and GitHub's form opens with the text in its fields. Before,
  the address did not fit the form, so a text could be lost. It adds the failed services, by name only when the name
  comes with the system, and what Nizho noted about the last update. Tried in a hidden session on a development
  computer; the filled form was not yet seen on GitHub.
- `nizho-hwreport` and `docs/HARDWARE.md`: a hardware report for bug reports, and
  the list of the one tested laptop and what is untested.
- Phosphor tile icon set for the Nizho apps and common KDE apps. Firefox and Trash
  keep their own icons. A critic panel scored it about 6.7 against 6.5 for the old
  set, a small gain.
- Language and keyboard page in setup. Not yet run in a booted image.

- `docs/EVIDENCE.md`: one status, one test kind and one build family for every
  claim, the rule that ArkaOS results are never reported as Nizho results, and
  the current status of the ten main claims.
- `NOTICE.md`: third-party material, the fonts installed from Fedora packages,
  and the assets whose origin the repository does not record.
- Test log entry for the first checks on a published Nizho image (2026-11-09, in
  a VM only).

### Changed
- The backup leaves out Podman's images and containers, with the programs installed in them. Volumes are still saved as
  far as your account may read them. Settings, Backup says so. Tested with made-up folders, not yet tried in a Nizho image.
- When a backup fails, Settings says why, with one next step, until a backup works again. Tested on a development
  computer, not yet tried in a Nizho image.
- Nizho no longer looks for AirPlay speakers on the network, so they are not found. Not yet tried in a Nizho image.
- Fedora's own app source is no longer added on new installations. A computer that already has it keeps it. Not yet
  tried in a Nizho image.
- New start menu: the night Ribbon under short names for Nizho, the previous version, Windows and the
  firmware settings. Tried in a virtual machine, not on real computers yet.
- `docs/RELEASE-VALIDATION.md`, `docs/FIELD-NOTES.md` and `docs/DP2.md` now say
  that their older results come from ArkaOS builds. `docs/TESTING.md` no longer
  names a removed crate or a built-in login.
- Dependabot also watches `archon-service`.
- Firefox's tracking protection is now set to Strict once, also in the Firefox profile you already have. If a
  site doesn't work, switch the shield off for that site, or choose Standard or Custom in Firefox's privacy
  settings; your choice then stays. If you had switched off a part of it before, please do that once more.
  Tried with Firefox 162 on a development computer, not yet in a Nizho image.
- If you go back to an older Nizho and then forward again, look at Firefox's privacy settings: they can show
  Custom with tracking protection off in normal windows. Choose Strict again if you want it.
- The dock is now started by a user service, not by `/etc/xdg/autostart/nizho-dock.desktop`. The update removes that
  file, unless you had edited it: then it stays, and two docks start. In that case delete it with
  `sudo rm /etc/xdg/autostart/nizho-dock.desktop` and sign in again. Not yet tried in a VM.
- The Privacy dashboard no longer shows a privacy score. It lists each setting as
  Configured or not.

### Known Issues
- Everything above is untested on real hardware.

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
  App Library (app store), Permissions, Settings, WiFi, Sound, Update, Welcome.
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
