# Update signatures: what is checked, and how to see it

Status on 2026-12-22. Read from source and tested in a VM as noted below. Not tested on a real
computer.

## Short answer

A Nizho computer refuses a system image from `ghcr.io/nizho-os/nizho` that is not signed with the
Nizho key. This holds although `bootc status` shows no signature line and the origin file says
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

Three pieces must be present, and each fails closed:

| Piece | If it is missing |
|---|---|
| The rule in `policy.json` | The default applies: an unsigned image is accepted. |
| The key `/etc/pki/containers/nizho.pub` | The key cannot be loaded; every update is refused. |
| `use-sigstore-attachments: true` in `/etc/containers/registries.d/nizho.yaml` | skopeo does not look for the signature (`docker/docker_image_src.go` line 928), finds none, and every update is refused. |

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

    /usr/libexec/nizho-update-trust check

Exit code 0: a signature is required and the three pieces are there. 1: an unsigned image would be
accepted. 3: a signature is required but a piece is missing, so updates are refused. 4: could not
tell. It reads only; any user can run it.

`nizho-update-trust.service` runs at every start:

- Once per computer (stamp `/var/lib/nizho/update-trust-1.done`) it adds the rule when
  `policy.json` has no entry for `ghcr.io/nizho-os/nizho` and no wider rule decides. The old file
  is copied to `policy.json.before-nizho-<time>`. A missing key or registry entry is put back from
  the copies in `/usr/share/nizho/containers/`. If the result does not read back as "signature
  required", the old file is put back.
- It does not add the rule when that would make every update be refused: when
  `/etc/pki/containers/nizho.pub` holds a different key, or another registries.d file turns the
  lookup off.
- When a signature is not required it writes `/run/nizho/update-trust-warning` and a journal
  line. The Updates app does not show that file yet.

New installs (the installer, the stick image, the ISO) and computers switched with `bootc switch`
get the rule from the image's own `/etc`. The service is for computers whose `policy.json` differs.

### If someone edited `/etc/containers/policy.json`

Local changes to `/etc` are kept across updates, so the edited file stays.

| The edit | What happens |
|---|---|
| The Nizho rule is still there | Nothing. |
| The Nizho rule is gone (for example the file was edited on ArkaOS before switching) | Added once, as above. Everything else in the file stays. |
| The rule was removed again after that one time | Left alone. The warning file and the journal say so at every start. |
| The rule was changed (other key, a second key, `insecureAcceptAnything`) | Left alone. `check` reports what applies. |
| The file is not valid JSON | Left alone; tried again at the next start. skopeo cannot fetch anything with such a file. |
| Root has `~/.config/containers/policy.json` | That file is used instead of `/etc`. It is never changed; `check` reports it. |

To put Nizho's rule, key and registry entry back by hand (each changed file is copied aside first):

    sudo /usr/libexec/nizho-update-trust repair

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
| 8 | Remove the rule from `policy.json`, delete the stamp, restart | Rule back; `.before-nizho-*` copy holds the edited file; journal line from nizho-update-trust |
| 9 | Remove the rule again (stamp present), restart | Rule stays out; `/run/nizho/update-trust-warning` exists; `check` exits 1 |
| 10 | Delete `/etc/pki/containers/nizho.pub`; `check`; `bootc upgrade --check` | Exit 3; the upgrade check is refused |
| 11 | `sudo nizho-update-trust repair`; `bootc upgrade --check` | Key back; exit 0; the check works |
| 12 | `podman pull` of an image from another registry, as a user and as root, before and after 8 and 11 | Works each time |
| 13 | Stick image and ISO install: step 1 after first start | Exit 0 |

Run on 2026-12-22 on `candidate-d923fc4` (before this change): steps 4 and 5 by `bootc switch`,
with an origin without a signature field. A wrong key was refused ("cryptographic signature
verification failed") and the right key was accepted. Steps 1-3 and 6-13 were not run.
