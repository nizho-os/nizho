# Nizho threat model

Reviewed 2026-10-04. These are implementation boundaries and limitations,
not a certification of the deployed image. See [release validation](RELEASE-VALIDATION.md).

## Privileged changes and local applications

nizhod runs with system privileges to maintain privacy configuration. Status is
readable over D-Bus. Manual `EnforceAll` checks the authenticated bus sender with
polkit before invoking an enforcer. The shipped policy requires administrator
authentication for active local users, denies ordinary inactive/remote sessions,
and does not retain authorization. Denials, service errors, malformed replies
and timeouts fail closed. Periodic maintenance does not require a prompt.
Administrator-supplied polkit rules can change authorization decisions.

`ClosePorts` closes the ports of Phone linking and Remote login on networks that are not
marked as home. It takes nothing from the caller, opens nothing, and asks for administrator
authentication every time (`org.nizho.nizhod.ports`).

`OpenPorts` opens the ports of Phone linking and Remote login on home networks again after
somebody closed them there. It takes nothing from the caller and opens nothing else, and only
the port of a switch that is on. It asks for administrator authentication every time, with the same
action. The service itself does not open such a port again.

`KeepOpen` leaves a port open that somebody opened with another program, and stops asking
about it: until the restart, or for a saved port until it is closed. It opens nothing. It takes
only names of ports that the service itself shows as open or as set to open with the restart; the same port on another kind of
network is asked about again. It asks for administrator authentication every time.

`PutBack` and `UseAgain` change the computer name: back to the default, or to the name
that is missing after going back a version. `Forget` drops the question about a missing choice
and changes no setting. None of the three takes the value to set from the caller, so none can set
something the computer did not have before. For the name each asks for administrator
authentication every time. For a choice about one network `Forget` asks for no password but
is refused outside the active local session: an application running there as the user can
dismiss that question, and could change that network's settings anyway.

Desktop and assistant clients allow a prompt for user-triggered repair. The
assistant's own confirmation is an additional UI step, not a privilege boundary.
An application running as the user can still read that user's files and access
services that grant that user permission.

First-run setup rejects existing accounts and invalid inputs, serializes account
creation, receives passwords on stdin, and revokes setup sudo access on completion.
User-owned preferences must be written with the new account's permissions;
root must not follow paths inside a writable user home. If setup stops part way,
it can be run again with the same username and continues that account, setting
its password again. Physical access during initial provisioning is trusted.

The KWin bridge treats journal-derived window IDs as untrusted: only UUIDs are
accepted for JavaScript interpolation. Scripts use fresh private directories and
files rather than predictable shared paths. This prevents another ordinary
account from preplacing or rewriting the script. Applications sharing the same
user account are not isolated from each other by this mechanism.

## Lock screen

After five wrong passwords in a row the lock screen waits before it asks again: 30 seconds,
then 1, 2 and 5 minutes after each further wrong one, and never longer. The right password
sets the count back. An empty Enter, a question that sleep or Escape called off, and a wrong
finger are not counted.

A small PAM module counts and waits (`desktop/lockscreen/pam_nizho_lock_wait.c`). It is only
in the PAM service `kde`, which Plasma's lock screen asks. The wait comes before the question
for the password, and the count is in a file in the person's runtime folder
(`$XDG_RUNTIME_DIR/nizho-lock-wait`). So the wait goes on when the lock screen's program ends
and starts again. Its clock goes on during sleep and cannot be set. The module never refuses a
password: if its file is missing, damaged or cannot be written, for example because the runtime
folder is full, there is no wait or one of five minutes at most.

What it does not stop:

- Tries in other places. A text console (Ctrl+Alt+F3) and the sign-in screen, which Switch
  User opens, ask other PAM services. There is only the short pause after a wrong password.
- A program that already runs as the person. It can change or remove the count.
- A restart. The count is gone after it, and also when the person has signed out everywhere.
  The next password is then asked for by the disk or the sign-in screen.
- Patience. At one try every 5 minutes, a password that is easy to guess can still be guessed.

If a new version of Plasma does not fit, KDE's own lock screen is used, without this wait.
Settings > General > "Not in this version" says so. Tested with the lock screen of Plasma
6.8.4 on a hidden screen and with libpam, both with a stand-in for the password check. Not yet
tested in an image or on hardware.

## Phone Transfer

Sending a file opens one TCP port on the network in use. A root helper
(`/usr/libexec/nizho-send-port`) does it through polkit, and an active local
session is not asked for a password. So any program running as the active user
can open one such port without a password for up to 30 minutes at a time, and
again as often as it likes, also on networks not marked as home: on one of this
computer's addresses, from port 32768 to 60999, where that user is already
listening, one at a time. Firewall still reads as confirmed meanwhile, because
nizhod allows exactly the rule named in the helper's state file
(`/run/nizho/send-port`, written by root) while that helper runs. Settings, the
dashboard and the privacy notices name the open port. Ordinary inactive and
remote sessions are refused. That is checked when the port is opened: a program
that goes on running after a sign-out or a switch of user keeps its port while
it listens, for up to 30 minutes.

Phone Transfer's own code ends after 10 minutes, and the port closes when the
transfer ends. The longer limit is for a download that is still running then.
The helper looks at least every 10 seconds, and closes the port when the address,
the firewall zone or the rule has changed or the program no longer listens.

The rule is never saved, and firewalld drops it after 30 minutes if the helper
is killed. nizhod no longer allows the rule once the helper is gone. Its check
looks for rules of this shape that the state file does not allow, in use and
saved, in the zones for home networks, for all other networks and for a network
this computer shares. It removes what it finds. A rule left in the zone for a
shared network is only looked for while a network is shared. Until then it opens
nothing. The check runs when firewalld reports a change, when a transfer starts
or ends, and otherwise every 10 minutes, or every minute while nizhod cannot
listen to firewalld.

The phone gets the file through a web page served over plain HTTP, because a
phone's browser will not accept a certificate for an address on a local network
without a warning. On top of that, everything about the file is encrypted by the
page program and opened by the page's script (ChaCha20-Poly1305 in 64 KiB chunks;
keys from the 20-letter key in the code and a one-time X25519 exchange). The key
is in the part of the address after `#`, which a browser does not send.

What this stops, each checked by `scripts/test-send-page.py` and
`scripts/test-send-attack.py`:

- Someone who records the network cannot read the file, its name, its preview or
  the number, even if they also photographed the code.
- A file that was changed, cut short, reordered or replaced by an older
  recording is refused by the page and not saved, and the window does not say it
  was sent.
- A device without the key gets no number and takes no place.

What it does not stop:

- Someone on the same network who alters the connection while the page loads
  (ARP spoofing, a fake access point) can replace the page's script, take the
  key, and read or change the file. Neither device notices. The attack test
  asserts that this still works. The window says so on every network.
- Anyone who can see the screen can scan the code. The number chosen on the
  computer ties the transfer to the one page that showed it: every opening of
  the code gets its own number, a number is given out once, and after the choice
  no other opening is let in, also not from the same address. Someone who has the code and
  can also alter the connection can stand between the two and read or change
  the file; having the code and only listening is not enough.
- The page's address stays in the phone's browser history without the key, but
  the app that scanned the code may keep the whole address.
- Someone who listens can see that a transfer takes place, between which two
  devices, when, and about how big the file is.
- The page does not scan the file for harmful content, and the decrypted file is
  held in the browser's memory until it is saved. Files above the limit
  (500 MiB) are not sent this way.

### Quick Share

Only the images of test branches have this (`NIZHO_QUICK_SHARE` in the
Containerfile). In every other image the window has the browser page alone, and
the root helper refuses the opening described here.

The window's second way, for Android phones, is chosen under *Other ways* and
remembered for the next file (`~/.config/nizho/phone-transfer`; a missing or
damaged file means the browser page). It works only on networks marked as home,
because this computer has to hear the phone's answer.

- For that the same root helper opens UDP port 5353 for the mDNS group
  224.0.0.251 in the zone for home networks, and in no other zone, for as long
  as the code waits and 11 minutes at most. The rules above hold for it too: one
  opening at a time, no password for a program of the active user, named in the
  state file while the helper runs. No TCP port is opened. This computer connects
  to the phone. On home networks the firewall lets these messages in anyway, all
  the time, for finding printers. The helper's own rule matters only where somebody
  took that out.
- Two runs of `/usr/libexec/nizho-send-quick` read what comes from the network,
  each in its own bubblewrap sandbox with a system call filter and no network of
  its own. One has the two sockets of the search and never the file. The other
  has the file and the one connection to the phone.
- Whatever answers the code learns the name this computer gives, which is
  always "Nizho computer", and the file's name, type and size, before a number
  is chosen. Its contents leave only after the right number of the three was
  chosen here and the phone accepted. One wrong choice ends it. A person who
  picks without looking at the phone is right one time in three.
- If a second device answers within 2 seconds of the first, nothing is sent to
  either. A later answer is not noticed; the number check is what stands against
  it.
- The connection uses Quick Share's own key exchange (UKEY2) and encryption
  (AES-256-CBC with HMAC-SHA256). The four digits come from that key exchange, so
  a device that stands between the two gets other digits than the phone, except
  by chance (about once in 10,000).
- Listeners on the network can see that this computer searches for a phone, the
  name of the phone if it announces it openly, the two addresses, the
  name "Nizho computer", and about how big the file is.

`scripts/test-send-quick.py` and `scripts/test-send-quick-window.py` check this
with pretend phones on a pretend network. The window has not been tried with a
real phone.

## Converting and editing files

A picture, video or PDF from someone else can be made to attack the program that opens it. `nizho-convert` opens
such files only in a bubblewrap sandbox: no network, an empty `/run` (no session or system bus), and one folder on
disk to write to. The home folders and the places where drives appear are hidden, except the file itself. The rest
of the system can be read there, `/etc` included. There is no system call filter, so a flaw in the kernel can still
be reached from inside.

The edit window opens none of these files itself. What it shows (the picture, a frame, the waveform, the playing
video and its sound) is decoded in that sandbox and arrives as plain points and sound samples, whose size is checked
first. If bubblewrap is missing, nothing of the file is shown. Looking at a file in Dolphin or in another app is
outside of this: thumbnails and other viewers open it on their own.

Limits: one program may use half of the memory, but at least 3 GiB, up to 512 processes, and at most 30 minutes
(sound and video: as long as the whole file may take, 12 hours). All programs together get 512 MiB more memory than
one program may use, and 1 GiB of swap, when systemd runs your session. That last limit was tested only with a
stand-in for systemd, not yet on a Nizho image.

## Browser boundary

The Firefox wrapper constructs a bubblewrap filesystem with read-only system
files, limited `/etc`, temporary home directories and writable Downloads.
If `~/Downloads` is a link, the folder it leads to is shown at `~/Downloads` instead.
The wrapper follows the link once, checks the folder, holds it open and gives bubblewrap
the open folder, so a later change of the path does not change what is shown. It accepts a
folder of the same user below the home folder, `/run/media/USER` or `/mnt`. It refuses:

- the home folder and everything above it, also under a second name, whole drives, hidden
  folders and all other places;
- folders with keys, saved passwords, settings of programs or a Git project at the top (`.ssh`,
  `.aws`, `.netrc`, `.mozilla`, `.config`, `AppData`, `.git` and other known names);
- folders that a hidden item in the home folder uses: links in the settings, up to four
  levels deep, and the `Exec` lines of autostart entries, user services and their `.d` folders;
- folders that commands are run from (`PATH`, `~/bin`).

A second link on the way is followed only when it lies directly in the home folder, or in
`/`, `/var` or `/mnt` while root owns that folder and nobody else can write there. The browser
runs as the same user and can write in the shown folder, so a link it left there could lead
anywhere, and taking the write permission away does not make such a link trustworthy.

What this does not find: private files under ordinary names, a shell script that names the
folder, or programs in it that someone starts by hand. The user's link decides. The
first start with a new folder says once, in a notification, which folder Firefox can now read
and change and how to undo it. The list of folders that were named is
`~/.local/state/nizho/firefox-downloads`, which the browser can't reach. A program in the
sandbox can keep Firefox from opening by making one of the names above in the shown
folder. When the folder can't be used, Firefox does not start and a window says why; the
log gets the reason without names.

By default the wrapper also binds a saved profile folder,
`~/.local/share/nizho/firefox-profile`, read and write at `~/.mozilla`, so
bookmarks, logins, history and extensions persist, and its cache,
`~/.cache/nizho-firefox`. It refuses a path for either that
is a symlink, not a folder, or owned by another user. `firefox --private-session`
binds neither, and only what it downloads outlives it. The inherited environment is cleared; only
locale, home, path and Wayland runtime variables are explicitly restored. API
keys and arbitrary launcher environment variables are not passed to the browser.
Environment-based proxy settings must instead be configured in the browser.

The wrapper creates PID/IPC/UTS namespaces, drops capabilities, uses a separate
session and terminates with its parent. It starts in the sandbox home. The host
network is shared. Wayland and PulseAudio access is deliberately exposed. Web pages and
Firefox have to ask the desktop for the camera and the screen; PipeWire's own socket, which
would open every camera without a question, is not passed in.
The wrapper starts the browser in a systemd scope named like a Flatpak app, which
is how KWin tells a sandboxed program; KWin then does not offer it the interfaces
for faking input, reading the clipboard in the background, listing windows or
recording the screen. In a VM a plain program lost these interfaces in such a scope;
the browser itself has not been checked yet. If the scope cannot be made, the browser
starts without it, and a browser that is taken over could then use the Wayland socket
to send key presses to other windows. What is left of the Wayland socket still lets a browser
that has been taken over draw over other windows.
Direct audio-server access can record the microphone and the sound other apps play, and can
change the sound setup; it is not a playback-only or portal-mediated grant. Downloads and the saved profile are
readable and writable. Loopback services, such as the VARA Hub on
127.0.0.1:8737, are reachable from the browser. The host session D-Bus is not
bound. The browser gets a socket from xdg-dbus-proxy that allows the file
chooser, camera and screen sharing requests, handing a link to another app, reading
portal properties, Firefox's own org.mozilla.firefox.*
names (how a second launch reaches the running Firefox) and its media player name
(org.mpris.MediaPlayer2.firefox.*, see below); other bus calls are
refused. Because that proxy is the only thing between the browser and the host
session bus, a flaw in its filter would expose the bus. There is no seccomp filter and no
separate user namespace from the wrapper.

The browser can use one graphics card: its render node (`/dev/dri/renderD*`) and seven
small `/sys` files that identify it. A render node can draw and decode video; it can't
read the screen or change the display, and the display node beside it is visible but
can't be opened. It does let a compromised browser talk to the kernel's graphics
driver, so a flaw there is a way out that drawing with the processor didn't have.
We accept that because without it every page was drawn by the processor.

Limits of the portal path. (a) `--own=org.mozilla.firefox.*` lets the browser
hand a URL to any other Firefox on the session bus, including a Flathub one; that
Firefox is not sandboxed by this wrapper. (b) The browser chooses the title and
button label of the file dialog, so a compromised browser can make the dialog look
like something else. Files you have picked in the dialog stay granted until revoked.
(c) The browser can hand a link to an app outside the sandbox. The desktop asks only when
more than one app can open it, so a browser that has been taken over could open links in your
apps without a question, for example a remote desktop link.
`ssh:`, `telnet:`, `rlogin:` and LibreOffice command and server links (its own, and `ms-word:`, `ms-excel:`,
`ms-powerpoint:`, `ms-visio:` and `ms-access:`) are taken from the apps in the image; if
an app you install later takes them, the desktop asks every time.
(d) A yes for the camera, and a screen share the desktop was told to remember, hold until the last
sandboxed Firefox is closed.
(e) With its media player name a browser that has been taken over can show any title and app name in
the media controls, control what plays in another Firefox on the session bus, and learn the process
number of a program that asks it what is playing. It can also name a file for Crest to open as the
cover outside the sandbox (Crest checks its place, kind and size), and, with the phone link on, for
KDE Connect to send to the paired phone (it does not check). The lock screen would open it too if
its media controls are turned on. It cannot take the name of another player, such as Spotify, or
reach one (tested with the real proxy).

What Firefox tells about what plays. From when a page in the saved Firefox plays sound until it is
stopped or closed, also while it is paused, Firefox gives the desktop the title, artist, album,
length and position, the address of the page, and where it keeps the cover. A page that names no
track gives its page title. Every program running as your user outside a sandbox can read this, and
so can a Flatpak app that may talk to media players. A program outside a sandbox can also read the
history in the profile folder. Crest and the quick settings show the title and artist. Plasma's lock
screen shows them only if you turn on its media controls, and then before the password. Crest and
the quick settings hide them while the screen is shared or when they cannot tell; the lock screen
does not. When a website in Firefox shares the screen it should be the same, because the desktop
records the screen for it in the way the privacy dots see; that was not yet tried. In any share a
title can stay visible for a moment first (up to about 1.7 seconds with Crest in a VM). While the
phone link is on, KDE Connect sends the title, artist, album, length and page address to the paired
phone, and the phone can pause and skip. We found no Firefox setting that leaves out only the page
address (read in the source of Firefox 162). In a private window the title is "Firefox is playing
media", with the length and position and no artist, address or cover. A private session
(`--private-session`) gets no media player name and tells nothing this way. The sound server is
separate, and every program that uses it can read the names of sounds. Firefox names its sounds
after the page, for calls and other sound a page makes itself also in a private window or session.
Nizho's rule for the sound server gives all of them, played and recorded, the name "Firefox"
instead. From the sound server a program can see that Firefox plays or records, not from which page.
The media controls described above still give the title and address from normal windows. The rule is
for Firefox as it ships. A Firefox that is taken over could use another name and pass on any text.
To turn the media controls off, untick "Control media via keyboard, headset, or virtual interface"
in Firefox's settings. Firefox deletes the cover when the sound is stopped or Firefox closes; after
a crash the file stays in the profile folder until Firefox next clears it. Measured with Firefox
153, the real wrapper and a private bus on a development computer; the lock screen setting was tried
with Plasma 6.7's lock screen in its test mode, and KDE Connect was read in its source. Not yet
tried in a booted image or with a phone, apart from the song showing in Crest on one laptop with a
test copy.

The sandbox only applies to launches through `/usr/bin/firefox`.
`/usr/bin/firefox-unwrapped` stays executable by every user, so a program
running as the user can start Firefox without it.

This does not provide VM isolation or a complete defense against kernel,
compositor or audio-server exploits, malicious programs already running as the
same user, or network-accessible local services. Real Firefox startup, downloads,
audio, video and denied access still need guest tests. A shell smoke test alone
does not prove every browser path works.

### What Firefox contacts before you do anything

Firefox talks to Mozilla and Google by itself. Nizho's policy file
(`system/firefox-policies.json`) turns off telemetry, studies, sponsored tiles, stories,
address-bar suggestions from Mozilla and the weather card of the New Tab page. It does not
make Firefox silent, and we do not say it does.

Measured on 2026-12-23 from India: Firefox 162.0 (the version in Fedora 44's updates that
day; the test used Mozilla's own build, not Fedora's package and not a Nizho image), a
brand-new profile, 90 seconds, nothing clicked or typed.
`scripts/test-firefox-contacts.py` repeats the measurement. The test counts connections by
host name. What the weather requests asked for was read from Firefox's own log, which the
test leaves off unless asked.

- **Weather card, off by default since this measurement.** Without the setting, every one
  of 6 new-profile starts (one of them watched for 30 seconds) asked
  `merino.services.mozilla.com` (Mozilla's suggestion service) first for the place that
  belongs to the IP address and then for that city's weather. A start 12 minutes later asked again (Firefox's code refreshes it every 10
  minutes). With the setting, none of 5 new-profile starts and neither of 2 later starts
  contacted it. The card is gone from the New Tab page; the clocks, timer and checklist stay. To get
  it back, set `browser.newtabpage.activity-stream.feeds.weatherfeed` to `true` in
  about:config. Mozilla's own switch for the card (`FirefoxHome` → `Weather`) did not stop
  the requests: Mozilla had switched weather on for India from its side, and that wrote
  over the default.
- **Mozilla, still contacted:** `firefox.settings.services.mozilla.com`,
  `firefox-settings-attachments.cdn.mozilla.net` and `content-signature-2.cdn.mozilla.net`
  (Remote Settings: the block lists for add-ons and certificates, the tracking-protection
  lists, search settings, and features Mozilla switches on or off from its side);
  `location.services.mozilla.com` (one lookup of the country from the IP address);
  `push.services.mozilla.com` (web push, the connection stays open); `accounts.firefox.com`
  (the sign-in offer on the welcome page); `aus5.mozilla.org` (update check for media
  plugins and system add-ons); `archive.mozilla.org` (a newer New Tab page, which Mozilla
  updates apart from Firefox); `services.addons.mozilla.org` (details of the built-in
  themes); `firefox-portal-detection.com` over plain HTTP (is there a Wi-Fi sign-in page).
- **Google, still contacted:** `safebrowsing.googleapis.com` (the Safe Browsing lists) and
  `update.googleapis.com` with `dl.google.com`, `www.google.com` or `edgedl.me.gvt1.com`
  (version check and download of the Widevine plugin for protected video).
- **In 1 of the 5 starts:** `mozilla-ohttp.fastly-edge.com` and
  `prod.ohttp-gateway.prod.webservices.mozgcp.net`, two connections each. This is the relay
  the New Tab page uses for Mozilla's ad service. The request is wrapped, so the test could
  not read it, and we have not found out which request it was.
- **Names looked up, no connection made:** the shortcut tiles of the New Tab page (in India
  `www.youtube.com`, `www.reddit.com`, `www.wikipedia.org`, `ndtv.com`),
  `support.mozilla.org`, and Firefox's network checks (`example.org`, `ipv4only.arpa`,
  `cloudflare-dns.com`). Whoever answers DNS sees these names.

Not measured: other countries (Mozilla decides per country what the New Tab page shows),
later Firefox versions, typing in the address bar, and anything after the first 90 seconds
apart from the weather requests. The setting has not been tried in a Nizho image yet. A
60-second capture in a Nizho VM on the same day, before the setting existed (Fedora's
package; its version was not written down), showed Merino and the Mozilla and Google hosts
above, without the relay. `ciscobinary.openh264.org` appeared only with Mozilla's build,
which downloads OpenH264; Fedora's does not.

### Brave from Flathub

This applies only to Brave installed as a Flatpak. Nizho sets
`ZYPAK_ZYGOTE_STRATEGY_SPAWN=0` for it once per person at sign-in
(`system/flatpak-defaults.conf`), because Brave froze on one laptop while its tabs
shared a helper process. The cost: Brave's graphics process then runs with the
permissions the app has as a Flatpak, minus the network, instead of a tighter sandbox
of its own. Each tab still gets its own. To undo it, run
`flatpak override --user --unset-env=ZYPAK_ZYGOTE_STRATEGY_SPAWN com.brave.Browser`;
Nizho does not set it again.

## Network privacy

- **DNS:** checks strict DNS-over-TLS policy for the system resolver and its DNS
  scopes. When NetworkManager reports limited connectivity, nizhod makes one lookup
  (the connectivity-check host, over DNS-over-TLS) and, if that fails, one TCP
  connection to the DNS server on port 443 with nothing sent, then shows the setting
  as Needs attention (lookups fail but the server answers on port 443) or Unavailable
  (neither works). At most 6 of
  each per hour. It does not inspect every packet, check reachability while
  connectivity looks full, or govern every application's resolver. Names under a
  domain a VPN claims go to that VPN's DNS server, without DNS encryption unless it offers it (see
  "A VPN for its own names" below), and the
  one name of the connectivity check (below) can go to the network's. A network can announce domains too
  (DHCP, router advertisement), also one as large as `com`, and NetworkManager hands them to the resolver, which
  then asks the network's own server for every name under them. nizhod takes them off again, except those saved
  in the connection's own settings and private endings that no public name has (`lan`, `home`, `corp`, `internal`,
  `intranet`, `private`, `home.arpa`), which stay with the network unless a VPN that is on claims the same one. That is about a second after the network connects or announces something new, or up to 4 where the network gives IPv6 before IPv4,
  and up to 60 seconds when the message about it does not arrive. Mobile broadband and PPPoE are meant to be
  handled the same way but were not tried. Until then such a server gets
  these names if it takes DNS over TLS with a certificate valid for its address; otherwise they are not found. Tried on
  29 December 2026 with NetworkManager 1.58 and systemd-resolved 261 in a closed test network, not on a real one: with a
  network that announced `com` every 2 seconds, its server got 120 of 120 names before this change and 5 of 120 after it. Destination IPs,
  other hostname disclosures and traffic patterns can remain visible.
- **DNS on a network with IPv6 only:** the DNS server is Quad9 at `9.9.9.9`. While the computer has a default route
  for IPv6 and none for IPv4, nizhod adds Quad9's IPv6 address, `2620:fe::fe`, with the same certificate name and DNS-over-TLS. It
  waits 3 seconds for IPv4 first, as many networks bring it a moment later, and takes the address out again when there is
  IPv4. A server written into `nizhod.toml` stays the only one. The address is not there all the time: on networks
  whose IPv6 leads nowhere, the resolver would wait for it after each broken connection (8 seconds in a test). On such an
  IPv6-only network, sites that have only IPv4 need a translation (NAT64). The network's own DNS server would give the
  addresses for that (DNS64). Quad9's list of services names none, so these sites do not load unless the computer has a
  translated IPv4 way out (464XLAT); then `9.9.9.9` is asked as usual. A phone hotspot normally gives IPv4 and is not
  affected. Tried on 30 December 2026 in a closed test network, not on a real one; NAT64 was not tried.
- **DNS on a network you allowed:** "Allow on this network only" saves two things in the
  network's connection: no DNS-over-TLS, and the catch-all domain `~.`. While such a network
  is in use, nizhod writes its resolver setting with an empty domain list, as with a VPN
  below, so names go to that network's DNS server and not to Quad9 beside it. Before, both
  were asked and the first answer was used, so a name that server blocks could still get its
  real address from Quad9. What the network's server sees and answers is not encrypted, and
  anybody on that network can read and change it. A network cannot get this by itself: nizhod
  reads the saved connection, not what the network announces by DHCP or router advertisement.
  A Wi-Fi network without a password can be copied: whoever sets up one with the same name gets
  what was allowed on it, and Settings says so before the button.
  A program running as the user can change the saved connection without a password. With two
  networks in use, the one that carries the traffic (the kernel's default route with the lowest
  metric) decides: its own server if one was chosen there, or else Quad9. Only that server is
  asked, so it also gets the names of programs that use the other network; names under
  a search domain saved in a network's own settings, or under a private ending it announces, are still looked up at that network. If nizhod cannot make sure of it, or cannot tell
  which network carries the traffic, the setting needs attention and Settings says why. When only the
  route changes and no connection comes or goes, the next check of all settings sees it. When the allowed network goes, its server goes with it, and Quad9 over TLS
  is still the global server, so it is asked at once; the next check puts the catch-all domain
  back. The check does not wait for its turn (up to 60 seconds): when NetworkManager reports
  that a connection came up or went, its dispatcher runs `70-nizho-recheck`, which asks nizhod over
  D-Bus to check DNS now. Between the connection and that check, about a second, both servers
  are asked. After the allowed network has gone and until that check, a DNS server of the next
  network that speaks DNS-over-TLS with a certificate that fits can be asked beside Quad9. If the
  script cannot reach nizhod, both last until the next check of all settings. Only root may ask. Nothing is passed on from the network, and many requests in a
  row lead to at most three checks in 3.5 seconds. With the last of them nizhod also looks at the MAC
  address and the temporary IPv6 addresses of that network, and at all settings when the last
  look at them is 90 seconds or more ago, as after sleep. While the network's server is the only one
  asked, nizhod looks up `example.org` there at each check, at most once in 9 seconds, to
  notice when it stops answering. That server, and anybody on that network, sees this name
  about once a minute, and so can tell that the computer is on and probably runs Nizho.
  Settings then says that the last test lookup failed. nizhod changes nothing by itself.
- **DNS server set for a network:** when a server is typed into a network's settings and that
  network's automatic DNS is off (or its address is set by hand), nizhod sets the running connection
  so that only this server is asked for every name there, and not Quad9. This also happens when
  the server isn't encrypted: without a setting on the connection, only a server typed with its
  certificate's name is asked over TLS. Without TLS, that server and anybody on the way to it can read the
  names, and anybody on the way can change the answers. A server that a network only announces is never used
  this way. A program running as the user can type one into a saved connection without a password. nizhod
  records it and tells the user once, and Settings shows "Changed from default" or "Changed, not
  encrypted". While a second network without such a server is in use, both servers are asked. While
  a VPN brings its own DNS for all names, only the VPN's server is asked.
- **DNS with a VPN:** when a VPN's network device (WireGuard, OpenVPN's own kernel device, or a TUN/TAP device as
  OpenVPN, OpenConnect and most VPN programs use) has its own DNS server and the
  catch-all domain `~.`, nizhod writes its own resolver setting with an empty domain
  list and has systemd-resolved reload it, so that names are looked up at the VPN's
  server and not at Quad9, except names under a domain the network itself announces,
  until nizhod has taken it off (see above). (An empty list, not a missing line: a reload of
  systemd-resolved keeps a domain whose line is only gone.) nizhod then reads the
  running resolver. Only when the catch-all domain is gone from its global scope does
  the dashboard show "Using the VPN's DNS" and the Activity page say that names are
  looked up there. If it is still there, nizhod restarts the resolver once, at most
  once in ten minutes; if that does not help, the dashboard shows "Needs attention"
  and the Activity page says that it could not be confirmed. While that setting is in
  place, global search domains from other files in `resolved.conf.d` are cleared too. It also
  turns DNS-over-TLS off on that device unless the VPN's saved connection asks for it,
  because most VPN servers do not speak it; the lookups then travel inside the VPN as
  plain DNS. When NetworkManager does not answer, the device is left as it is until the
  next check, and lookups can fail until then. The dashboard shows "Using the VPN's DNS", never "Configured", and the
  Activity page records the start and the end. nizhod does not check the VPN's server
  or whether the VPN carries all traffic. It notices a WireGuard VPN that NetworkManager
  starts within a few seconds, and any other start or stop at its next check (at most 60 seconds). Until the first check after a VPN starts, names go
  to both Quad9 and the VPN's server. On a network where you allowed unencrypted
  DNS, that network's server can get these names too, in plain text. In a virtual machine on
  28 December 2026, names still went to the server used before for up to 2.8 seconds after a VPN
  started; up to 60 seconds are possible. After a VPN stops, names go to Quad9 at once; until
  the next check puts the catch-all domain back, a network DNS server that speaks
  DNS-over-TLS can be asked as well. A VPN without DNS servers changes nothing, and one
  that claims only its own domains is described below. Nor does a VPN device that is still
  there but that the resolver no longer uses (it lists it with `Current Scopes: none`: the
  device is down or has no link): the end is recorded and the usual setting comes back at
  the next check. If a VPN stops claiming all names
  while its device stays up, nizhod turns DNS-over-TLS on again on that device at the
  next check; it remembers the device only while it runs, so not if nizhod was restarted
  in between. If another network device claims all names as well, its server is asked
  too and the dashboard shows "Needs attention", not "Using the VPN's DNS". A network
  on which you allowed unencrypted DNS is such a device: its saved connection has the
  catch-all domain. If the resolver keeps that network's DNS server
  while a VPN is on, every name goes to the VPN's server and, in plain text, to that
  network's server too. The dashboard then shows "Off on this network", and the Activity
  page says that another connection's DNS server, usually that of the network you are on,
  is asked as well. NetworkManager decides whether that server stays. In a virtual machine
  on 24 December 2026, with a WireGuard VPN and a cable network, it was removed while the
  VPN was on, and nizhod reported that the VPN's DNS was in use. No packet capture has
  confirmed yet that nothing went to the network's server. Wi-Fi and other kinds of VPN
  were not tried, so do not rely on it. A VPN device that the resolver lists but does not use is
  left out of these checks. A network device is never left out, used or not: a Wi-Fi
  network that drops for a moment is back before the next check. The setting
  without the catch-all domain is a file: if nizhod is stopped or the computer is
  switched off while the VPN is on, it stays until nizhod next starts and checks. Quad9
  over TLS is still the global server then, and a network's server is asked only if it
  speaks DNS-over-TLS. A Wi-Fi network, a cable network
  or a phone hotspot cannot cause this by announcing a domain: only the kernel's device
  type counts. A program running as the user can, without a password: it can create a
  VPN connection in NetworkManager with its own DNS server. That shows as "Using the
  VPN's DNS" and in the Activity page. Two kinds are not recognised
  as a VPN. PPP-based VPNs (PPTP, L2TP) are left as they are: names go to Quad9 and, if it speaks
  DNS over TLS, to the VPN's server as well. IPsec without a device of its own has its DNS server on
  the network's own link, so nizhod takes public domains of that VPN off there as if the network had
  announced them, and its claim on all names (`~.`) as well: names then go to Quad9 and not to the VPN's
  server. Neither kind was tried.
- **A VPN for its own names:** a VPN can have a DNS server and claim only some domains, such as `corp.example`.
  systemd-resolved asks that server for names under them, and everything else goes where it went before.
  nizhod tries DNS-over-TLS with that server, and if it gets no answer that way it turns DNS-over-TLS off on
  that device. These names, and the names of addresses in the VPN's own network, are then looked up inside the VPN
  without DNS encryption: the VPN's server and whoever runs the VPN see them, as they do in any case. A server whose
  certificate does not fit its address counts as one without TLS. nizhod does this only while
  the device is one of the kinds above, no claimed domain is a public ending
  (`com`, `co.in`, from the Public Suffix List in the image), and the kernel's route to each of its DNS servers leaves by
  that device. A server on the network you are in is therefore not asked in plain text. If the saved
  connection asks for DNS-over-TLS, it stays on. nizhod looks again at every check and when NetworkManager changes DNS settings;
  a change made past NetworkManager can take up to 60 seconds. Settings names all the domains and the panel in the top bar the first two, or they say
  why the names may not be found, and the Activity page records the start and the end. The domains are then also in
  `/var/log/nizho/privacy.jsonl`, the first two each time, which every account on the computer can read. The setting still reads as in place,
  because it is about all other names.
  When the VPN goes, its domains go too: the same names are then looked up at Quad9 over TLS, so Quad9 can see them, and
  so it is in the first moments after the VPN starts. A VPN can claim any number of domains that are not public
  endings, also one that is not its own, such as `bank.example`; its server then answers for it. nizhod cannot tell. It also takes
  a single word that is not in the list, such as `office`, for a company's name, so an ending newer than the list would pass, and
  domains under which a company gives away names, such as `github.io`, are not counted as public endings. If two VPNs that are on claim
  the same domain, both are asked, both in plain text if neither offers TLS. nizhod reads the kernel's route to the DNS server, not
  what WireGuard does with it: a server that no peer has in its allowed addresses gets nothing. OpenVPN's `DOMAIN-ROUTE` does nothing here,
  because NetworkManager's OpenVPN plugin (1.12.5) ignores it; a domain typed into the connection's search domains works. Whoever can add a VPN
  connection, which a program running as the user can, can do that. After systemd-resolved restarts, the VPN's names are
  not found until the next check. If the internal names are under a domain that is signed with DNSSEC in public and not inside
  the VPN, they may not be found; that was not tried. Tried on 30 December 2026 in a closed test network, not on a real one, with
  NetworkManager 1.58, systemd-resolved 261, a stand-in for a VPN and OpenVPN 2.7 in its older TUN mode: with names asked all the time while the VPN started, changed
  and ended, no name of the VPN was seen in plain text outside it. OpenVPN's kernel device and a real WireGuard tunnel were not tried.
- **Connectivity check:** Fedora's `NetworkManager-config-connectivity-fedora` is
  installed. NetworkManager fetches `http://fedoraproject.org/static/hotspot.txt`
  over plain HTTP every few minutes to detect sign-in pages and missing internet.
  Fedora's servers and anyone on the network can see these requests and your IP
  address. Nizho uses the result to offer the sign-in page DNS pause. The button in that offer opens
  `http://example.org` in the browser, over plain HTTP as well. Fedora's address is on Firefox's built-in list of
  sites that are only opened with HTTPS while that list is current, so a sign-in page may not appear there. That was read
  in Firefox's source and not tried in Nizho.
  The pause ends when that check gets through, when a VPN with its own DNS server for all names starts, when the
  network disconnects, and after 30 minutes in any case: the network decides whether the check gets through, so without
  a limit it could keep encrypted DNS off. The 30 minutes count from when nizhod first sees the pause, also
  while the computer sleeps and when nizhod is started again meanwhile. If turning encrypted DNS back on fails, it is tried again at every check. If NetworkManager
  reported a sign-in page during the pause and never full internet access, Nizho then offers the pause again; after a
  VPN, once it is off. If no offer comes, disconnect and connect, or allow that network to use its own DNS server.
  On a network that blocks Quad9 from the start, NetworkManager does not find the address of this check and does not
  report a sign-in page, so no offer comes, or only for some seconds (seen in a closed test network on 29 December
  2026). The dashboard then says that names don't load and lets you allow the network's own DNS server.
  One name goes past Quad9 here: NetworkManager checks each network card by itself and
  first asks the DNS server that card's network announced for `fedoraproject.org`, on
  port 853 with DNS over TLS, once per check: every 5 minutes, and more often until the
  internet is found. That server gets the name only if it takes DNS over TLS with a
  certificate that is valid for its address. Otherwise no name is sent and Quad9 is asked.
  Read in the code of NetworkManager 1.56.1 and systemd-resolved 259. The tries were seen
  in a virtual machine with a server that takes no DNS over TLS; one that does was not
  tested. Nizho has no setting for this alone.
- **MAC:** checks the address settings (Wi-Fi: a made-up address per network name,
  cable: a made-up address per saved cable connection, both kept) and changed locally
  administered addresses on active physical interfaces. Reconnection can be required.
  What can still be linked: a network sees the same address each time you return.
  Networks with the same Wi-Fi name see the same address. There is usually one saved
  cable connection, so different cable networks see the same address too. A connection
  set to the real address (Settings, Wi-Fi) shows that address, and nizhod then
  reports the address as not private while it is in use and does not try to change it.
  nizhod does not write hardware addresses to the system log, but NetworkManager itself
  does. Accounts, cookies and other signals can still identify devices or users.
- **Sharing this computer's network (hotspot, shared cable):** the `nm-shared` zone
  shipped by Nizho lets joined devices get an address and look up names on this
  computer, and passes their other traffic on, including to the network this computer is on and
  to a VPN that is up. They cannot open anything else on it.
  nizhod checks this while a network is shared. It does not stop joined devices from
  reaching each other, and programs that publish ports through the kernel (rootful
  containers) are not covered. Not tested on real Wi-Fi hardware. A Wi-Fi card that
  cannot be an access point would get an older, weaker kind of hotspot (ad-hoc, WEP)
  from Plasma's applet; Nizho does not change that.
- **Blocking a device on the hotspot:** it stops a hardware address, not a phone or a
  person. What the address sends is dropped at this computer's Wi-Fi card (nftables), and
  the Wi-Fi service disconnects it and refuses it when it joins again. The list is kept and loaded
  at every start of any hotspot on this computer.
  What someone who knows the hotspot's password can still do: change the device's address, which
  phones offer in their settings, and join again; take the address of another device, so that
  blocking it stops that one; give their device any name, also somebody else's; use up the 64 places
  of the block list with new addresses, after which another can be blocked only once one is
  unblocked. Only a new password keeps a person out, and it disconnects everybody. Between the
  hotspot coming up and the list being loaded a blocked address can join for a moment
  (51 ms were measured once in a test machine). A blocked address that is still joined, because the
  Wi-Fi service did not answer, sends nothing but can still hear what is sent to every
  device; the page then says that it is still connected.
  Any program of the person signed in can turn the hotspot on, read its password, block and
  unblock, without a password being asked. Checked in a test machine with made-up Wi-Fi cards, not
  with real cards or phones.
- **Hostname:** the default is `nizho`, or the name chosen in setup. A name an administrator gives
  later stays, also over restarts and updates, and is shown as "Changed from default": a name with a
  person in it identifies that person to everything the name reaches. nizhod sets a name only when
  none, `localhost` or an unusable one is saved. `PutBack` on its D-Bus interface goes back to the
  default, takes no name from the caller and asks for an administrator password every time.
  nizhod checks the saved static hostname, not every discovery
  protocol or application for personal information leaks. Two discovery
  protocols are set not to announce it: avahi (mDNS) is set to browse only
  (`disable-publishing=yes`), and LLMNR and the
  resolver's own mDNS are off in the resolver file. Printers and other devices are found on networks marked as home
  only: there the firewall lets in UDP 5353 to the mDNS group addresses, so anyone on
  that network can send such messages to avahi, which has nothing to announce, to
  KDE Connect while the phone link is on, and to any other program that listens there.
  A device on that network can offer a printer under any name, and what you print to it
  goes to that device. It can answer for names ending in `.local`. It can also stop
  avahi while a program looks for devices: version 0.9~rc2-8, the one in Fedora 44, has
  known faults for that (CVE-2025-68468, CVE-2025-68471, CVE-2026-24401). Fedora 44 had
  no corrected package on 27 December 2026. avahi runs as its own user and starts again
  when a program asks for it. `docs/PORTS.md` says how to take this out. On every other
  network the question still goes out, and the firewall turns the answers away. Not covered: while the phone link is on, KDE Connect
  announces itself, with its device name, by its own mDNS on every network
  (`docs/PHONE-LINK.md`), and other programs can announce what they like. Checked in source and by `scripts/test-local-names.py`, not yet in a
  booted image.
- **Name in address requests (DHCP):** NetworkManager is set not to send the
  computer's name when it asks a network for an address, on IPv4 and IPv6, for
  every saved network and every new one
  (`system/NetworkManager/10-nizho-no-dhcp-hostname.conf`). Images built before
  this change sent the name with every request, where the router and often others
  on the same network could read it. What this costs: the router's device list shows the
  computer without a name, and a home router that makes local names from DHCP
  cannot find it by name. A network whose profile was set to send the name
  (`ipv4.dhcp-send-hostname-v2 yes` in NetworkManager 1.56; a later version may
  name the switch differently) still gets it. The request still carries the
  network card's address (see MAC above). On IPv4 it also carries an identifier
  made from that address. On IPv6 (DHCPv6) the identifier is now made from that
  address as well (`system/NetworkManager/11-nizho-dhcp6-id.conf`), so it changes
  when the card's address does: networks with the same Wi-Fi name see the same
  one each time, networks with another name a different one. Cable networks
  usually all see the same one, because there is usually one saved cable
  connection (see MAC above). On a network set to the real address, the
  identifier is made from the real address too. Images built before this change sent one made from this
  installation's machine ID, the same on every network, Wi-Fi and cable alike.
  What this costs: a network that gives out IPv6 addresses by this identifier
  sees a new client after the update, and whenever the card's address changes. A profile with its own `ipv6.dhcp-duid` keeps it. This is read
  in NetworkManager 1.56.1's source and checked by `scripts/test-dhcp6-id.py`;
  no capture in a booted image has been made yet. nizhod
  does not check these settings. Read in NetworkManager 1.56.1's source and checked by
  `scripts/test-dhcp-hostname.py`; a capture in a virtual machine on 24 December 2026
  showed no name in the IPv4 request. For IPv6 no capture has been checked for the name.
- **IPv6:** checks temporary-address preferences on enabled interfaces. Actual
  address generation and use depend on network configuration and traffic. Off in a
  network's own settings (`ipv6.ip6-privacy` 0 or 1), or in a file of an administrator in
  `/etc/sysctl.d`, stays off and is shown as "Changed from default". A line in such a file
  for `all` or `default` counts for the whole computer, a line that names a network card for
  that card only. On such a network this
  computer keeps one address for as long as the network's settings make it. nizhod looks for
  a network's own setting only when a card has no temporary address or another kernel value.
  When a network card has an address and no temporary one although nobody turned them off (a
  network that hands out addresses by DHCPv6, or an address typed in), the setting is shown as
  "No temporary address" and is not counted as in place.
- **A value set back is told:** the message that a DNS or IPv6 value "was changed outside Settings"
  comes only when a value that was right at an earlier check is not, while NetworkManager's running
  connection is still the same one, unchanged. Changing it that way (`sysctl`, `resolvectl`, a file in
  `/etc`) takes root or an administrator's password. A program without those rights can change the running
  connection through NetworkManager; that counts as the person's own doing and brings no message. The
  log and the record are written by root only. The service cannot tell who changed the value, and the
  message does not say. nizhod checks once a minute, so a value changed and changed back in between is not seen.

- **Time:** chrony also asks four time servers by fixed address, over plain
  NTP, so a laptop with a dead clock battery can get the date right before DNS
  works. The addresses are 162.159.200.1 and 162.159.200.123 (Cloudflare) and
  216.239.35.0 and 216.239.35.4 (Google), set in the `Containerfile`. NTP is not
  encrypted or authenticated, so a hostile network can read these requests,
  answer them with a wrong time, or block them. A wrong clock can make
  certificate checks fail or pass when they should not. After a start and after
  each wake, chrony may set the clock in one step, so a wrong answer can take
  effect then. These servers also see your IP address. NTS (authenticated NTP) exists and Nizho does not use it.
  This setting is not one of the six that the dashboard checks.

- **App Library:** when you open it, it asks Flathub for its list of apps (when the
  copy here is more than a day old), for updates, and for the screenshots on the
  first page (up to four, when they are not already stored or the list names other
  ones). Flathub, and Fastly, the company that delivers its files, see your IP address
  and what was asked for. An app's page and an install ask for that app. Flathub
  signs its list, not the screenshots: App Library takes them only from
  `https://dl.flathub.org/media/`, without following redirects, up to 3 MB, 10
  seconds and 4000 px a side, and only as PNG, JPEG or WebP by content. They are then
  decoded through GdkPixbuf. On the build computer (Arch Linux) GdkPixbuf hands
  the file to a glycin loader, which runs in its own bubblewrap sandbox. Whether a
  Nizho image does the same has not been checked. App Library adds no sandbox of its
  own, and a flaw in a decoder or in that sandbox could still be reached by a picture.

Failed observations must not be shown as protection. Offline operation, captive
portals, VPNs, split DNS and reconnects need separate guest tests.

## Integrity, persistence and data at rest

The bootc design provides a read-only deployed image and staged updates.
Writable `/etc`, `/var` and user data remain possible persistence locations.
Rollback selects a previous system deployment; it does not restore personal
files or establish that either deployment is trustworthy. Repository object
checks do not establish release authenticity, Secure Boot or TPM coverage.

The installer encrypts the disk unless you turn that off. The stick image is not
encrypted. Updates are signed and unsigned images are refused; the start-up chain
is not measured by us. Immutability alone does not defend against theft of an unencrypted
disk, firmware attacks or a privileged attacker.

On an encrypted disk setup suggests signing in without the password after the disk
is opened. Then the disk PIN, disk password or disk recovery key is all that stands between
a person with the computer and the desktop, its files and the signed-in accounts in
its apps. That person still needs the password to unlock a locked screen and to make
changes that ask for an administrator. People who share a computer, or its PIN,
should choose the PIN and then the password. A disk that the TPM chip opens alone
does not count: nothing is typed, so the password stays the suggestion.
KDE Wallet has no password to open itself with in this case. Nizho does not make a
wallet with an empty password and does not reuse the PIN for it.

The daily backup opens its drive without a click, only while the person's session is on the screen and
not locked. It knows the drive by the number of its file system, and that number can be copied. A
prepared stick with the same number is opened too, so the kernel reads a file system that somebody else
made. With two drives of one number connected, neither is opened. Nizho writes nothing to the drive
before the person's key has opened the backup on it; if it does not, the drive is closed and left alone
until it is plugged in again. Whoever has also copied the `config` and `keys` files of the backup passes
that check: the backup of that day then goes to the stick, encrypted, and counts as made. Read from the
code and tested with stand-ins, not with a prepared stick.

A program running as the person signed in at the computer can start an update check
or a download without a password. It can do so again and again and can switch the
network off, so it can delay updates, but it cannot freeze a running one: that runs in
a system service. If that person chose to go back and has not restarted yet, a download
can put the newest version in place of that choice; the daily timer can do the same. The
program cannot choose what is downloaded, turn off the signature check or go back to an
older version that way. A downloaded version is used after the next restart.

Build inputs trust Fedora, upstream tools and container registries. Rust
lockfiles do not pin every package or image. Release work must include reviewed
image digests, provenance, dependency advisories and upgrade/recovery tests.

The daemon and desktop lockfiles were updated from `event-listener 5.4.1` to
`5.4.2` for [RUSTSEC-2026-0221](https://rustsec.org/advisories/RUSTSEC-2026-0221.html).
The assistant and reliability lockfiles already used the patched version.
This was a targeted advisory review, not a complete dependency vulnerability scan.

## Known limitations

- **Setup account.** Before setup finishes, the `nizhosetup` user logs in on
  tty1 by itself. Its password is locked. A sudo rule lets it run two helpers as
  root without a password (`/usr/libexec/nizho-oobe-apply` and
  `/usr/libexec/nizho-firstboot`, `Containerfile`). The graphical setup is
  that user's session, so anyone at the keyboard before setup ends can create an
  account in the `wheel` group. Nizho trusts physical access during that
  time. `system/nizho-oobe-apply` deletes the sudo rule when it finishes.
  We have not checked that in a Nizho image.
- **nizhod runs as root.** `nizhod/nizhod.service` sets part of systemd's
  restrictions (`ProtectSystem=strict`, `ProtectHome=`, `PrivateTmp=`,
  `ProtectKernelModules=`, `ProtectControlGroups=` and others in that file).
  `NoNewPrivileges=` and a `CapabilityBoundingSet=` limited to what the enforcers
  need are not set: they may break an enforcer, so each needs a test.
- **Signed updates do not stop a downgrade.** The image policy checks that an
  image was signed with Nizho's key. That proves who made it. It does not prove
  that the image is the newest one, so a downgrade to an older signed image is
  not blocked.

## Privacy records

Daemon events are local dashboard records, not a tamper-proof audit trail. The
assistant's hash chain detects inconsistent edits but can be recomputed by
someone controlling the log. Neither mechanism establishes the absence of
telemetry across installed software. Avoid secrets in logs and review actual
network behavior before making telemetry claims.

## Review references

- [polkit authorization API](https://polkit.pages.freedesktop.org/polkit/eggdbus-interface-org.freedesktop.PolicyKit1.Authority.html): authenticated bus-name subjects, explicit decisions and interactive authorization.
- [bubblewrap security model](https://github.com/containers/bubblewrap): the caller defines policy; exposed files and sockets determine the boundary.
- [KWin scripting API](https://develop.kde.org/docs/plasma/kwin/api/): window internal IDs are UUIDs and scripts execute through the compositor.
- [systemd execution restrictions](https://github.com/systemd/systemd/blob/main/man/systemd.exec.xml): further service restrictions need to preserve required interfaces and pass guest tests.
