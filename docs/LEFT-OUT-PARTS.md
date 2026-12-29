# Parts that are left out of a version

Nizho changes some of KDE's and Fedora's files and builds small programs against them. When KDE or Fedora changes such a
file, our change may no longer fit. One failed step used to stop the whole image, and with it every update, security
fixes included. Now the part that does not fit is left out and the image has KDE's or Fedora's own part instead.

## The rule

- **Whole or not at all.** A step that fails puts every file back as it was. Half a change is never in the image.
- **Nothing points to what is missing.** Menu entries, services and autostarts of the part go too. A widget somebody has on
  the desktop or in the top bar becomes a stand-in, so its place and settings are there when the part comes back.
- **It is said.** Settings > General > "Not in this version", `/usr/libexec/nizho-upgrade status`, the summary of the
  Image run, and one issue for each part with the label `left-out`.
- **Privacy and updates are not left out.** There the build stops, see below. One case is solved by leaving out more: without the
  change to the administrator's password window, Tamil and Hindi typing goes too, with the typing program itself.

The parts, their names and what people have instead are in [`system/build/parts.tsv`](../system/build/parts.tsv).
`system/build/nizho-part` does the work and explains its commands; `system/build/leave-out.sh` says what goes with each part.

## What still stops the build

- The update path: the signature policy, the checks after a start, the update timer.
- Privacy: nizhod, the firewall zone, the computer's name in DHCP requests, Avahi, AirPlay search, the count sent to Fedora,
  the root key fetch, the braille key, link types.
- Music titles on the lock screen: KDE has a setting that hides them. If KDE renames or removes it, the build stops.
- The moving wallpaper is a special case: without our change the plugin asks the location service, so it is then
  taken out of the image and a still picture is shown.
- A download that fails, a wrong checksum or a wrong signature. A bad minute of a server must not cost anybody a part.
- Our own programs that do not depend on KDE's or Fedora's files (Settings, setup, App Library and the rest).

## Repair a part

1. Open the issue with the label `left-out`, or the summary of the Image run. The reason is the first error of the step.
2. Fix the change so that it fits the new file, and run `python3 -I scripts/test-left-out-parts.py`. With
   `NIZHO_FEDORA=DIR` it runs the steps on real Fedora packages unpacked in DIR.
3. When main builds an image that has the part again, the issue closes by itself.

People get their choice back with the part: the Ribbon dock, the moving wallpaper, the swipes and the widgets.

## The next Fedora

The workflow **Next Fedora** builds the image on the coming Fedora releases every week and publishes nothing. It uses a copy of
the Containerfile in which a failed step does not end the build (`scripts/next-fedora/`). The summary lists every step
that would stop the real image, with its line, and the parts that were left out. Repair from the top: a later one can be the
result of an earlier one. The run is red when a step failed, and green when only parts were left out.

## Try it

**Actions > Image > Run workflow** on a `test/` branch, with `break_parts` set to one or more ids (`dock wheel`) or
`all`. The build argument `NIZHO_BREAK` then spoils the files of these parts before our step runs. On main the run refuses it.
The image gets the tag `candidate-broken-<commit>` only: never `candidate` or `latest`, no issue, no ISO.

## Add a part

Add a line to `parts.tsv`, a case to `leave-out.sh`, and run the step through `nizho-part try` or, in a builder stage,
`nizho-part make`. The test fails if one of the three is missing. Never do this for a step that keeps something private or keeps
updates working.
