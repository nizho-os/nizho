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

## Publish now (an urgent fix)

1. Merge the fix to main.
2. **Actions > Image** (left side) **> Run workflow** (right side).
3. Branch: `main`. Tick **Publish now**. Press the green **Run workflow**.
4. When it is done, open the run. The summary says **Published 44...**, or **Not published** and why.

There is no button that skips the start test. If it is red, open the run, read the lines that begin with FAIL, and look at
the screenshots in the artifact `start-test-...` at the bottom of the page. If the reason was the network, choose
**Re-run jobs > Re-run failed jobs**.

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
- **On each computer:** the Updates app shows a line when no automatic check for updates has worked for two weeks, or
  when the checks work but the newest version they found is older than that. Only a person who opens the app sees it, and nothing
  is sent.
- **From people:** a report that updates stopped. Take one such report seriously: others may have the same and not write.
  Publishing a repair does not reach a computer whose updater is broken. Its owner has to
  choose **Download update** in the Updates app, or type `sudo bootc upgrade`. Say that in the issue and on the website.
