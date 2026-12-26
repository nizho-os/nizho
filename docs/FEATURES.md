# What has been built since DP1, and how each part was tested

This page was moved out of the README. Most "Tested in a VM" lines record ArkaOS builds, made before the project
was renamed Nizho. The first Nizho image was built and booted in a VM on 2026-11-01; what that run checked is in
[TEST-LOG.md](TEST-LOG.md). Entries added later say what they were tested with.


This is source work plus the test results we wrote down along the way. The
rollback and installer results (2026-10-11 and 2026-10-12) are written up in
[Release Validation](RELEASE-VALIDATION.md). The other dated results come
from our own test sessions and are not all recorded in a repo document. Everything
here was tested in a VM on an ArkaOS build between 2026-10-11 and 2026-10-26 unless it says otherwise. "Not yet on hardware" means
exactly that: we haven't tried it.

### Real hardware

- **First boot on a real laptop.** An Intel i5-10210U laptop booted Nizho from
  a USB stick, with the internal disk untouched: GRUB, then the KDE Plasma
  desktop. Wi-Fi, touchpad, display, brightness and suspend/resume worked, and
  `nizho-pulse` read a real temperature sensor. That is one machine, so treat it
  as a first data point.
- **Fixes from that test.** The disk image no longer turns on a serial console,
  which was crash-looping the login there. `scripts/flash-usb.sh` writes and
  verifies USB sticks and repairs the GPT. Browser audio socket access and
  the app store's user-level Flathub setup were fixed in the source. None of these is
  confirmed on the laptop yet. An install from Flathub did complete in a
  VM.
- **nizho-pulse.** A read-only *System Health* view (`org.nizho.pulse`, like
  `nizhod`). It only watches, and it says what it can't measure yet. See the
  [design](RELIABILITY-NIZHO-PULSE.md).

### Installing, updating, rolling back

- **Automatic app updates.** A daily user timer (`nizho-app-update.timer`) runs
  `flatpak update --user` for the apps you installed and the runtimes they use, at a
  random time within an hour of its daily slot and at the lowest CPU and disk priority.
  It runs only on mains power and skips when NetworkManager reports a metered connection
  or no network. An app is not updated automatically when any permission entry in its update's
  metadata differs from the installed version (folders, sockets, devices, bus names, USB devices,
  portal policies, or anything unrecognised), including a change of order; only identical
  permissions update automatically; App Library's Update apps installs it, and does not list the new
  permissions yet. If the permissions of either version cannot be read exactly as Flatpak's
  own parser (GLib KeyFile) reads them, the app waits too. An app whose incoming version is
  marked end-of-life, or rebased to a different app, waits as well, because Flatpak's
  unattended update would follow a rebase without comparing the new app's permissions. That
  mark comes from the remote's summary (`flatpak remote-ls --all`, Flatpak 1.18.6 as in
  Fedora 44); a remote that publishes none, or a rebase marked only in the commit, is not
  covered. If the update list itself looks forged or malformed (a bad app ID, a repeated
  app), nothing is updated that run and the record says it failed. Settings › Updates has
  an "Update apps automatically" switch (on by default) and a line with the last result.
  Settings reads that result from a small file in `~/.local/state/nizho/app-update` (time,
  outcome, counts, app names). Flatpak's own history (`flatpak history`) and the unit's
  runs in the journal (`journalctl --user -u nizho-app-update`) also record the updates, as for any update. There are no
  notifications. Apps that are open keep running the old version until they start again.
  The battery check ignores batteries that belong to a device (a wireless mouse, a game
  controller). The skip rules, the permission comparison and the record are tested in CI against fake
  `nmcli` and `flatpak` programs, and the Settings wording with unit tests. Not yet tested
  in a VM or on hardware.
- **Installer ISO with disk encryption (first version).** `scripts/make-iso.sh`
  builds an installer from the image using Fedora's installer (Anaconda), set up
  in `system/installer/config.toml`. You pick the disk, nothing is written before
  "Begin Installation", and the disk is encrypted (LUKS2) by default. Nizho
  setup creates your account on first boot. Tested in a VM on 2026-10-12:
  install, unlocking at boot, setup with all six settings configured, the
  desktop, and automatic rollback after a broken update. Known problems: the
  installer still shows Fedora's branding, it asks for the passphrase twice, the
  unlock prompt shows the disk's internal name, every restart of an encrypted
  computer (rollback retries included) needs the passphrase, and the 6.7 GB ISO
  is not published. Not tested on real hardware.
- **How Nizho starts.** On a disk opened with a PIN (TPM chip and PIN) or a passphrase, setup
  suggests "Only my disk PIN" (or passphrase): you type it when the computer starts and your
  desktop opens. Anyone who knows it reaches the desktop, and so does anyone with the disk's
  recovery key. The other choice asks for your password as well. On a disk that is not
  encrypted, that the chip opens without a PIN, or that Nizho cannot read, setup suggests
  asking for the password. Settings › General › How Nizho starts shows the present choice and
  changes it with an administrator's password. One account at most is signed in this way, and
  after Log out the login screen appears. Locking the screen and waking from sleep ask for
  the password unless you change that in Plasma's screen locking settings.
  With this choice KDE Wallet is not opened for you: the first app that saves a password in it
  asks you to make a wallet password, and later asks for it once after each start. A wallet
  password left empty is not asked for, but then any copy of the wallet file can be read
  without one. Tested with stand-in files and unit tests only, not yet in a VM or on hardware.
- **Signed updates from ghcr.io.** GitHub Actions builds the image on pushes to
  `main` that touch more than docs, the website, assets or Markdown files, and
  on Mondays and Thursdays. It splits the image into
  small layers, signs it with cosign and uploads it to
  `ghcr.io/nizho-os/nizho` under a version of its own. Computers get it as an
  update only from a Monday or Thursday run, or one started by hand with
  "publish now", and only after a virtual machine has updated to it and started
  (new, not yet run on GitHub; see [RELEASE-GATE.md](RELEASE-GATE.md)). Nizho accepts an image from there only if it
  is signed with the Nizho key (`cosign.pub`). In a VM on 2026-10-17 an unsigned
  image and an image checked against another key were both refused before
  anything was downloaded, and the signed image installed and booted. A later
  update downloaded 5 of the 65 layers (863 MB instead of 5.3 GB). New installs
  take their updates from there. Not yet on hardware.
- **Updates never restart the computer on their own.** They download in the
  background. The Updates app shows the installed version, any downloaded
  update, whether a restart is needed and whether a previous version is
  available. You choose when to restart. Checking and downloading ask no password of the
  person signed in at the computer; going back to the previous version, and downloading a
  version that did not finish starting, ask for an administrator's password. While such a
  version is held back and Nizho cannot find out which version is offered, nothing is
  downloaded; the next daily run tries again. With packages added to the system image a
  version is not held back. The policy is checked in CI, not yet in a VM.
- **Automatic rollback after a bad update (greenboot, with two fixes).** After
  you restart into a new version, start-up checks run. If the version fails
  them, or fails before the desktop starts, the computer restarts and, after
  three failed boots, goes back to the previous version. Stock greenboot 0.16.4
  never recorded which version to go back to, so Nizho fixes that. It also
  arms GRUB's boot counter when an update is staged, so a kernel or early-boot
  failure falls back too, instead of waiting at a recovery screen.
  - VM, 2026-10-11: a broken update went back after three failed boots, an
    update that could not start went back within about 30 seconds, a healthy
    update stayed across restarts, `sudo bootc rollback` still worked by hand,
    and the test files in `/home` and `/var` were unchanged.
  - One real laptop (i5-10210U, USB stick), 2026-10-12: the broken update went
    back after three failed boots and the healthy update stayed across two
    restarts. An update that fails before the system starts has not been tried
    on hardware.
  - If applying an update fails at shutdown (for example a full `/boot`), Nizho
    keeps the version you were on. Stock greenboot would roll that healthy
    system back to an older one
    ([greenboot-rs#219](https://github.com/fedora-iot/greenboot-rs/issues/219)).
  - The installer gives `/boot` its own partition. On 2026-10-17 a broken update
    rolled back on such an install even with the Nizho greenboot fix switched
    off, because the trigger is stopped together with `/boot` there (reported as
    [greenboot-rs#218](https://github.com/fedora-iot/greenboot-rs/issues/218)).
    USB images have no separate `/boot` and rely on the fix.

### Privacy and security

- **Privacy in Settings, without a score.** The Privacy page lists each of six settings as
  in place or not and says how long ago it was checked, with the log of what Nizho recorded and
  the permissions of Flatpak apps. The old names (`nizho-dashboard`, `nizho-perms`, `nizho-sound`)
  open these pages and the new Sound page. Checked with stand-in services on a build computer,
  not yet in a booted image or on hardware.
  `nizhod` still publishes a number on D-Bus as `PrivacyScore`. It is an
  internal number and no Nizho program reads or shows it. It runs from 0 to 90
  and every point comes from a setting that `nizhod` checked. It used to add 10
  fixed points for "telemetry blocked" and "tracking blocked". Nothing checked
  those, so they were removed.
- **How we word privacy.** Firefox's tracking and fingerprinting-script blocking
  reduce some tracking. They do not prevent fingerprinting. *Configured* means
  the checked setting is in place, not "you are protected". A check that is
  missing or stale shows as unknown. See the [threat model](THREAT-MODEL.md).
- **Firefox is not silent.** A new profile contacts Mozilla and Google before you type
  anything: block lists, Safe Browsing lists, a country lookup, media plugins and more.
  The weather card of the New Tab page is off by default, because it asked Mozilla for
  the place of your IP address and its weather when Firefox started (measured 2026-12-23,
  Firefox 162.0, from India, not yet in a Nizho image). The hosts we saw, and how to
  turn weather back on, are in the
  [threat model](THREAT-MODEL.md#what-firefox-contacts-before-you-do-anything).
- **What the sandboxed browser check reads.** `nizhod` confirms that
  `/usr/bin/firefox` resolves to the sandbox wrapper, that the wrapper passes
  `--tmpfs /home`, `--unshare-pid` and `--cap-drop ALL` to bubblewrap, that the
  real browser program is present and that bubblewrap runs. It reads the
  installed files. It does not start a browser or test that the sandbox holds.
  When the check fails, the event names the reason.
- **Firewall on by default.** An Nizho firewall zone rejects connections other
  computers try to open to this one. `nizhod` checks the zone's actual rules and
  policies, not just its name. Setup, the dashboard and the tray show the result.
- **Encrypted DNS, with two exceptions.** On a network that blocks encrypted DNS
  (some hotels and sign-in pages), the dashboard notices that names aren't
  resolving and offers to allow unencrypted DNS **on that network only**. It then
  shows *Off on this network*, and other networks stay strict.
  The exception is the NetworkManager setting `connection.dns-over-tls=no` on
  that connection, together with the routing domain `~.` in its DNS search list.
  With both, that network's own server is the only one asked: Quad9 is not asked
  beside it, unless another network that was not allowed, or a VPN, is in use too. Settings
  names the server that is asked, and says so when a DNS server typed into the
  network's settings is not used.
  Because of that entry, NetworkManager may no longer use the domain name the
  network announces, so on such a network a short name like `nas` may need its
  full form (`nas.home.lan`). Any program running as the desktop user can set it without a
  password. `nizhod` writes an event with the connection name when it first
  sees a connection using the exception and another when that ends. The events
  are informational. `nizhod` forgets what it has seen when it restarts, so a
  connection that is still excepted is logged once more.
  The second exception is a DNS server you set for a network yourself, with that
  network's automatic DNS turned off. `nizhod` then asks only that server there, also
  when it isn't encrypted: lookups are encrypted if the network's connection asks for it,
  or if the server was typed with its certificate's name. If it does not answer, no other
  server is asked. Other networks keep Quad9, and when one of them is in use at the same
  time, both are asked. While a VPN brings its own DNS for all names, only the VPN's server
  is asked. Settings shows the server and whether it is encrypted, and has a
  button that goes back to Quad9. Tested with stand-in tools, not yet in a VM or on a laptop.
- **Kernel hardening.** Stricter kernel boot options (memory wiping, lockdown in
  integrity mode, and others) and some runtime settings. User namespaces stay
  on, because Firefox's sandbox and Flatpak need them.
- **Fewer false alarms.** The tray only warns about a problem that lasts about
  30 seconds, so a firewall that is slow to start, or a setting `nizhod` fixes at
  once, no longer shows a popup. When a setting comes back on its own, the log
  says *Setting confirmed again*. Tested in a VM on 2026-10-14.
- **KDE Connect is off by default.** While it runs, it makes the computer
  visible to phones and computers on the same network. It no longer starts at
  login, from the tray or from Dolphin's right-click menu. Settings › Devices
  has a switch that starts it now and at every login, and turns it off again.
  Opening the KDE Connect app also turns it on until you log out. Tested in a VM
  (2026-10-20 and 2026-10-25): it started and stopped, port 1716 opened and
  closed, and it came back after logging in again. Not tested with a real phone.

### Desktop

- **New setup and a Light/Dark look (Fedora 44 candidate).** A rewritten
  first-boot setup: choose Light or Dark, create your account, see where each
  privacy setting stands right now, then sign in. The login screen, desktop,
  icons and every Nizho app follow that choice, and Settings › Appearance
  switches it later. The first desktop starts in the Nizho look, and the boot
  logo stays centred when the display changes resolution. Tested in a VM in both
  looks. Not yet on hardware.
- **Dock.** A dock at the bottom replaces the taskbar: pinned and open apps,
  icons that grow under the pointer, a small label with the app's name, a dot
  under running apps, a divider before Trash, and a bounce while an app starts.
  The desktop behind it is blurred on computers whose graphics run KDE's blur
  effect (not in a VM without 3D). It hides only when a window covers it and
  comes back at the bottom edge. Right-click it to keep it always visible or to
  change apps and sizes. It is
  [Crystal Dock](https://github.com/dangvd/crystal-dock) with an Nizho patch
  (see `desktop/crystal-dock/`). Full-screen apps hide it, and it does not come back at
  the edge until you leave full screen. Tested in a VM (2026-10-18). Not yet on
  hardware.
- **Launcher.** The button at the top left, or the Meta key, opens a panel
  instead of KDE's full-screen menu: a search box for apps and settings, your
  pinned apps, all apps from A to Z in two columns (or as a grid), and Lock, Log
  Out, Restart and Shut Down. In English, 13 KDE apps have plain names with their
  own name below, such as Files and Dolphin; searching finds both. While you type, the
  panel is only as tall as its results. Right-click an app to pin or unpin it.
  The app list and search are Plasma's own, so newly installed apps show up, and
  the panel follows the Light or Dark look. New accounts get it. An older account
  keeps KDE's menu until you right-click it and pick *Show Alternatives*. An
  earlier version was tested in a VM (2026-10-20) with mouse, keyboard and the
  Orca screen reader, in Light and Dark, at 150% scaling, and on two virtual
  screens. This layout ran in a test session only (2026-12-22), not yet in a VM
  or on hardware.
- **Top bar on every screen.** Each screen gets the bar with the launcher, clock
  and tray, including a screen plugged in later. A bar you remove from a screen
  stays removed. Tested in a VM with two virtual screens (2026-10-20). Not yet
  with real monitors.
- **One menu in the top bar.** A button beside the clock shows network, sound
  and battery, and opens one menu for Wi-Fi, Bluetooth, sound, brightness,
  battery, notifications and clipboard history, with rows for drives, printing
  and media when there is something to show. The media row says "Title hidden" and
  keeps its buttons while the screen is shared or recorded, or when it can't tell
  (the same rule as Crest, below). KDE's own tray icons for these go;
  other apps' icons stay. A tray icon you set to always show, or add back, stays.
  The clipboard icon is switched off, not removed: to have it back, open the
  tray's settings and set Clipboard to *Always shown*. On an account that already
  has a bar, the button moves beside the clock one sign-in after the update, if
  you had not moved it. If you remove the button, the tray icons come back when
  you sign in again. If you go back to the last image before the menu, the tray
  icons come back when you sign in. An older image than that leaves the battery,
  display, drive, printer, keyboard and media icons out of the tray: set each one
  to *Always shown* in the tray's settings. The workspace mark follows your
  accent colour. Tested on the build computer: the menu with stand-ins for the
  devices, and the panel change in a hidden KDE session. Not yet tested in a VM
  or on hardware.
- **Window snapping.** Meta+Left or Meta+Right puts a window on half of the
  screen. Dragging it to a screen edge shows a preview. This is KDE's own tiling,
  unchanged. Tested in a VM (2026-10-25) with the keyboard and by dragging. Not
  yet on a touchpad.
- **Two docks.** Classic (Crystal Dock) is the default. Settings › Appearance ›
  Dock can switch to the Ribbon Dock, Nizho's own: pinned and running apps, the
  desktops, the app grid and the Trash in one strip. Pinned apps move over with
  the switch. If the Ribbon Dock keeps failing, Classic comes back and Settings
  says so; choosing Classic there keeps it. The Ribbon Dock, the switch and the
  way back were tested in a private KWin session (2026-12-23), not yet in a full
  session, a VM or on a laptop.
- **Move the dock.** With Classic, Settings › Appearance › Dock has Bottom, Left
  and Right; with the Ribbon Dock it has Centre and Left. Each dock keeps its own
  choice, and Settings restarts the dock that is on. Changes that follow each
  other within a moment share one restart. Ten changes in ten seconds left one
  dock running, with the last choice (2026-12-23, stand-in docks under a private
  systemd). Moving Classic was tested in a VM (2026-10-25), before the dock
  became a user service.
- **Popups with cut corners.** Notifications, the volume and brightness popups,
  the calendar, the tray and the launcher have corners cut at 45 degrees, like
  the peaks in the Nizho mark and wallpaper, with a thin border and a soft
  shadow. The launcher's search field, highlights and tiles match. It is part of
  the Nizho Plasma style, so it follows Light and Dark. Tested in a VM
  (2026-10-20).
- **Lock screen picture.** The lock screen shows the desktop's picture, or one of
  your own that you choose in Settings › Appearance. It is darkened there,
  so the white clock stays readable. A picture you chose stays when you change the
  look or the wallpaper. The login screen keeps its own picture. Not yet tested in
  an image.
- **The Ribbon opens after a start.** On the first desktop after the computer
  starts, the Ribbon rises strand by strand into the full wallpaper. It does not
  play after a lock or sleep, with your own wallpaper, or with Reduce motion on.
  Settings › Appearance has a switch for it. Not yet tested in an image.
- **Tray.** New accounts' trays leave out Weather and Vaults. Both can be
  switched back on in the tray's settings. Tested in a VM (2026-10-20).
- **App icons.** Nizho's settings apps and 14 everyday KDE apps have icons drawn
  as one family, most with a folded ribbon. Small sizes use simpler drawings, and
  pale icons get a darker edge on the light look. Firefox and LibreOffice keep
  their own icons, and so do most apps you install. Not yet tested
  in a VM or on hardware (2026-12-22).
- **Night light.** Settings › Appearance has a switch for warmer screen colours
  from 8 pm to 6 am. KDE's own schedule looks up your location by default. This
  one uses fixed times, so the switch asks for no location (we read this in the
  schedule library's source and did not check it with a network trace). Tested
  in a VM (2026-10-25): KWin reported Night light at 4500 K when on and 6500 K
  when off.
- **Reduce motion.** Settings › Appearance has a switch that turns off most
  window, menu and desktop animations, using KDE's own animation setting.
  Turning it off returns to KDE's normal speed. Tested in a VM (2026-10-25): the
  setting is written and removed, KDE's change notice is sent on the session bus,
  and Settings shows the real value when reopened. We did not time the
  animations.
- **Natural touchpad scrolling by default** (content follows the fingers). It
  can be turned off in Settings › Devices › Touchpad. The default was tested in a VM
  with a virtual touchpad. Not yet on a real one.
- **Installing apps shows what they can reach first.** `nizho install NAME`, and
  the App Library's Install button, print what a Flathub app asks for in plain words
  (all your files, every device, the internet and so on) and ask before
  installing it for your account only. The text comes from Flathub's published
  metadata. It limits nothing by itself and does not make an app safe. We read
  the prompt and permission text against Flathub from the build machine and did
  not run a full install. `apps/test_nizho_install.py` runs in CI. Not tested in a VM or on hardware.
- **Keyboard shortcuts page.** Meta+/ opens a list of the Nizho shortcuts and
  KDE's window, split-screen and desktop shortcuts. Each key on it was checked
  against KDE's shortcut settings or is set by an Nizho component. In a VM
  (2026-11-01) we pressed most of them for real and the result matched the page;
  Alt+`, Ctrl+F3 and Meta+Ctrl+Shift+arrows were not pressed, and two more were
  pressed without checking the result. The list is in
  [docs/SHORTCUTS.md](SHORTCUTS.md). Not yet on hardware.
- **Touchpad gestures you can choose.** Settings › Devices › Touchpad shows every
  gesture with a drawing and lets you give each swipe with three or four fingers one
  of 16 actions, or pick a ready-made set. Until you change one, three fingers up
  opens the overview, and three down closes it again or shows the desktop (our KWin
  plugin, `desktop/kwin-gestures`). The others are KWin's own. Opening and closing the
  overview moves with your hand, as KWin's own swipes do. Showing the desktop and most
  other actions happen once, as soon as the direction is clear. The page also sets natural
  scrolling, scroll speed and tap to click through KWin, and shows only what the
  touchpad can do. New accounts with a touchpad that reports four fingers see one
  short tip after the First apps window. Tested with made-up swipes in a KWin 6.7.4
  without a screen, and with unit tests; not in a VM. On a real touchpad only an older
  version was tried, without the choices and without moving with the hand. Listed in
  [docs/SHORTCUTS.md](SHORTCUTS.md).
- **Three spaces.** New accounts start with three virtual desktops and the top bar
  shows KDE's space switcher. Older accounts get two more once, at login. We have
  not seen the switcher working: our test session has no window manager. Not
  tested in a VM or on hardware.
- **Tamil and Hindi typing.** Setup's language page can add a second way to type: Tamil by
  sound, Tamil99, Hindi by sound or Hindi InScript. Picking Tamil or Hindi as the language
  suggests the by-sound one. The Windows key and Space switch to it and back. Tamil by sound
  is our own table (`system/typing/ta-nizho.mim`), because m17n's turn "vanakkam" into
  வனக்கம். It is a fixed set of rules: it does not learn or suggest words, so a short "pesu"
  gives பெசு and பேசு needs "pEsu". It uses fcitx5, which runs only for people who chose one of
  these (about 25 MB in our test). fcitx5's own clipboard history is off. Each app starts in the
  normal keyboard. fcitx5 keeps Tamil and Hindi out of a password box only when the app marks
  the box as hidden text. In a VM on 2026-12-22 the password boxes of Firefox and of Nizho
  Settings (a GTK app) stayed in the normal keyboard; no other app was tried. Since Qt 6.11 a password box in a QML window
  does not, so in KDE's administrator password window the switch keys turned Tamil on and the
  letters were readable until Space (seen in a VM on 2026-12-22). While typing is on, that
  window now starts without the typing program (`system/nizho-polkit-agent-env`) and takes
  the normal keyboard only; this is checked in a hidden desktop, not yet in a booted image.
  Other QML password boxes are not changed and may still take Tamil letters; the Wi-Fi password
  box in the network list is one we have not tested. To change it later, use
  Settings > Devices > Tamil and Hindi typing; it starts the next time you sign in. A running
  fcitx5 writes its old choice back when it exits, so Nizho writes yours again at sign-in. With
  typing on, Plasma's on-screen keyboard does not start. Tested on 2026-12-13 with Fedora 44's
  KWin 6.8.4 in a hidden desktop with simulated key presses, in GTK and Qt text boxes. Not yet
  tried in a booted image, on the lock screen, in Firefox or on hardware.
- **Language and keyboard in setup.** Setup has a page where you pick a language
  and a keyboard layout from lists on the computer; picking a language suggests a
  layout. The choice is applied at account creation with `localectl` and the
  session's keyboard settings (`system/nizho-oobe-apply`). Nothing is looked up
  online. Unit tests check the locale and layout names, and `scripts/test-oobe-apply.py`
  runs the helper with stubbed tools. A preview render of the page was made. It has
  not been run in a booted image, and we have not checked how much of the desktop is
  translated into each language.
- **Computer name and wheel tutorial in setup.** Setup now asks for a computer
  name (default `nizho`, which is the same on every Nizho computer) and ends with
  a short practice of the format wheel. We checked each page as a screenshot of
  the real window. It has not run at a real first boot.

- **Serial ports.** The person logged in at the computer can open USB serial ports, the kind that
  Arduino and ESP32 boards use (`/dev/ttyUSB*`, `/dev/ttyACM*`), without joining a group. Not over
  SSH, and not serial ports that are not USB. Checked by reading the udev rule and with
  `udevadm verify`; no board has been tried.

### Working with files

- **Convert files from the right-click menu.** In Dolphin, *Convert to* turns
  pictures into PNG, JPEG, WebP or PDF, a PDF into one PNG per page or a smaller
  PDF (pictures reduced to 220, 150 or 72 dpi by level; nothing is kept if it would not be smaller),
  sound into MP3, FLAC, WAV, Ogg, Opus or AAC, and video into MP4 (H.264), MKV or
  WebM, or just its sound as MP3. The copy is saved next to the original, or in
  Downloads if that folder is read-only, and never replaces a file. Each converter (ffmpeg, Pillow, poppler, Ghostscript)
  runs in a sandbox with no network access. Long sound and video conversions
  show progress, and stopping one leaves no half-made file behind. Tested in a VM
  (2026-10-19 and 2026-10-20). Not yet on hardware. Dolphin's preview of a very
  short H.264 video (about 2 seconds) can look scrambled. The file itself is fine.
- **Make files smaller, put them in a ZIP, and turn Word files into PDFs.**
  *Make smaller* (in Dolphin's right-click menu and on the format wheel) shrinks
  a JPEG, PNG or WebP picture (scaled down to at most 2560 pixels on its longest
  side, JPEG and WebP saved at quality 78, camera and location details not copied
  over), a sound into an MP3, a video into an MP4 no wider than 1280 pixels, or a
  PDF. A smaller copy is only kept if it really is smaller; otherwise it says so.
  *ZIP* on the wheel puts any file in its own ZIP. A ZIP bundles a file; it does
  not make pictures, sound or video smaller. Word, Excel and PowerPoint files (and
  their OpenDocument twins) become PDFs through LibreOffice. A PDF that has text
  can become a Word file, but the layout will differ, and a scanned PDF is refused
  for Word (its words can be saved as plain text with English text recognition
  instead, see below). Everything runs in the same sandbox with no network access.
  Tested first with real files on the development laptop (2026-11-01). The same
  day, in a booted VM running the image's own sandbox ([TEST-LOG.md](TEST-LOG.md)):
  a photo, a PNG, a WAV to MP3, a song, a video (H.264, so the OpenH264 encoder
  works in the image), ZIP, Word and Excel to PDF, and PDF to Word. A scanned PDF
  made no Word file and a GIF was not shrunk. Not yet on hardware.
- **More converter options in the source.** `nizho-convert` can also save the
  words in a picture or PDF as a text file (Tesseract, English only, can make
  mistakes), write AVIF, TIFF and BMP pictures, make files smaller at Light,
  Medium or Strong or aim for under 10 MB or 25 MB, black out boxes in a video,
  bleep out parts of a sound or video, draw on a picture, and split or join sound
  and video. These are tested by `scripts/test-nizho-convert.py` and
  `scripts/test-edit-window.py` in CI. No test of them in a booted VM is recorded
  here, and the Light, Medium and Strong levels are settings, not promised sizes.
- **Remove hidden details.** Photos, PDFs, sound and video files often carry
  details you can't see: where a photo was taken, the camera, the author's name,
  the software that made a document. *Remove hidden details* in Dolphin's
  right-click menu saves a copy without them, made by
  [mat2](https://0xacab.org/jvoisin/mat2) inside the same no-network sandbox. It
  works on PNG, JPEG, WebP, GIF, BMP, TIFF, PDF, MP3, FLAC, Ogg, WAV, MP4 and AVI
  files. It removes what mat2 knows about. It cannot remove what is in the
  picture or sound itself. Pictures are saved again, which can change a JPEG
  slightly. Tested in a VM (2026-10-20): a photo's camera and author, a video's
  GPS position and a PDF's author were gone from the copies.
- **Format wheel and edit wheel.** Drag a file, press Meta+Alt+C, and a ring of
  the formats that file can become appears at the pointer. Drop the file on one
  to convert it. Meta+Alt+E shows a ring of edits instead. *Convert with the
  format wheel* and *Edit with the edit wheel* in the right-click menu open the
  same rings for clicking. The ring is a flat octagon with cut corners; the choice
  under the pointer is outlined, the middle shows the file's name, and a short
  green tick on the middle's edge points at the choice. The shortcuts can be changed in System Settings › Shortcuts.
  Tested in a VM (2026-10-26) with a real drag from Dolphin: the format wheel
  converted a picture to WebP and left the original alone, and the edit wheel
  opened the crop window. Drags from Gwenview and Firefox were tested on
  2026-10-19. That was the earlier round look; the octagon look (2026-10-27) has
  only been checked in screenshots. Not yet with a real touchpad.
- **Crest.** While a music app plays, a tab at the top edge of the screen shows
  the title with play or pause; opened, it is a panel with the cover, the
  position and previous, play and next. Only apps that report to the desktop
  (MPRIS) show up. Firefox does once a page plays sound; a private window shows
  only "Firefox is playing media", and a private session does not show up. Title,
  artist, cover and player names are shown only while the camera and microphone
  dots are on, have a reading and report no screen sharing or recording;
  otherwise the tab says only "Playing" or "Paused" and
  the panel says why. When sharing starts, the title can stay visible for a
  moment, until the dots have noticed: usually for less than half a second, and
  the longest we measured in a VM was about 1.7 seconds. After sharing ends it
  stays hidden for about five to seven seconds. The dots see screen captures that
  go through PipeWire, not every way a screen can be recorded. Meeting mode hides
  Crest completely. Settings › Desktop has a switch that turns Crest off for your
  account. Tested in a hidden desktop session on the build computer with a
  stand-in player (2026-12-23) and with Firefox 153 (2026-12-24), in a VM
  without Firefox (2026-12-25), and on one laptop with a test copy of the Firefox
  part (2026-12-25). The wait after sharing was added after that VM run.
- **Edit from the right-click menu.** For a picture: *Crop* (drag the corners, or
  pick 1:1, 16:9, 3:2, 4:3 or 3:4), *Black out parts*, *Add a background* (a
  colour or gradient, and how much room to leave) and *Rotate left* or *right*.
  For PDFs: *Merge into one PDF* (select two or more) and *Split into pages*. For
  sound and video: *Trim* (type a start and an end). The result is a copy next to
  the original and never replaces a file. The work runs in the same no-network
  sandbox as converting. *Black out* replaces the pixels in the copy, so what was
  under a box can't be read back from the copy. It does not touch the file's name
  or its hidden details (use *Remove hidden details* for those).
  Tested in a VM (2026-10-26) with a real mouse and keyboard: the menu entries for
  rotate right and merge, and the crop (opened from the edit wheel), add a
  background and trim (MP3) windows. The other menu entries were seen but not
  clicked. Split into pages and trimming an MP4 ran in the VM from the command
  line. Black out's drag was checked in the VM, but its button was only clicked
  outside it. WebM trimming was checked on the build machine. The other sound and
  video formats were not tested. Not yet on hardware.

### Battery

- **60 Hz screen on battery.** A switch in Settings > Battery, off until you turn it on. On
  battery the built-in screen goes to its 60 Hz mode at the same resolution; plugged in, it goes
  back to the rate you had, a few seconds after the change. External screens are not touched. A
  rate you pick yourself while on battery is left alone. The switch is shown only when the screen
  has a 60 Hz mode and a faster one. Tested with a fake screen and in a hidden KWin with a
  made-up 165 Hz mode and a stand-in UPower. Not tested in a booted image or on hardware.

### Your files and your hardware

- **Backup page in Settings.** Choose a drive, back up now, and get a file back.
  `nizho-backup` (commands `setup --to`, `now`, `status`, `list`, `restore PATH --to`,
  `tidy`) saves your home folder to the folder you choose with restic, encrypted, and
  prints a recovery key once. A daily timer runs it after setup and skips the day when
  the drive is not plugged in. On battery at 20 % or less the daily run waits and starts once
  you plug in; Settings > Backup says so, and Back up now still runs. It does not back up the system, is not an offsite
  backup, never overwrites files when restoring, shows no progress, and does not tell
  you when a scheduled backup fails. Restoring one file means typing its path. Facts
  and limits: [BACKUP.md](BACKUP.md). Tested on a development computer against restic
  0.19.1 with temporary folders (make a backup, delete a file, restore it, compare;
  the backup folder holds no file names or contents in the clear; a wrong key and a
  backup folder inside home are refused), and the tests run in CI. The Settings page
  was clicked through in a VM: set up, back up, get a file back. Not tested with a
  real external drive, on hardware, or in a built image.
- **nizho-import.** `nizho-import scan SOURCE`, `files SOURCE --dry-run` and
  `files SOURCE` copy documents, pictures, music, videos, desktop and downloads from
  a mounted Windows drive, a macOS home folder or any folder into your home folder.
  It never changes the source, never overwrites your files (a different file with
  the same name is kept as `name (imported).ext`), and skips identical files. It
  leaves out apps, browser profiles, passwords, keychains and mail. It does not
  unlock encrypted drives. Facts and limits: [IMPORT.md](IMPORT.md). Tested with
  temporary folders and files in CI (layouts, name clashes, a read-only source,
  unreadable files, refusal of a source that is or contains your home folder). Two
  tests inject a fault: low free space and a read error. Not tested on a real NTFS
  or exFAT drive, a Time Machine backup, a failing disk, a full destination or
  large amounts of data. It is a command-line tool with no window. Not tested in a
  built image.
- **nizho-hwreport.** Prints a Markdown hardware report to paste into a GitHub
  issue, with serial numbers, MAC and IP addresses, host and user names, Wi-Fi names
  and disk labels left out. `--redact-check` scans the report again and fails if it
  finds an identifier-looking string, which is a safety net and not a promise that
  nothing private is left, so read the report before posting. The checklist at the
  end is filled in by hand. [HARDWARE.md](HARDWARE.md) has the one tested machine and
  a list of what is untested. Tested in CI against made-up file trees, not on a real
  machine and not in a built image.

### For developers

- **VARA and Git.** Under *Advanced options*, setup can install
  [VARA](https://github.com/thulasiramk-2310/vara) (version control with built-in
  undo and integrity checks) and set up Git with the name and email for your
  commits. Settings › Developer tools changes them later and can run a VARA Hub,
  a web view of your repositories that only this computer can reach. The Hub is
  off until you switch it on. VARA is built from its v0.4.4 release. Tested in a
  VM (2026-10-20). Not yet on hardware.
- **Toolbx and the developer container.** Toolbx gives you a Fedora container for command-line tools. The developer container (`nizho-dev`) holds compilers and languages, and `dnf install` in a terminal goes there. Both share your home folder and are not a sandbox. Not yet tested in a VM, see [Installing software](INSTALLING-SOFTWARE.md).
