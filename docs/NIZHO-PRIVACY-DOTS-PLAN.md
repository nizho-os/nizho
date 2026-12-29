# Privacy dots

The idea: when a program is using the microphone, camera or screen, the desktop
shows a coloured dot and can name the program. Phones do this; Linux desktops
have no standard equivalent (see NIZHOWM-DESIGN-RESEARCH.md). It claims only
what the system reports, so this document starts from what is measured and what
the code does.

## 1. Status

Status as of 28 December 2026.

Built:

- A session detector, `nizho-privacy-dots`, that reads PipeWire.
- In it, a watch on the camera and recording devices for programs that open them
  without PipeWire (section 2a).
- Dots in the top bar after the privacy pill.
- A short run animation on the built-in screen.
- Corner dots on any screen where no bar shows them.
- A list of the programs in quick settings.

The old toast and the amber top-right pill are removed.

Not built: a part of the device watch that runs as root and could name programs
of other users. Not yet tried on the Nokia or the G14.

## 2. How a program is named

Measured on a Linux laptop running PipeWire (the audio and video system Nizho
uses):

- When an app records, the graph gains a stream node (`Stream/Input/Audio`)
  with an active link from the microphone node (`Audio/Source`). The
  microphone node changes from `idle` to `running`.
- When the recording ends, the stream node disappears and the microphone node
  goes back to `idle`. The change is visible within a second or so.
- Cameras use the same pattern (`Video/Source`, `Stream/Input/Video`). Screen
  sharing appears as a video stream made by another program.
- The app name on a stream is supplied by the app and can be false. For apps
  that talk to PipeWire directly, PipeWire also records the real process ID
  (`pipewire.sec.pid`) from the connection itself. Sandboxed apps carry a
  portal app ID.
- Apps that use the PulseAudio compatibility layer (Firefox does) are different.
  Measured with a test recorder: `pipewire.sec.pid` is the compatibility
  server's own process ID (1448 in the test), not the recorder's (47124). The
  real ID only appears in `application.process.id`, which the app supplies.

Each capture therefore has a `source`:

- `program`: the full path from `/proc/<pid>/exe`, where the pid is
  `pipewire.sec.pid` and the client is not a relay.
- `portal`: the app ID from `pipewire.access.portal.app_id`.
- `app`: only the name the app gave itself. It is shown with "(name given by the
  app)".

A name is shown without line breaks and without characters that turn the text around, and cut at 64 characters.

A capture is every node the data of a microphone, camera or shared screen reaches over active links, so one that
goes through a sink or filter the program made itself is shown too, with the node in between. A capture is shown
from the moment its link becomes active and stays for at least 3 seconds, also when it ended after a tenth of
a second; its end in the last 24 hours can be told up to 3 seconds late.

What a dot may claim: an active capture stream exists or a program has a capture
device open, and which program or app ID it belongs to, as above. What it may not
claim: that nothing else is capturing.

Not covered: a compromised kernel or root, virtual inputs (a loopback or a
monitor of speaker output counts as an input), and what section 2a lists.

## 2a. Programs that do without PipeWire

`nizho-sensors/src/devices.rs`. The kernel (inotify) reports each open and close of
`/dev/video*` and `/dev/snd/pcmC*D*c`, and new files in `/dev` and `/dev/snd`; watching
a device file does not open it. While nothing opens one, this part sleeps without a
time limit: on a laptop with four camera files and one recording device it woke up
2 times in 40 s, at the start and at the end of the measurement (28 Dec 2026).

- **Who.** A sound card names the process in `/proc/asound/card*/pcm*c/sub*/status`.
  For a camera the open files of this user's processes are searched. The program is
  shown with its path, as `source` `program`.
- **A program in its own view of the files** (a box such as bubblewrap, also the one around
  Firefox here) can lay any file under any path. It gets no path, with PipeWire or without,
  and is shown with the name it gives itself.
- **Another user's program**, or one that hides its open files, can not be looked up. On
  a sound card it is shown with the name it gives itself (`source` `app`). On a camera it
  has no name: the dot shows, and the text says "An app (could not be named)". That it
  still has the camera open is read from the number of opens the driver's module counts.
- **PipeWire and WirePlumber** open the same files for everybody else. They are left out
  when they are `/usr/bin/pipewire` or `/usr/bin/wireplumber` in the service of that name;
  a program that is only called so is shown.
- **Open counts as use.** The kernel does not tell every user whether pictures are being
  taken. A program that lists the cameras opens each one for a moment: opens
  shorter than 15 ms show no dot, unless they add up to 45 ms in 10 s. A program that
  looks longer than that shows a dot although it took no picture.
- **Shown** for at least 3 seconds and kept in the last 24 hours, like the others.

What stays invisible here: a root program or kernel module that hides; a device file
made by root in another place, as in a container run by root; a camera another user's
program had open before the detector started; a camera or USB microphone driven over raw
USB, past the kernel's driver; the time in which this user has no right to the devices
(another user is at the screen); and a detector that was stopped, which any
program of the same user can do.

## 3. Session D-Bus interface

`org.nizho.PrivacyIndicator` at `/org/nizho/PrivacyIndicator`, on the session
bus. It changes nothing on the system; it serves the top bar and quick
settings.

- `Captures` (s, read): a JSON array of `{kind, name, source, path, app_id,
  since}`. `kind` is `camera`, `microphone` or `screen`; `source` is `program`,
  `portal` or `app`; `path` and `app_id` are strings or null; `since` is unix
  seconds (0 = unknown). Ordered camera, microphone, screen, then name.
  `PropertiesChanged` is sent only when the text changes, and `since` stays the
  same while a capture continues.
- `State` (s, read): `unknown` until the first complete read of the PipeWire
  graph and whenever a read fails (PipeWire not running, `pw-dump` failing or
  printing incomplete JSON), and while the device watch of section 2a does not run; `ok` otherwise. While it is `unknown`, `Captures`
  has at most the programs of section 2a and the start times of the others are forgotten. A reader must show that as "not
  checked", never as "no use". A reader that does not know `State` sees an
  empty list, as it did before. One failed read while a list from a complete
  read is on show does not empty it yet: the graph is read again after 1 s, and
  only if that fails too does `State` become `unknown`. In that second the list
  is the one from the last complete read. After that the graph is read again
  every 10 s until a read succeeds. Unit-tested (`state.rs`); not yet read
  from a running session with `busctl`, and the retry has not been seen with a
  real failing `pw-dump`. The two bar widgets do not read `State` yet.
- `History` (s, read): who captured what earlier, for the Privacy page of
  Crest: `{"since", "uses": [{kind, name, source, path, app_id, from, to}],
  "unchecked": [[from, to]]}` in unix seconds, `to` 0 while it lasts. It is
  kept in the memory of this program only, for at most 24 hours and 300 uses,
  and is gone after a sign-out or restart of the dots. `since` is the time from
  which everything is known, except for the times in `unchecked`: a read that
  failed, or the computer was asleep (noticed at the next read, so up to a
  minute late). `PropertiesChanged` names it without its text. Any program of
  the same user can read it on the session bus, as it can `Captures`; the
  sandboxed Firefox has no session bus. Unit-tested (`history.rs`).
- `RunScreen` (s, read): the connector that plays the run animation, or an empty
  string.
- `RunInMs` (u, read): 320 times the slow-motion factor.
- `SetAnchor(s screen, i x_from_right, i y_centre, i bar_bottom, b animate)`: a
  bar tells the detector where its dot row ends. `screen` must match
  `[A-Za-z0-9._-]{1,64}` and each integer must be in 0..16384, otherwise the
  reply is `org.freedesktop.DBus.Error.InvalidArgs`. A bar's anchors are dropped
  when it leaves the bus.
- `ClearAnchor(s screen)`: removes an anchor, only for the program that set it.
  The bar calls it when it is destroyed or moves to another screen.

The detector owns the name without queueing; a second instance runs without the
bus.

## 4. What the user sees

**Bar dots.** After the privacy pill: a hairline, then one 8 px dot per kind in
use with a 5 px gap, in fixed order (camera, microphone, screen). The colours are
fixed and never the accent, with one set per bar: on the dark bar camera #3fbf7f,
microphone #f0a63a, screen #4f8fe0; on the light bar camera #17714a, microphone
#8f5300, screen #2c5fb3. The bar picks the set from its text colour, and the run
dot reads the same choice from the colour scheme, so it lands in the bar's colour.
Hovering the pill or the dots shows Plasma's tooltip for the widget: the privacy
line, and under it who is capturing, such as "Camera: Zoom · Microphone: Zoom".
Clicking the dots does nothing. The pill's accessible description carries the
same text.

**Run screen.** NIZHO_DOTS_RUN_SCREEN if it names a connected screen ("none"
turns the run off); otherwise the first `eDP-`, `LVDS-` or `DSI-` screen;
otherwise the only monitor; otherwise none.

**The run.** On the run screen a dot starts at the top centre (where a webcam
usually is), dips 6 px under the bar and lands in its slot in about 320 ms. When
the capture ends it goes back the same way in about 280 ms. With KDE's animation
speed set to instant the dots only fade, as they do on every other screen. (At
that setting Plasma reports the long animation duration as 1 ms, not 0, so the bar
treats 1 ms or less as reduced motion.) When a screen is plugged in or out the run
screen is worked out again, including once the new screen's connector name is
known.

**Corner dots.** Any screen without a bar anchor (Focus layout, the pill removed,
plasmashell gone) shows the same dots in its top-right corner, or just under a
bar that reserves space, with the same tooltip. They wait 800 ms after an anchor
goes away and 3 s after the detector starts, so a bar that is only moving or
loading does not cause a flash.

**Quick settings.** One chip per kind in use. Clicking a chip or pressing Enter
shows or hides the list. Each row has the name, a line "Kind · /path", "Kind ·
app.id" or "Kind · name given by the app", and "since <time in the user's
locale>". Below the rows is "App permissions — For apps installed with App Library",
which opens `nizho-perms`. `nizho-perms` controls only App Library (Flatpak) apps; it
has no camera switch of its own (its "All devices" switch covers cameras along
with other hardware) and cannot control native apps.

**KDE's own icons.** The tray's camera indicator is left out, and plasma-pa's
microphone icon sits under the tray arrow. New bars get this; existing bars get
it once through `nizhoBarV6`. Both can be shown again in the tray settings.

## 5. Test switches

- `NIZHO_DOTS_SLOWMO=1..20`: slows the run by that factor.
- `NIZHO_DOTS_RUN_SCREEN=<connector>|none`: overrides the run screen.
- `NIZHO_DOTS_DEBUG=1`: prints how often the graph is re-read.

## 6. What was seen live

| Kind | How produced | Seen | Date | Evidence |
|---|---|---|---|---|
All rows: QEMU/KVM VM, image from branch `test/low-memory` (1f33bc9) with this
branch's detector and two widgets copied in by hand, virtual sound card
(`intel-hda`). Not real hardware.

| Kind | How produced | Seen | Date | Evidence |
|---|---|---|---|---|
| Microphone, native | `pw-cat --record` | Yes: kind microphone, name pw-cat, source program, path /usr/bin/pw-cat | 7 Dec 2026 | `Captures` read with busctl; orange dot in the bar |
| Microphone, PulseAudio layer | `parec` | Yes: name parec, source app, no path | 7 Dec 2026 | `Captures` read with busctl. The quick-settings row for it was not looked at |
| Camera, simulated in the VM | gst `pipewiresink mode=provide` Video/Source with media.role=Camera, linked by hand (`pw-link`) to a `pipewiresrc` consumer; simulated, not real hardware | Yes: kind camera, name gst-launch-1.0, path /usr/bin/gst-launch-1.0 | 7 Dec 2026 | `Captures`; green dot; quick-settings row |
| Screen, simulated in the VM | The same without the camera role; simulated | Yes: kind screen, name gst-launch-1.0 | 7 Dec 2026 | `Captures`; blue dot; quick-settings row |
| Real webcam on the host | Not run | | | |
| Real portal screen share | Not run | | | |

Behaviours:

- Run animation (slow-motion screendumps at start, middle and end): seen. The dot comes down from the top centre, passes under the bar and rests in its slot; on stop it goes back up, drawn above an open quick-settings panel. Two bugs found and fixed on the way: the dots never appeared in the bar (the row stayed hidden), and the run window was 1 px wide.
- A click reaches the bar during a run: seen once, quick settings opened while the dot was in flight (run slowed 20 times).
- Reduced motion gives a fade only: seen after a fix. With the speed set to instant the bar now sends animate=false and the dot appears in place.
- Second screen fades; the override works: seen with two virtual screens. With no built-in screen neither runs the animation and both fade in. With `NIZHO_DOTS_RUN_SCREEN=Virtual-2` the run plays on the second screen and the first fades. After unplugging and plugging back the second screen the run screen went back to Virtual-2 only after a fix (the new screen's name arrives late).
- Corner dots with the pill removed, and with plasmashell killed: seen. With plasmashell stopped the dot shows in the top-right corner with the same tooltip; with only the pill removed it shows just under the bar; when plasmashell comes back the dot returns to the bar.
- No corner flash when the detector starts: none seen in four screendumps over the first 3 s, with a capture running.
- The quick-settings list updates live: seen. Stopping the simulated screen removed its chip and row with the panel open.
- Light and Dark: all three dots show on both. Contrast measured from screendumps: on the dark bar 7.4:1 (camera), 8.5:1 (microphone), 5.3:1 (screen); on the light bar 1.5:1, 1.3:1 and 2.1:1, below the 3:1 usually asked of interface marks. Since 10 Dec the light bar has its own darker set, worked out at 3.9:1, 4.0:1 and 4.0:1 against the light bar's luminance taken from those readings; not yet measured again from a screendump.
- Idle CPU and RSS: about 0.1 % CPU over one minute, with two captures and with none; 40 MiB RSS, about 21 MiB PSS.

Anything not listed here was not seen live.

## 7. Known gaps

- Over a full-screen window the corner dots should show; not yet seen on a real
  screen.
- The device watch (section 2a) was tested with stand-in device files and `/dev/full` in
  place of a camera, not with a real camera, sound card or virtual machine.
- The kinds differ by colour only; the tooltip and quick settings name them.
- The light-bar colours (10 Dec) are calculated, not yet re-measured on a light bar in the VM.
- While the screen is locked no dot shows, even though capture can go on.
- KDE's tray hiding (`nizhoBarV6`) was not seen live: the test image did not
  include it, so the tray's own camera and microphone icons still showed.
- The pill's green status dot sits next to the green camera dot.
- Only one screen runs the animation, and with no built-in screen the guess may
  not be where the webcam is.

## 8. Done means (each in the VM first, then on the Nokia)

- A normal app recording shows a dot naming the right program, and the dot goes
  away within 2 seconds of the recording ending.
- A test app that lies about its name still shows its real program, or is shown
  as "name given by the app".
- Camera through the portal and screen sharing from Firefox each show a dot.
- An app that opens a capture device directly shows a dot through the device
  watch.
- Light and Dark both read clearly.
- Idle CPU use is near zero. Strings pass the honesty audit.

Nokia/G14 first, then ship.
