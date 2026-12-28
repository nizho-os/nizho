# Parts that are left out of a version

Nizho changes some of KDE's and Fedora's files and builds small programs against them. When KDE or Fedora changes such a
file, our change may no longer fit. One failed step used to stop the whole image, and with it every update, security
fixes included. Now the part that does not fit is left out and the image has KDE's or Fedora's own part instead.

## The rule

- **Whole or not at all.** A step that fails puts every file back as it was. Half a change is never in the image.
- **Nothing points to what is missing.** Menu entries and autostarts of the part go too.
- **It is said.** Settings > General > "Not in this version", the file `/usr/share/nizho/left-out.tsv` (empty when nothing is
  missing), the summary of the Image run, and on main one issue for each part. The issue follows the newest run and closes when
  the part is back.
- **Privacy and updates are not left out.** There the build stops, see below.

The parts, their names and what people have instead are in [`system/build/parts.tsv`](../system/build/parts.tsv).
`system/build/nizho-part` does the work and explains its commands; `system/build/leave-out.sh` says what goes with each part.

## When a version is not published

A step can also fail because of our own mistake. The Image workflow decides after the build (`scripts/release/left_out.py`):

- **A push, a pull request, or a run started by hand** stops when a part is missing that the published version (`latest`) has.
  When `latest` cannot be read, it stops too.
- **The weekly run** brings security updates and nobody watches it. It publishes with up to three parts missing and stops
  at four. This holds only when the last run on main that was not a weekly one ended well. If it was stopped, or GitHub does
  not say, main may hold the very mistake that stopped it, and the weekly run is as strict as a push.
- **When an update cannot wait:** Actions > Image > Run workflow on `main`, with `publish_anyway`. It is published whatever is
  missing.

## What still stops the build

- The update path: the signature policy, the checks after a start, the update timer and its gate.
- Privacy: nizhod, the firewall zone, the Firefox sandbox, KDE Connect's start at sign-in, the count sent to Fedora.
- The moving wallpaper is a special case: without our change the plugin asks the location service, so it is then
  taken out of the image and a still picture is shown. The last step of the build stops if the plugin is there unchanged.
- KDE's administrator password window: the step that keeps the typing program out of it.
- A download that fails, a wrong checksum or a wrong signature. A bad minute of a server must not cost anybody a part. (One
  exception: if our dock ever needs a package that Fedora's dock does not, that one is fetched inside our step.)
- Our own programs that do not depend on KDE's or Fedora's files (Settings, setup, App Library and the rest).

## Repair a part

1. The summary of the Image run, and the issue, have the reason: the first error of the step.
2. Fix the change so that it fits the new file, and run `python3 -I scripts/test-left-out-parts.py`. With
   `NIZHO_FEDORA=DIR` it runs the steps on real Fedora packages unpacked in DIR.

People get their choice back with the part: the moving wallpaper, the swipes and Tamil or Hindi typing.

## Try it

Build with `--build-arg NIZHO_BREAK="dock wheel"` (ids from `parts.tsv`, or `all`): the files of these parts are spoiled
before our step runs. On GitHub: Actions > Image > Run workflow on a `test/**` branch, with `break_parts`. That image gets only
the tag `candidate-broken-` and the commit, never `candidate`, and no Live ISO. On other branches the run refuses.

## Add a part

Add a line to `parts.tsv`, a case to `leave-out.sh`, and run the step through `nizho-part try` or, in a builder stage,
`nizho-part make`. The test fails if one of the three is missing. Never do this for a step that keeps something private or keeps
updates working.
