# Phase 4 — Default-on Browser Sandboxing

> **History.** The isolation proof and regression checks below were run in a VM on 8 June 2026, on
> ArkaOS (the project before it was renamed Nizho on 1 November 2026), built on CentOS Stream 10.
> They have not been repeated on a Nizho image. The Model section was corrected for Nizho on
> 10 November 2026. Where this file says the tested build and the shipped build match, that held for
> ArkaOS in June, not for Nizho.

## Model

Firefox is sandboxed via bubblewrap (bwrap) by default. The wrapper is
`/usr/bin/firefox` in the deployed image, so the menu, the dock and a plain
`firefox` command all start the sandboxed browser.

There is still an unsandboxed launch path. `/usr/bin/firefox-unwrapped` (Fedora's
own launcher script) and `/usr/lib64/firefox/firefox` stay executable by every
user. Any program running as you can start Firefox outside the sandbox, and so
can you. The sandbox covers launches that go through `/usr/bin/firefox`.

**Why bwrap over Flatpak:** Flatpak + Firefox runtime adds ~1GB to an already 2GB
image and requires network access at build time or first boot. bwrap is ~100KB,
available in CentOS Stream 10 BaseOS, and the sandbox profile is a shell script
that is version-controlled, auditable, and baked into the image layer. Flatpak is
the right answer for a desktop with a package manager; bwrap fits an immutable
bootc image where every artifact is baked in.

## Interception mechanism

`/usr/bin/firefox` → symlink → `/usr/bin/firefox-sandbox` (the bwrap wrapper)

The real Firefox ELF is at `/usr/bin/firefox-unwrapped`. The rename was done at
image build time (`mv /usr/bin/firefox /usr/bin/firefox-unwrapped`). Because the
root filesystem is a composefs overlay (`ro` mount), the symlink cannot be changed
at runtime. That keeps `/usr/bin/firefox` pointing at the wrapper. It does not stop
anyone from running `/usr/bin/firefox-unwrapped` directly.

Desktop `.desktop` launchers that call `/usr/bin/firefox` (absolute path) land on
the sandbox wrapper. PATH-based invocations also resolve to the wrapper.

## Sandbox profile (`/usr/bin/firefox-sandbox`)

```
Filesystem binds (all read-only unless noted):
  /usr /lib /lib64 /bin /sbin    — system binaries and libraries
  /etc (tmpfs + allowlist only)  — see below
  /dev (dev)                     — device nodes
  /proc (proc)                   — process info
  /tmp (tmpfs)                   — ephemeral scratch
  /run (tmpfs)                   — host session and system D-Bus not bound
  /run/user/UID/wayland-0 (bind) — the Wayland display socket
  /run/user/UID/pulse/native (bind)
                                 — audio socket: plays, and records the
                                   microphone and what other apps play
  /home (tmpfs)                  — real home HIDDEN
  /root (tmpfs)                  — real root home HIDDEN
  ~/Downloads (bind rw)          — your Downloads folder; if it is a link, the one
                                   folder it leads to
  ~/.mozilla (bind rw)           — the saved profile folder (see below);
                                   not bound with --private-session

/etc allowlist (everything else is hidden):
  resolv.conf, hosts, nsswitch.conf — name resolution
  ssl/, pki/                        — CA certificates for HTTPS
  fonts/                            — font rendering
  localtime                         — timezone
  ld.so.cache, ld.so.conf.d        — dynamic linker
  alternatives/                     — RHEL alternatives symlinks
  glib-2.0/settings/defaults        - written by the wrapper: your window buttons, font, mouse
                                      pointer and animation settings, nothing else of the desktop's

Hidden from /etc (confirmed absent inside sandbox):
  NetworkManager/     — WiFi credentials not visible to browser
  nizhod/              — privacy daemon config not visible
  machine-id          — unique host identifier not exposed
  shadow              — not needed by browser
  passwd              — the host file is hidden.

Namespace isolation:
  --unshare-pid       — isolated PID namespace
  --unshare-ipc       — isolated IPC
  --unshare-uts       — isolated hostname
  --new-session       — new session ID (no terminal escape)
  --die-with-parent   — sandbox dies when wrapper exits
  --cap-drop ALL, --clearenv

Not restricted:
  network             — host network namespace. Services that listen on this
                        computer's loopback address are reachable, for example
                        the VARA Hub at 127.0.0.1:8737.
  user namespace      — no --unshare-user; the browser runs as your user id
  seccomp             — the wrapper adds no seccomp filter
  audio               — direct PulseAudio access, which can record the
                        microphone and what other apps play, and change the
                        sound setup. This is not a portal grant.

nizhod's DNS-over-TLS enforcer (Quad9) and IPv6 privacy extensions apply to the
system resolver and the kernel. Firefox's own DNS over HTTPS starts turned off, so
its lookups go to the system resolver. It is not locked: a person who turns it on in
Firefox sends Firefox's lookups to the provider chosen there. They then go around the
system resolver, and around a Pi-hole or the local names of a network. We have not checked
whether Firefox's own content process sandbox works inside this one.
```

## Saved profile and private sessions

By default Firefox keeps its profile. The wrapper binds
`~/.local/share/nizho/firefox-profile` read and write at `~/.mozilla` inside the
sandbox, so bookmarks, logins, history and extensions stay after Firefox closes.
The wrapper creates the folder with mode 0700 the first time. It refuses to start
if that path is a symlink, is not a folder, resolves somewhere else, or belongs
to another user. `MOZ_LEGACY_HOME=1` keeps Firefox 147 and later on `~/.mozilla`.

`firefox --private-session` binds no profile folder. `~/.mozilla` is then on the
`/home` tmpfs, and everything Firefox saved is gone when it exits. Downloads are
still written to `~/Downloads`. The Firefox launcher has an action for this, "New
private session, nothing saved". Nizho ships its own copy of Fedora's
`org.mozilla.firefox.desktop` with that action added.

Firefox allows one running copy per profile. On Wayland a second launch finds the
first through the session D-Bus. The host session bus socket is never bound into
the sandbox. Instead the wrapper starts `xdg-dbus-proxy` in its own small
bubblewrap, with a `/.flatpak-info` that names the app `org.nizho.SandboxedFirefox`
(Firefox itself does not see that file), and binds the proxy's socket at
`/run/user/UID/bus`. The proxy allows only:

- calls to the file chooser, camera and screen sharing portals, handing a link to the
  app that opens it (`OpenURI`, not files or folders), and reading portal
  properties, on `/org/freedesktop/portal/desktop` (the desktop's settings are not readable);
- closing its own requests and sessions, and the portal's `Request` and `Session` signals;
- owning and talking to `org.mozilla.firefox.*` and `org.mpris.MediaPlayer2.firefox.*`, its name as
  a media player (saved profile only; a private session gets neither).

Everything else, including notifications and opening files in other apps, is refused.

**Camera and screen sharing (22 December 2026).** Web pages and Firefox have to ask the
desktop for both. The desktop asks about the camera once. A yes holds until every sandboxed
Firefox, private ones included, is closed. A no holds until that Firefox is closed; closing the
question counts as no.
The portal's own setting for asking every time does not work in 1.22: it refuses the camera even
after a yes. Forgetting a yes during a call does not work either: the camera stops at once, and
Firefox asks the desktop only once per run, so the camera stays away until Firefox is started
again. Firefox remembers a no in the same way; close that Firefox and start it again, and the desktop
asks. Firefox's own question for each website is separate, and can be told to remember.
The desktop asks before a screen or window is shared, and its window can remember the choice:
"do this without asking next time" is ticked by default. The wrapper makes the desktop forget
both when the first sandboxed Firefox starts and when the last one closes.
Until this change the sandbox had PipeWire's own socket, described here as an audio socket. A program with that socket can open every camera without anyone being
asked (seen on a laptop, 22 December 2026), so it is no longer passed in. Sound and the
microphone use the PulseAudio socket. The filter was tested with the real proxy and a
stand-in desktop. The desktop's own questions for camera and screen have not been seen on a
booted image yet, and a call with a real camera has not been tried.

**Media controls (24 December 2026).** The saved Firefox can take a name under
`org.mpris.MediaPlayer2.firefox.` on the session bus, so Crest, the quick settings and the media
keys can show and control what plays in it. Firefox has the name from when a page plays sound
until it is stopped or closed, also while it is paused. Firefox names the cover by its path inside
the sandbox (`~/.mozilla/firefox/firefox-mpris/`); only Crest knows where that folder is outside,
so the others show no cover. What becomes visible to whom is in `docs/THREAT-MODEL.md`. Tested on
a development computer with Firefox 153, the real wrapper and proxy, and Crest in a hidden desktop
session. On one laptop with a booted image (25 December 2026) a test copy of the wrapper with this
name made a song show in Crest. The finished change has not been tried in a booted image.

**What KWin offers the browser.** KWin 6.8.4 offers every program on the Wayland socket ways to
fake key presses and clicks, read the clipboard in the background and list windows, unless it
recognises the program as sandboxed. A browser that had been taken over could use them to answer
the questions above by itself. The wrapper therefore starts the browser in a systemd scope named
`app-flatpak-org.nizho.SandboxedFirefox-<number>`, the name KWin looks for. In a VM on 22 December
2026 a plain program lost these in such a scope. The browser itself has not been checked in a
booted image yet. Without a user service manager the browser starts without the scope and says so
on the terminal.

**Links to other apps (22 December 2026).** Signing in to an app often ends with the
website handing you back to it, for example with a `vscode:` link. Firefox may now pass
such a link to the desktop. Firefox asks, unless you told it to always allow that site. The
desktop asks only when more than one app can open the link; it does not ask for web, mail and
calendar links, and it stops asking after you pick the same app three times. So if a website
took over Firefox itself, it could open links in your apps without a question, for example
remote desktop links. The image takes `ssh:`, `telnet:`,
`rlogin:` and LibreOffice command and server links (its own, and since 28 December 2026 `ms-word:`, `ms-excel:`,
`ms-powerpoint:`, `ms-visio:` and `ms-access:`) away from the apps that registered them
(`system/nizho-link-types`), for the whole desktop. That covers the apps in the image; an app you install
later can take them. For these links the wrapper therefore makes the desktop ask every time, and if
that can't be set, Firefox may pass no links at all in that run. `file:` links are refused by the portal. The
sandbox hides which installed apps open which links, so that the desktop starts the app
and it does not end up inside Firefox's sandbox. Tested on a development computer with
Firefox 153, the real wrapper and a stand-in desktop: Firefox asked, the link arrived
after "Open Link", and nothing was started inside the sandbox. Not yet tried in a booted
image or with a real app.

The portal sees an app with that name, so its file dialog opens outside the sandbox
and the files you pick are handed over through the document portal folder, which
the wrapper binds at `/run/user/UID/doc`. A private session runs under its own app
name, `org.nizho.SandboxedFirefox.Private`, so the saved session's picks are not
visible to it. Picked-file grants persist. To revoke them, try
`flatpak documents --app=org.nizho.SandboxedFirefox` and `flatpak document-unexport`
(unverified until the VM test). Before starting the proxy the wrapper asks the
document portal for its mount point and requires the `by-app` folder for its app
name; if that is missing it does not start the proxy. If the proxy program or the
session bus is missing, or the proxy does not start, the browser starts with no D-Bus and uses
its own file dialog. The proxy's socket lives in `/run/user/UID/nizho-firefox/`.

Right after signing in the desktop's services may still be starting. The wrapper waits for
them for up to 20 seconds in all, and for no longer than they need; a start with
`--headless` or without a display keeps the shorter times. If they still don't answer,
a window says once in each sign-in what does not work until Firefox is started again, and Firefox opens
after it. The log gets the reason every time.
This wrapper replaced an earlier private `dbus-daemon` inside the sandbox.

## Test mode

`scripts/vm-test-firefox.sh` checks the sandbox, the linked Downloads folder and the desktop's answers in a
test VM, and lists what a person has to look at.

```bash
firefox --shell          # interactive bash in the identical sandbox
firefox --shell -c 'cmd' # non-interactive command in the identical sandbox
```

The `--shell` mode uses the exact same `BWRAP_ARGS` array as the browser launch.
It exists for isolation testing and is not a privilege-escalation vector (the
sandbox is equally restrictive for bash as for Firefox).

## Isolation proof (verified in VM, 2026-06-08)

This proof predates the Wayland and audio binds and the saved profile folder.
It has not been repeated since.

Setup:
```bash
echo "topsecret_1780909961" > ~/secret.txt   # written to real /var/home/ram/
```

Inside sandbox (`firefox --shell -c '...'`):
```
=== home ls ===
total 0
drwxr-xr-x. 2 1000 1000 40 Jun 8 09:12 .
drwxr-xr-x. 15 1000 1000 300 Jun 8 09:12 ..

=== secret read ===
cat: /var/home/ram/secret.txt: No such file or directory

=== home mountinfo ===
656 574 0:69 / /home rw,... - tmpfs tmpfs rw,...
658 574 252:4 /ostree/.../ram/Downloads /var/home/ram/Downloads rw,... - xfs ...

=== etc contents ===
alternatives fonts hosts ld.so.cache ld.so.conf.d nsswitch.conf pki resolv.conf ssl

=== NM in etc ===
ls: cannot access '/etc/NetworkManager': No such file or directory

=== nizhod in etc ===
ls: cannot access '/etc/nizhod': No such file or directory
```

After sandbox exit: `~/secret.txt` unchanged in real home. Sandbox writes went to
tmpfs and were discarded.

**The proof uses `firefox --shell`, not a hand-reconstructed bwrap invocation.**
The sandbox args are a single array in the wrapper; `--shell` reuses them directly.

## Regression checks (same boot, verified)

- `systemctl is-active nizhod` → `active` (Phase 2 privacy enforcers intact)
- `mount | grep composefs` → `ro` overlay (Phase 3 composefs rootfs intact)

## What this demonstrates vs. what it is not

**Demonstrates:**
- A compromised browser process cannot read files from the user's home directory,
  except `~/Downloads` and its own profile folder
- WiFi credentials (NM), daemon config (nizhod), and host identity (machine-id) are
  not visible to the browser

**Not yet implemented (known scope boundaries):**
- Encryption of the saved profile beyond what the disk itself has
- Blocking the unsandboxed launch path (`/usr/bin/firefox-unwrapped`)
- Wayland socket isolation (the compositor socket is bound as is; KWin is told the browser is sandboxed)
- Microphone control (the audio socket allows recording)
- A seccomp filter or a separate network namespace
- Per-app sandboxing beyond Firefox (Phase 4 scopes to one reference app)
- TPM-sealed browser profile (requires PCRs 11-15, which are blocked by Phase 3
  platform limitation — see PHASE3-FINDINGS.md)
