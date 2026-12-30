# How an image becomes `latest`

Status on 2026-12-23: built. The rules and the decisions are tested with a made-up registry and a made-up machine
(`scripts/test-release.py`, `scripts/test-start-test.py`). **The start test has not run on GitHub yet**, so nothing
here is proven for a real image. Do "Prove it first" below before this is merged, then write the result here.

What to click is in [MAINTAINER.md](MAINTAINER.md).

## The way of one image

Installed computers follow the tag `latest`. They download it in the background and use it at the next restart.

    build -> sign -> own names on the registry -> start test -> publish (move latest)
                                                     |
                                                     fails or runs out of time: latest stays

1. **Build** (`image.yml`, job `build`). As before, but the image only gets names of its own:
   `44.YYYYMMDD.N` and `sha-xxxxxxx.N`. N is the number of the run. A run that was started again adds its attempt
   (`44.20270125.310.2`). No later build uses the same name.
2. **Start test** (job `start-test`). A virtual machine gets the version people have now, and an account. It switches to
   the new image with the signature rule it came with, restarts, and signs in at the login screen. It goes back, returns
   to the new image, and that one must download and start the version after it.
   The job holds no secret and may not write to the registry.
3. **Publish** (job `publish`). Moves `latest` to exactly the image that passed, if the rules below allow it.

Beside the last step, the job `attest` stores a public record of which commit and workflow built the image that passed
([BUILD-ATTESTATION.md](BUILD-ATTESTATION.md)). Nothing waits for it. If it fails, the run is red, and `latest` still
moves by the rules here. "Re-run failed jobs" then makes the record without a new build.

| Run | Built | Start test | Published |
|---|---|---|---|
| Monday and Thursday (03:17 UTC; GitHub often starts it hours later) | yes | yes | yes |
| Started by hand on main with "Publish now" | yes | yes | yes |
| Merge to main, or started by hand without it | yes | yes | no |
| `test/start-*` branch | candidate tags | yes | no |
| Other `test/**` branch | candidate tags | no | no |
| Pull request | built only | no | no |

## What the start test asks

It passes only if all of this is true for the new version:

- the computer accepts it, and after the restart it runs that very image;
- the login screen, the privacy service and the firewall run and do not keep restarting;
- the privacy service itself says that each of its settings is in place: encrypted name lookup, the firewall's zone,
  the made-up network address, the neutral name, temporary IPv6 addresses, the browser's sandbox;
- greenboot's check ran and passed, and the version is no longer on trial;
- no service failed that did not fail in the version before;
- typing the password at the login screen leads to the desktop, and the window manager, the desktop and the dock are
  still the same programs 30 seconds later;
- neither the login screen nor the desktop is one empty colour, the bar and the dock are drawn, and the Meta key opens
  the launcher (measured on the screenshots);
- a website name is found, and the check for updates (the one the Updates app uses) works;
- updates must still be signed, and a file in the user's folder is still there;
- **it can update itself**, see below;
- after `bootc rollback` and a restart the version before runs, signing in works, and the file is still there.

**The update after this one.** A version whose updater is broken would be the last one a computer gets by itself, and no
repair would reach it. So the test asks the new version to update once more:

1. The timer that looks for updates came up by itself with the computer and has a next run.
2. The update service is started as the timer does it. It must succeed and leave a new note
   (`/var/lib/nizho-update/last-success`). A run that was skipped is not a pass.
3. The test makes a next version: the image under test plus one small file, signed with a key made for this run. Only the
   test machine can see it (`scripts/start-test/next_version.py`); nothing goes to the registry. The machine still
   follows `ghcr.io/nizho-os/nizho`, and only the address behind that name is changed.
4. The update service must refuse that version, because of the signature.
5. The key is added for this one tag. The check must find the version, and the update service must download it, so that
   it waits for the restart.
6. The machine restarts, and must then run that next version. The last step of an update is done while the computer shuts
   down, by the version that is running. A version that breaks it would download every update and never start one.

Not covered: the timer's own hours. The test starts the service instead of waiting for them.

Faults of the version people have *now* are only noted. Otherwise a broken version could never be replaced by its
repair. If that version does not start at all in the test, put an older one back first.

**What it does not show.** A virtual machine has no real graphics card, Wi-Fi, sound, battery or sleep. The test
measures that something is drawn where the bar and the dock are, and that the picture changes with the launcher. It does
not see wrong icons, wrong colours or unreadable text. **Look at the screenshots of every run in the first weeks.** The
test covers one update from the version people have now, not from an older one, and not a computer with an encrypted disk
or added packages. There is no test yet that an update which does not start goes back by itself. And the alarm starts a
failed weekly run once more, so an image that starts only every second time can pass on the second try.

The dock it looks for is the one the test account has chosen: the Ribbon Dock, which a new account starts with, or Classic
in an account from before that. A Ribbon that failed and left its place to Classic counts as a missing dock, except in a version
that comes without the Ribbon (`LEFT-OUT-PARTS.md`): there Classic is the dock. The
test account was made with the version before, so the test also looks at the file that gives a new account its Ribbon Dock:
without it the version does not pass. If a third dock comes, change `guest-facts.sh` in the same commit. Otherwise every
run is red.

## When it does not publish

`scripts/release/release.py` decides, and says why in the run's summary. It does not publish when

- the tested image is not the built one, its signature is not good, or its name points to another image (red);
- the registry or GitHub does not answer: what cannot be found out is never a yes (red);
- an open issue has the label `updates-paused`;
- the image was taken back once with "Put a version back" (tag `withdrawn-...`);
- it is older than 3 days, or not newer than `latest`. So a run from last week that is started again cannot bring
  old packages back.

A published version also gets the tag `published-VERSION`. "Put a version back" accepts only those, and the versions
from before the start test, which have no run number. It refuses a version that was itself taken back, and shows how old the
chosen one is. It is not a way around the start test.

## Who can do what

- Only people with write access can start a workflow. Setting a label needs write or triage access. GitHub drops labels
  that others put on a new issue. An issue or pull request from a stranger cannot pause or publish anything.
- A pull request from a fork gets a read-only token and no signing key.

**Known risk, accepted on 23 December 2026.** Everyone with write access to the repository is trusted with updates. Such a
person can change a workflow on a branch of their own and move `latest` from there, and can merge to main without a
second person's approval. Computers still refuse an image without Nizho's signature, but would accept an older signed
one, or one that failed the start test. `watch.yml` notices the second kind within hours, unless the name
`published-...` was added as well, and it prevents nothing. So give write access to as few people as possible, and ask
those who have it to protect their account with two-factor sign-in.

Two runs at once: weekly runs and "Publish now" never wait behind merges and are never dropped for them. Publishing and
putting back share one queue (`move-latest`), one at a time. A put-back opens its pause first.

## When updates stop

This gate can stop updates, security fixes included: when the start test is red, when a pause is forgotten, or when
the workflow is switched off. `watch.yml` looks four times a day. It starts a failed weekly run once more, and opens an
issue labelled `updates-alarm` when that fails too, when `latest` is older than 9 days, or when a pause lasts longer
than 9 days. It is one issue, not a reminder every week. It also opens one when `latest` is not signed, was taken back, or
did not come through the start test.

GitHub switches scheduled workflows off after 60 days without activity in the repository, the alarm too. What is left then
is on each computer: the Updates app shows a line when no automatic check has worked for three weeks (on a new
computer, from its setup), or when the checks work but the newest version they found is 30 days old or older. An
installer that is older does not set it off before the first check. It is decided there and sent to nobody.

## Prove it first

A test that was never seen to fail proves nothing. Do this from a branch that holds this change, before the merge.
All five images are signed with the candidate key, which computers refuse. The test first checks that refusal, then
adds the key inside its own machine.

1. Write down where `latest` is:

       skopeo inspect --no-tags docker://ghcr.io/nizho-os/nizho:latest | grep '"Digest"'

2. The good one:

       git switch -c test/start-good
       git push origin test/start-good

3. The login screen broken on purpose:

       git switch -c test/start-broken-login test/start-good
       cat >> Containerfile <<'END'
       RUN mkdir -p /usr/lib/systemd/system/sddm.service.d && printf '[Service]\nExecStart=\nExecStart=/usr/bin/false\n' > /usr/lib/systemd/system/sddm.service.d/99-broken-on-purpose.conf
       END
       git commit -m "test: break the login screen on purpose" Containerfile
       git push origin test/start-broken-login

4. The dock broken on purpose:

       git switch -c test/start-broken-dock test/start-good
       echo 'RUN ln -sf /usr/bin/false /usr/bin/crystal-dock && ln -sf /usr/bin/false /usr/bin/nizho-ribbon-dock' >> Containerfile
       git commit -m "test: break the dock on purpose" Containerfile
       git push origin test/start-broken-dock

5. The updater switched off on purpose:

       git switch -c test/start-broken-updater test/start-good
       echo 'RUN systemctl mask bootc-fetch-apply-updates.timer' >> Containerfile
       git commit -m "test: switch the updater off on purpose" Containerfile
       git push origin test/start-broken-updater

   And the last step of an update, done at shutdown, switched off:

       git switch -c test/start-broken-shutdown test/start-good
       cat >> Containerfile <<'END'
       RUN mkdir -p /usr/lib/systemd/system/ostree-finalize-staged.service.d && printf '[Service]\nExecStop=\nExecStop=/usr/bin/true\n' > /usr/lib/systemd/system/ostree-finalize-staged.service.d/99-broken-on-purpose.conf
       END
       git commit -m "test: break the last step of an update on purpose" Containerfile
       git push origin test/start-broken-shutdown

6. Actions > Image. Each branch has one run. What must be seen:

   | Branch | `build` | `start-test` | Its summary | `publish` |
   |---|---|---|---|---|
   | `test/start-good` | green | green | only PASS and NOTE lines | skipped |
   | `test/start-broken-login` | green | **red** | `FAIL (new version)`: it restarted by itself, or no login screen | skipped |
   | `test/start-broken-dock` | green | **red** | `the dock (nizho-ribbon-dock) is not running`, or `crystal-dock` while the version before still starts with Classic | skipped |
   | `test/start-broken-updater` | green | **red** | `the timer that looks for updates is off` | skipped |
   | `test/start-broken-shutdown` | green | **red** | `downloaded, but the computer did not start it` | skipped |

   In the good one these lines must be there: `PASS: the bar and the dock are drawn, and the launcher opens`, `PASS: the
   update service refuses a next version` and `PASS: after a restart the computer runs that next version`. Red for another reason does not count. Open the artifact `start-test-1`
   and look at the screenshots too.
7. Repeat step 1: the digest must be the same.
8. Delete the five branches. The tag `candidate` may now be one of the broken images: do not make a USB stick from
   it before the next test branch has built.

After the merge, on main:

9. Actions > Image > Run workflow, without "Publish now". `start-test` green, `publish` skipped, `latest` unchanged.
10. The same with "Publish now". `latest` is the new version. Update a real test computer to it.
11. Actions > Put a version back, with the version before. On the test computer, the Updates app must offer it.
    **Nobody has tried yet that a computer accepts an older version as an update.** Try it on two computers: one as
    installed, and one with an added package (`rpm-ostree install`). The second one updates with `rpm-ostree upgrade`,
    which may refuse an older version.
12. While the pause issue is open, run "Publish now" again: the summary says "Not published". Close the issue.
13. Actions > Watch > Run workflow with 0 days: an issue must open, and you must get a mail. The next run closes it.
