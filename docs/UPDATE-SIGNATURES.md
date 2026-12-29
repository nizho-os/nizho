# Update signatures: what is checked, and how to see it

Status on 2026-12-23. Read from source and tested in a VM as noted below. Not tested on a real
computer. The changes of 23 December (after a review) are covered by `scripts/test-update-trust.py`
in made-up folders only; none of them has run in a VM yet.

## Short answer

A Nizho computer with the shipped policy refuses a system image from `ghcr.io/nizho-os/nizho` that
is not signed with the Nizho key. This holds although `bootc status` shows no signature line and the origin file says
`ostree-unverified-registry`. That word describes what bootc adds on top, which is nothing. The check
is done one layer down, by skopeo, from the rule in `/etc/containers/policy.json`.

The check covers that one repository. Every other registry address keeps Fedora's default, which
accepts any image. `ghcr.io/nizho-os/nizho-nvidia` has no rule yet.

## How a fetch is checked (Fedora 44 versions)

Versions on 2026-12-22: bootc 1.17.6, skopeo 1.22.4 (containers/image 5.39.4), containers-common
0.67.2.

1. `bootc switch IMAGE` and `bootc install --target-imgref IMAGE` without
   `--enforce-container-sigpolicy` record `ostree-unverified-registry:IMAGE`
   (bootc `crates/lib/src/cli.rs` `sigpolicy_from_opt`, `crates/ostree-ext/src/container/mod.rs`
   lines 257-266 and 318-330). `bootc status` leaves the signature field out for that form
   (`crates/lib/src/status.rs` lines 66-77), so there is no signature line to see.
2. For every fetch bootc starts `skopeo experimental-image-proxy`. It sets a user agent and the
   login file and nothing else (`crates/lib/src/deploy.rs` `new_proxy_config`). The proxy crate
   passes `--insecure-policy` only when `insecure_policy` is set (containers-image-proxy 0.11.2
   `src/imageproxy.rs` lines 612-613), and bootc 1.17.6 never sets it.
3. skopeo therefore loads the default policy (`cmd/skopeo/main.go` `getPolicyContext`) and calls
   `IsRunningImageAllowed` when the image is opened (`cmd/skopeo/proxy.go` lines 252 and 273). A
   refusal ends the fetch before any layer is stored.
4. containers/image picks the rule for the image: the exact reference, then the repository, then
   each parent, then the rule for all registries, then `default`
   (`signature/policy_eval.go` `requirementsForImageRef`). For our repository that is the
   `sigstoreSigned` rule the Containerfile writes.
5. The policy file is root's `~/.config/containers/policy.json` when it exists, otherwise
   `/etc/containers/policy.json` (`signature/policy_config.go` `defaultPolicyPathWithHomeDir`).

Three pieces must be present. Without the rule, unsigned images are accepted. Without the key or
the lookup entry, every update is refused.

| Piece | If it is missing |
|---|---|
| The rule in `policy.json` | The default applies: an unsigned image is accepted. |
| The key `/etc/pki/containers/nizho.pub` | The key cannot be loaded; every update is refused. |
| `use-sigstore-attachments: true` in `/etc/containers/registries.d/nizho.yaml` | skopeo does not look for the signature (`docker/docker_image_src.go` line 928), finds none, and every update is refused. |

Two more cases where nothing is fetched at all:

- Two files in `/etc/containers/registries.d` name the same address. skopeo then refuses every
  registry image, podman's too ("... defined both in ..."; seen with skopeo 1.24.0 on the build
  computer, not yet with the image's 1.22.4). `check` reports this.
- `policy.json` is valid JSON that skopeo does not accept, for example with a field it does not
  know. `check` does not notice this and can say "required" while skopeo refuses every fetch.
  Nothing is accepted in that case.

## Why `--enforce-container-sigpolicy` is not used

With that flag the origin becomes `ostree-image-signed`. bootc then refuses every fetch while the
policy's `default` is `insecureAcceptAnything` (`crates/ostree-ext/src/container/store.rs`
`check_sigverify`, lines 1062-1070: "containers-policy.json specifies a default of
`insecureAcceptAnything`; refusing usage"). That is Fedora's default, and Nizho keeps it so that
podman, distrobox and toolbox can pull other images. Using the flag today would stop every update.
It also adds no check: the same skopeo policy decides either way.

Using it later needs the default changed to `reject` plus an "accept" rule for every transport
podman uses. That was not tried. A computer whose `policy.json` was edited keeps its own file across
updates, would keep the old default, and would then be unable to update. So it must not be done
without a plan for those computers.

`scripts/test-update-trust.py` fails if a script, workflow or Rust source of ours passes that flag,
`--insecure-policy` or a policy override.

## What Nizho adds

`/usr/libexec/nizho-update-trust` reads the same files and says which rule applies.

    sudo /usr/libexec/nizho-update-trust check

Exit code 0: a signature is required and the three pieces are there. 1: an unsigned image would be
accepted. 3: a signature is required but a piece is missing, so updates are refused. 4: could not
tell. It reads only.

Run it with sudo. A root fetch uses root's own `~/.config/containers/policy.json` when there is
one, and a normal user may not look into root's home. Without sudo the answer is therefore "could
not tell" (exit 4), with that reason.

It judges the image this computer follows, as `nizho-bootc-status.service` publishes it in
`/run/nizho/bootc-status.json`. If that file is missing, from before the last start, more than 65
minutes old, or writable by anyone but root, it runs `bootc status` itself. If no image is named, the
answer is "could not tell": no other image is judged in its place. `check --image ADDRESS` judges one address. An address
without a tag is looked up as `:latest`, as skopeo does.

`nizho-update-trust.service` runs at every start:

- Once per `/etc` (stamp `/etc/nizho/update-trust-1.done`) it adds the rule when `policy.json` has
  no entry for `ghcr.io/nizho-os/nizho` and no wider rule asks for a signature or rejects the
  image. The old file is copied to `policy.json.before-nizho-<time>`. A missing key file or a
  missing `nizho.yaml` is put back from the copies in `/usr/share/nizho/containers/`. If the result
  does not read back as "signature required", the old file is put back.
- At a start it only adds what is missing. It does not replace a key file or a `nizho.yaml` that
  is there, whatever they hold, and it leaves a `policy.json` that is a link alone.
- It does not add the rule when that would make every update be refused: when
  `/etc/pki/containers/nizho.pub` holds a different key, when `nizho.yaml` is there but does not
  turn the lookup on, when another registries.d file names the repository with the lookup off, or
  when two registries.d files name the same address. In the last three cases nothing is written
  and it looks again at the next start.
- When a signature is not known to be required it writes `/run/nizho/update-trust-warning` and a
  journal line. That includes "could not tell". The Updates app shows the file when the
  rule or a piece it needs is missing, not when it could not be told.
- An error inside the tool is written to the journal; the unit still ends with exit code 0. No
  greenboot check names this unit.

The unit is ordered before `bootc-fetch-apply-updates.service`, so an automatic update that starts
at the same time waits for it. It runs without network, and the file system is read-only for it
except `/etc/containers`, `/etc/pki/containers`, `/etc/nizho`, `/run/nizho` and the old stamp's
folder `/var/lib/nizho`. If `/etc/pki/containers` was deleted, the unit cannot write the key and
adds no rule; `repair` by hand can. The unit's settings passed `systemd-analyze verify` on the
build computer (systemd 261, with the command line replaced by `/bin/true`, because the tool is not
installed there). The limits themselves have not run on a Nizho image yet.

New installs (the installer, the stick image, the ISO) and computers switched with `bootc switch`
get the rule from the image's own `/etc`. The service is for computers whose `policy.json` differs.

### What a signature does not say

A good signature says that the image was signed with Nizho's key and was not changed after that. It does not say that
the image is the newest one. An older signed version can be offered, and it is downloaded and used like any other.

That is how a bad update is taken back: `latest` is set to an older version, and computers get that one. The same way is
open to someone who controls the registry: they can offer an old signed version, with the faults it had. Nizho does
not stop that. When the version offered was built before the one in use, Updates, Settings and the journal say "An
older version is offered". The days come from the images; if one is missing, nothing is said.

A version you went back from by hand is not downloaded again by itself while it is the one on offer. Another version is,
also an older one. All of this was tested with stand-ins for bootc, not in a VM.

### Updates, going back a version, and where the stamp is

Each installed version has its own `/etc`. `/var` is one folder for all of them. This is how
ostree, which bootc uses here, documents it; the going-back case below was not run in a VM.

- Update: the new version's `/etc` is the new image's `/etc` plus the local changes of the `/etc`
  that is running (files changed, added or deleted there). An edited `policy.json`, the copy made
  before the change and the stamp are local changes, so they move to the new version together.
- A `policy.json` that differs from the shipped one, also when only this service changed it, stays
  as it is across updates. Rules a later Nizho version ships in that file do not arrive on such a
  computer.
- Going back (by hand or automatically): the older version starts with its own `/etc` as it was
  when that version last ran. What the service changed on the newer version is not in it: no rule,
  no stamp. If the older version has this service, it runs there once. If the older version is from
  before this service, nothing adds the rule there, and an unsigned image is accepted as before.
- Update again after going back: the new `/etc` is built from the older one, so it has no rule and
  no stamp. The service adds the rule at the first start of the new version.

This is why the stamp is in `/etc`. In `/var` it would still say "done" after going back and
updating again, while the policy file it described was left behind in another version's `/etc`.

Test images before 23 December 2026 kept the stamp in `/var/lib/nizho/update-trust-1.done`. When
that file is found and `/etc` has no stamp:

| In this `/etc` | What happens |
|---|---|
| A `policy.json.before-nizho-*` copy lies next to `policy.json` | The earlier run changed this `/etc`. The step is not done again, so a rule removed by hand after it stays out. The stamp is written to `/etc`. |
| No such copy | Treated as a computer without a stamp: the rule is added if it is missing. One case this gets wrong: the rule was there at the earlier run and was removed by hand afterwards. It is added once more then. |

In both cases the old file in `/var/lib/nizho` is deleted once the new stamp is written.

### If someone edited `/etc/containers/policy.json`

Local changes to `/etc` are kept across updates, so the edited file stays.

| The edit | What happens |
|---|---|
| The Nizho rule is still there | Nothing. |
| The Nizho rule is gone (for example the file was edited on ArkaOS before switching) | Added once, as above. Everything else in the file stays. |
| The rule was removed again after that one time | Left alone. The warning file and the journal say so at every start. |
| The rule was changed (other key, a second key, `insecureAcceptAnything`) | Left alone. `check` reports what applies. |
| The file is not valid JSON | Left alone; tried again at the next start. skopeo cannot fetch anything with such a file. `check` names the two commands below. |
| The file is a link | Left alone at a start. `repair` writes the file the link points to and keeps the link. |
| Root has `~/.config/containers/policy.json` | That file is used instead of `/etc`. It is never changed; `check` reports it. |

To start again from the policy file the running version shipped, when yours cannot be read. Entries
you added are then only in the copy. Not yet tried in a VM:

    sudo cp -a /etc/containers/policy.json /etc/containers/policy.json.broken
    sudo cp /usr/etc/containers/policy.json /etc/containers/policy.json

To put Nizho's rule, key and registry entry back by hand (each changed file is copied aside first):

    sudo /usr/libexec/nizho-update-trust repair

`repair` replaces a `nizho.yaml` that does not turn the lookup on; entries it held for other
addresses are then only in the copy. It stops without a change, and names the file, when another
registries.d file names the repository with the lookup off or when two files name the same address:
a second entry for one address would stop every registry fetch. It exits 0 only when it finished
and the image this computer follows then needs a signature. On a computer that follows another
image, for example `ghcr.io/nizho-os/nizho-nvidia`, it says what applies to that image and exits
with the check's code for it; the warning file there does not suggest `repair`.

## Commands for any computer (read-only)

These work without the tool, also on ArkaOS. Replace the repository on ArkaOS with
`ghcr.io/thulasiramk-2310/arka` and the key and file names with `arka.pub` and `arka.yaml`.

    # 1. Which image is followed
    sudo bootc status | grep -i -A2 image
    # 2. The rule for it, and the default
    python3 -c 'import json; p=json.load(open("/etc/containers/policy.json")); print("default:", p["default"]); print("rule:", p.get("transports",{}).get("docker",{}).get("ghcr.io/nizho-os/nizho"))'
    # 3. The key the rule names
    ls -l /etc/pki/containers/nizho.pub && sha256sum /etc/pki/containers/nizho.pub
    # 4. The signature lookup
    grep -rn -B2 use-sigstore-attachments /etc/containers/registries.d/
    # 5. No policy of root's own in the way (should say "No such file")
    sudo ls /root/.config/containers/policy.json

A signature is required when 2 shows a `sigstoreSigned` rule, 3 shows the key file, 4 shows `true`
under the repository, and 5 finds no file. The `default` line showing `insecureAcceptAnything` is
expected: it applies to other registries.

### ArkaOS

ArkaOS writes the same kind of rule for `ghcr.io/thulasiramk-2310/arka`. If step 2 shows that rule
and updates arrive, the key and the lookup are there too, because without them every update is
refused. Nothing needs repairing then.

If the rule is missing, this puts it back and keeps everything else (it needs
`/etc/pki/containers/arka.pub` and `/etc/containers/registries.d/arka.yaml`; check steps 3 and 4
first, because the rule without them stops updates):

    sudo cp -a /etc/containers/policy.json /etc/containers/policy.json.before-repair
    sudo python3 -c 'import json; f="/etc/containers/policy.json"; p=json.load(open(f)); p.setdefault("transports",{}).setdefault("docker",{})["ghcr.io/thulasiramk-2310/arka"]=[{"type":"sigstoreSigned","keyPath":"/etc/pki/containers/arka.pub","signedIdentity":{"type":"matchRepository"}}]; open(f+".new","w").write(json.dumps(p,indent=4)+"\n")' && sudo mv /etc/containers/policy.json.new /etc/containers/policy.json
    sudo bootc upgrade --check

The last line should name the image or say there is no update. A signature error there means the
key or the registry entry is wrong; put the copy back with
`sudo mv /etc/containers/policy.json.before-repair /etc/containers/policy.json`.
This command was not run on an ArkaOS computer.

## VM check list

Needs a local registry the VM can reach and a throwaway cosign key pair. Never use the release key.
Point a test rule, key and registries.d entry at the local repository first (same form as Nizho's).

| # | Step | Expected |
|---|---|---|
| 1 | Fresh install; `nizho-update-trust check`; `echo $?` | "sigstoreSigned", exit 0 |
| 2 | `grep container-image-reference /ostree/deploy/default/deploy/*.origin` | `ostree-unverified-registry:` (so 3-5 test that form) |
| 3 | Push an unsigned image; `bootc switch` to it | Refused: "A signature was required, but no signature exists". `bootc status` unchanged |
| 4 | Sign an image with a second throwaway key; `bootc switch` | Refused: signature does not match. Nothing staged |
| 5 | Sign with the key the rule names; `bootc switch`; restart | Accepted and booted |
| 6 | Same three images through `bootc upgrade` on a tag that moves | Same three results |
| 7 | Add a package (`nizho-dev system-add`), then 3-5 through `nizho-upgrade` | Same three results through rpm-ostree |
| 8 | Remove the rule from `policy.json`, delete the stamp `/etc/nizho/update-trust-1.done`, restart | Rule back; `.before-nizho-*` copy holds the edited file; journal line from nizho-update-trust |
| 9 | Remove the rule again (stamp present), restart | Rule stays out; `/run/nizho/update-trust-warning` exists; `check` exits 1 |
| 10 | Delete `/etc/pki/containers/nizho.pub`; `check`; `bootc upgrade --check` | Exit 3; the upgrade check is refused |
| 11 | `sudo nizho-update-trust repair`; `bootc upgrade --check` | Key back; exit 0; the check works |
| 12 | `podman pull` of an image from another registry, as a user and as root, before and after 8 and 11 | Works each time |
| 13 | Stick image and ISO install: step 1 after first start | Exit 0 |
| 14 | `systemctl status nizho-update-trust`; `systemd-analyze security nizho-update-trust`; step 8 again under the unit's limits | Unit ends with success, no "Read-only file system" in its journal; rule, stamp and copy written |
| 15 | `ls -Z` and `restorecon -nv` on `policy.json`, `nizho.pub`, `nizho.yaml`, the stamp | Labels as `restorecon` wants them |
| 16 | After 8: go back a version (`bootc rollback`, restart), update again, restart, `check` | Rule and stamp absent after going back; both there after the update; exit 0 |
| 17 | `check` without sudo; `check` with sudo after `rm /run/nizho/bootc-status.json`; restart with `nizho-bootc-status.service` masked | Exit 4 without sudo. With sudo and after the restart `bootc status` is asked: exit 0, no warning file |
| 18 | Edit `nizho.yaml` (lookup `false`, plus an entry for another registry), remove the rule and the stamp, restart | `nizho.yaml` unchanged, no new `.before-nizho-*` file, exit 1, warning file |
| 19 | A second registries.d file that names the repository; `check`; `repair`; `podman pull` of another image after removing that file | `check` exit 3 naming both files (skopeo 1.22.4 refuses the pull while both are there); `repair` changes nothing; the pull works afterwards |
| 20 | Write `{ not json` to `policy.json`; restart; the two `cp` commands; `bootc upgrade --check` | Warning file with the commands; the check works after them |
| 21 | Old stamp only in `/var/lib/nizho`, rule removed, with and without a `.before-nizho-*` copy; restart | As in the table above; old stamp gone |

Run on 2026-12-22 on `candidate-d923fc4` (before this change): steps 4 and 5 by `bootc switch`,
with an origin without a signature field. A wrong key was refused ("cryptographic signature
verification failed") and the right key was accepted. Steps 1-3 and 6-21 were not run.
