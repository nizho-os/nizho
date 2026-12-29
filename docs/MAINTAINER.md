# Looking after updates: what to click

For the person who keeps Nizho going. Why it works this way: [RELEASE-GATE.md](RELEASE-GATE.md). You need write access to
`nizho-os/nizho` on GitHub.

A red run is not an emergency: people keep the version they have. A **bad version that is out** is one. Put the old
version back first, look for the reason later.

## Every week

Monday's run builds, tests and publishes. Thursday's is the second chance. In the first weeks, look at the screenshots
of each run (artifact `start-test-...`): does the login screen look right, are the icons there, can the text be read? The
test cannot see that. Two more things:

- On the repository page choose **Watch > All activity**, so that the alarm issue reaches you by mail.
- Make at least one commit a month. After 60 days without activity GitHub switches the weekly runs and the alarm off. To
  switch them on again: **Actions > Image > Enable workflow**, and the same for **Watch**.

An issue with the label `left-out` means that a part of Nizho did not fit Fedora or KDE any more. Updates go on without
it. What to do: [LEFT-OUT-PARTS.md](LEFT-OUT-PARTS.md).

## Publish now (an urgent fix)

1. Merge the fix to main.
2. **Actions > Image** (left side) **> Run workflow** (right side).
3. Branch: `main`. Tick **Publish now**. Press the green **Run workflow**.
4. When it is done, open the run. The summary says **Published 44...**, or **Not published** and why.

There is no button that skips the start test. If it is red, open the run, read the lines that begin with FAIL, and look at
the screenshots in the artifact `start-test-...` at the bottom of the page. If the reason was the network, choose
**Re-run jobs > Re-run failed jobs**.

## The version

Two names, for two questions:

- **The version, "Which Nizho is this?"** It is the one line in the file `VERSION`. The image build takes it from there for Settings,
  Updates, the start menu and the hardware report. Change that file and nothing else. `scripts/test-version.py` looks for a
  second place.
- **The build, "Did I get the newest one?"** `44.20270125.310`: Fedora 44, the day it was built, the number of the run. It is
  new for every build, made by GitHub, and never written by hand. Settings and Updates show it next to the version, and "Put
  a version back" asks for it.

| What changed | `VERSION` |
|---|---|
| Only Fedora's packages (Monday's and Thursday's run) | stays, for example `0.9-preview` |
| You repaired something | the last number goes up: `0.9.1-preview`, `0.9.2-preview` |
| Something new, or the move to the next Fedora | the number in the middle goes up: `0.10-preview` |
| Nizho stops being a preview | the next whole number, without `-preview` |

`-preview` in the name is what makes Settings, Updates, the start menu, the hardware report and the name of the ISO say it. While
it is there, `scripts/test-version.py` stops every page, document and window that calls Nizho a finished version or a system for
every day. Without it, the same test asks for the word to go from the README, the sign-in page and the installer.

In the README, "Version 0.9-preview" also stands for 0.9.1-preview and later repairs. At 0.10 the test asks you to change it.

A person sees that a repair came in the Updates app: "Downloaded update" shows a build with a newer day, and after the restart
"Installed version" shows the new version. Nizho cannot say before the restart which repair is in it, so write the build and one
sentence about the repair on the page GitHub calls Releases.

## A new installer

The installer is an ISO of about 10.5 GB, too big for a GitHub release (2 GB for one file). It lies in two places, so that one can
fail: SourceForge and archive.org. You need a drive with 25 GB free that is not formatted FAT32, and time for two uploads of 10.5 GB.

A weekly update needs no new installer: a computer that was just installed gets the newest version by itself. Make a new one when
the installer changed, or every two to three months.

1. Find the version that is out: **Packages > nizho > View all tagged versions**, the newest tag that begins with `published-`.
2. **Actions > Live ISO > Run workflow**, branch `main`. Leave "Disk layouts" empty, type the version, start. It holds exactly the
   published image. Eight install tests follow, and then the job `sign` signs the SHA-256.
3. When every job is green, get both files onto the big drive (`DRIVE` is its folder, `RUN` the number at the end of the run's address).
   GitHub keeps the ISO 14 days.

       cd DRIVE && export TMPDIR=$PWD
       gh run download RUN -R nizho-os/nizho -n nizho-live-iso -n nizho-downloads
       cd nizho-downloads && mv ../nizho-live-iso/nizho-live.iso "$(cut -d' ' -f3 SHA256SUMS)"
       sha256sum -c SHA256SUMS                       # must end with OK

4. Start one computer from it before anybody else does.
5. Upload the ISO to both places. Do not rename it.
6. In the repository make the folder `downloads/` with the three files `SHA256SUMS`, `SHA256SUMS.sig` and `downloads.json`. Write both
   addresses into `downloads.json`; they must end with the name of the ISO:

       "places": [
         "https://downloads.sourceforge.net/project/nizho/preview/nizho-0.9-preview-20270115.iso",
         "https://archive.org/download/nizho-preview/nizho-0.9-preview-20270115.iso"
       ]

   Merge it to main.
7. **Actions > Check the downloads > Run workflow**. It fetches the whole file from both places and compares size and SHA-256. Green:
   the summary holds the lines for the website. Red: change nothing on the website, the summary says which place is wrong. It is what GitHub's computer
   got: SourceForge sends people to other mirrors, so the comparison on their own computer still matters.
8. Put the lines on the website, and `SHA256SUMS` with `SHA256SUMS.sig` into the GitHub release. A person can then compare two pages.
   Both belong to the same GitHub account, so also write the SHA-256 into the description on SourceForge and archive.org.

The check also runs on the 5th of every month. If it is red, take the bad address off the website the same day.

### How a person checks the download

On Windows, for the website:

1. Open the folder with the ISO. Click the address bar at the top, type `powershell` and press Enter.
2. Paste this line and press Enter. It takes about a minute:

       (Get-FileHash .\nizho-0.9-preview-20270115.iso).Hash -eq "THE SHA-256 FROM THIS PAGE"

3. **True**: the file is the one this page names. **False**: it is damaged, or another file. Delete it, and download it from the other place.

On Linux: `sha256sum nizho-0.9-preview-20270115.iso`, and compare. Who also wants to check who signed the sum, with `cosign.pub` from this
repository:

    openssl dgst -sha256 -verify cosign.pub -signature <(base64 -d SHA256SUMS.sig) SHA256SUMS

A matching SHA-256 says that the file arrived whole and is the one on the page. It does not say that Nizho has no faults.

## Put a version back (a bad update is out)

1. Find the last good version: repository page **> Packages > nizho > View all tagged versions**. Look for a tag that
   begins with `published-`. The version is the part after it, for example `44.20270125.310`.
   A version that was itself taken back is refused. The page of the run shows how old the version is; security fixes made
   since then are not in it.
2. **Actions > Put a version back > Run workflow**. Branch: `main`. Type the version. Press **Run workflow**.
3. Open the run. `check` shows the old and the new digest. When `move` is green, `latest` is that version.
4. An issue "Updates are paused at version ..." is open now. Write there what is broken, and pin it.

If `pause` is green and `move` is red, updates are paused but `latest` did not move: run it again.

Computers get the version at their next update check. Someone who has restarted into the bad version and cannot wait can go
back by hand: [RECOVERY.md](RECOVERY.md).

## Pause and resume

- **Pause without going back:** open any issue, or a new one, and give it the label `updates-paused` (right side, **Labels**).
- **Resume:** close every open issue with that label. The next Monday or Thursday run publishes, or use "Publish now".

A pause also holds back security fixes. After 9 days the alarm opens one issue. It does not remind you again.

## The alarm issue "Updates need a look"

It has the label `updates-alarm`, names the reason, and closes by itself when all is well again.

| It says | Do |
|---|---|
| The scheduled Image run failed twice | Open the link. A server problem: re-run the failed jobs. The start test: see "Publish now" above |
| It failed, was cancelled or ran out of time | Start a new run with "Publish now" |
| The version people get is more than 9 days old | Look at **Actions > Image**. No runs at all: the workflow is switched off, see "Every week" |
| Updates have been paused | Fix the cause and close the pause issue |
| The signature of `latest` could not be confirmed | Run **Watch** again; a server may have been down. If it stays, computers refuse the image: put the last good version back |
| `latest` did not come through the start test, or was taken back | If nobody of you did it, treat it as a break-in: look at who has write access and at recent runs, then put the last good version back |

## Computers that cannot update

You will not see them. Nizho sends nothing home, so there is no list of computers and no count of those that are stuck.
The download number on the package page does not help: it counts downloads, not computers, and our own tests are in it.

What there is instead:

- **Before publishing:** the start test lets the new version download and start one more update. A version with a broken updater
  is not published.
- **On each computer:** the Updates app shows a line when no automatic check for updates has worked for three weeks
  (on a new computer: since its setup), or when the checks work but the newest version they found is 30 days old or older. Only a person who opens the app sees it, and nothing
  is sent.
- **From people:** a report that updates stopped. Take one such report seriously: others may have the same and not write.
  Publishing a repair does not reach a computer whose updater is broken. Its owner has to
  choose **Download update** in the Updates app, or type `sudo bootc upgrade`. Say that in the issue and on the website.
