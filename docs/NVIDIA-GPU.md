# Nizho for NVIDIA graphics

NVIDIA is a trademark of NVIDIA Corporation. Nizho is not affiliated with or endorsed by NVIDIA.

**Status: not published. An earlier test build ran on one laptop with an NVIDIA card on 27 December
2026 (driver 620.85.02, HP Victus 15, Secure Boot off): the desktop, a 3D test and video worked.
Sleep and the screen after waking were repaired there by hand; this version of the repairs has not
run on a laptop yet.** The scripts have offline tests. Change
this paragraph only when the step it names has happened.

## Two images

| Image | What is in it |
|---|---|
| `ghcr.io/nizho-os/nizho` | The default. NVIDIA cards use the open nouveau driver. No RPM Fusion packages, no RPM Fusion repository switched on, and no NVIDIA driver; the build fails if one gets in. |
| `ghcr.io/nizho-os/nizho-nvidia` | Built from one exact build of the default image, plus NVIDIA's driver. Not published yet. |

The NVIDIA image adds:

- NVIDIA's open kernel module, built by RPM Fusion's akmod for the image's kernel and signed with
  Nizho's module key.
- NVIDIA's closed driver libraries (packaged by RPM Fusion, a third party), including the 32-bit
  ones games need, and the driver part of CUDA (`libcuda`, `nvidia-smi`). The CUDA toolkit is not
  included. Nizho cannot inspect the closed code.
- NVIDIA's container toolkit, so containers can use the card.

## Licences

- NVIDIA's driver is under NVIDIA's licence: <https://www.nvidia.com/en-us/drivers/nvidia-license/>.
  The licence file that comes with the driver is in the image at
  `/usr/share/licenses/nizho-nvidia/LICENSE`. Using the driver is subject to it. Among its terms: the GeForce driver is licensed for use only on GeForce or
  Titan hardware you own, and is not licensed for datacenter deployment.
- The kernel module is built from NVIDIA's open source (MIT/GPLv2). Its notice is in the image at
  `/usr/share/licenses/nizho-nvidia/open-kernel-modules-COPYING`.
- This is a description, not legal advice.

The open module drives cards from the Turing generation (GTX 16, RTX 20) and later. Cards older
than GTX 16 or RTX 20 do not work with this driver; keep those on the default image. `nizho gpu
on` refuses when every NVIDIA card in the computer is older than that (by its PCI id), and
changes nothing.

## Switching

It needs Secure Boot on. With Secure Boot off the computer does not load Nizho's module key, and
this image keeps the kernel's lockdown setting, so the driver does not load. `nizho gpu on` then
changes nothing and asks you to turn Secure Boot on in the firmware settings first.

```sh
nizho gpu status        # what this computer has now
sudo nizho gpu on       # explains, asks, enrols the key, switches
sudo nizho gpu off      # back to the default image
```

`gpu on` asks you to choose a one-time password. At the next start a blue screen (MOK management)
appears: choose Enroll MOK, Continue, Yes, type the password, then Reboot. Enrolling the key makes
this computer accept kernel modules signed with it, and a module has full control of the computer.
The key stays until you remove it. `gpu off` offers to remove it. Nizho cannot withdraw the key
from your computer if its private half were ever leaked; you would have to remove it yourself.

`gpu off` downloads the default image again. Without internet, `sudo bootc rollback` and a restart
go back to the version from before the switch, while that version is still on the computer.

Before it asks for anything, `gpu on` checks that the NVIDIA image can be downloaded and that its
kernel module was signed with the key this computer would enrol. If not, it says so and changes
nothing. While the image is not published, that is the answer.

If `gpu on` is stopped (Ctrl-C, or the terminal is closed) or the download fails, it cancels the
key request it made and says so. If the power goes or the program is killed outright, the request
can stay. Choose Continue boot on the blue screen. It cannot cancel one request among several:
when another program's key request was already waiting, both stay, and it tells you how to cancel
them yourself.

`gpu on` does not switch while packages added with `rpm-ostree install` (or `nizho-dev
system-add`) are on the system.

## If the driver does not load

After an update or a switch, the computer checks at start that the NVIDIA driver has the card. If
it does not, and going back can help, the computer is set to restart up to 3 times and then go
back to the previous version (not tested with this driver yet). Going back can help when the
previous version is the default image, or when it is an NVIDIA image on which the driver worked.

In every other case the start is not counted as failed, the computer keeps the new version, and
the reason is in `nizho gpu status` and `/var/lib/nizho/nvidia-check.txt`:

- a fresh install or USB stick, where there is no previous version;
- Secure Boot off, or the key not enrolled, when the previous version is the NVIDIA image too;
- a card the driver never ran on this computer, for example one older than the Turing generation;
- a card given to a virtual machine (bound to `vfio-pci` or `pci-stub`), which is not treated as
  a problem at all.

Secure Boot and the key matter because Nizho's kernel option `lockdown=integrity` refuses a module
whose key it does not know, and the kernel reads an enrolled key only while Secure Boot is on.
Without that option, on a test computer with Secure Boot off, the module should load with no key
enrolled; this has not been tried yet. That computer then also accepts any other kernel module that
root loads. Nizho does not offer this to users; `nizho gpu on` keeps refusing while Secure Boot is
off.

In those cases, when the card is left with no driver at all, the start check asks for the open
nouveau driver to be loaded for that start, because this image keeps nouveau from loading by
itself. It does so only when another graphics card runs the screen. This has not been tried on a
computer.

## Power and sleep

The card is set to power down when nothing uses it, and NVIDIA's suspend services are enabled.
Whether it does so, and how much power it draws, has not been measured on any laptop. Hibernation
is not set up.

During sleep NVIDIA's driver keeps a copy of the graphics memory that is in use. It can hold
what was on your screen, also from private windows. On this image the copy stays in the
computer's memory and is not written to the disk, unless you add swap space on a disk. Sleep
needs free memory of about the size of that copy; with less, the computer stays awake.

After waking, this driver can leave the screens switched off. Nizho switches them on again a few
seconds later when the lid is open. Seen on one laptop, where a trial script with the same rules
repaired it. The built-in version has not run on a laptop yet.

## Containers

- `nizho-dev`: a developer container made while the driver is loaded gets the card. For an older
  one, `nizho-dev setup --gpu` makes it again. Files in your home folder stay; languages, VS Code
  and packages added with `nizho-dev` are installed again; other changes inside it are lost.
- distrobox: `distrobox create --nvidia`.
- podman: `podman run --device nvidia.com/gpu=all --security-opt label=disable IMAGE nvidia-smi`.
  The `label=disable` option turns SELinux separation off for that container.
- toolbox is not supported.

## Flatpak apps

Flatpak apps use their own copy of NVIDIA's libraries from Flathub, in the driver's version. A
background task installs it into your account after login when you have Flatpak apps, and waits
on a metered connection. It is several hundred MB.

## For maintainers

- The driver version is pinned in `Containerfile.nvidia` (`NVIDIA_EVR`). RPM Fusion keeps only the
  newest version in its updates repository, so the build fails once it moves on, until the pin is
  raised.
- A new kernel can stop the module from building. The default image is not affected, and the NVIDIA
  image stays on its last good build.
- Module keys: [keys/README.md](../keys/README.md). There are two. The release key signs builds
  from `main` and is the one people enrol; its private half goes only into the secret
  `MODSIGN_KEY` of the environment `nvidia-release`. The test key signs builds from `test/**`;
  its private half goes only into `MODSIGN_KEY` of `nvidia-candidate`. Each must be set up with a
  required reviewer and without administrator bypass. The workflow stops when a key is in the
  wrong environment, and a release build fails if it is signed with, or contains, the test
  certificate.
- Never put a `MODSIGN_KEY` into the `candidate` or `release` environments or a repository secret.
  Neither has a reviewer. A key in `candidate`, or in a repository secret, could be read by anyone
  who can push a `test/` branch.
- What the reviewer step does not stop: a person who can both push and approve, or a stolen token
  that can do both. With one maintainer that is the same person. On `main` the build also trusts
  the default image built from `main`. Read the whole commit before approving, including
  `Containerfile`.
- On `main` the workflow is started by hand, and it builds only while the repository variable
  `NVIDIA_PUBLISH` is `yes`. Every build waits for an approval in the Actions page; a request that
  nobody answers ends after 30 days.
- No run moves `latest` of this image, so `nizho gpu on` without `--tag` finds no image yet. For the
  default image `latest` moves only after a start test and the rules in `RELEASE-GATE.md`. The same
  has to exist for this image before it is published.
- A build is refused before any key is used when its commit is not on `main` (release) or on the
  test branch it was started for.
- A build is refused when its base image was not built from the same commit, and on `main` when
  the commit is older than the one `latest` was built from.
- A test build says that it is one: in `nizho gpu status`, in
  `/usr/share/nizho-nvidia/build-info.json` and in the image's description. To try one on a test
  computer: `sudo nizho gpu on --tag candidate-<7> --test-key FILE`, with `FILE` a copy of
  `keys/nizho-kmod-test.der`. The test computer must also be set up to accept the test image
  signature. Remove the test key afterwards (`sudo nizho gpu off` offers to).
- One-time setup, in this order:
  1. Make both key pairs (keys/README.md) and commit `keys/nizho-kmod.der` and
     `keys/nizho-kmod-test.der`.
  2. In the repository settings, create the environment `nvidia-candidate`: required reviewer
     yourself, "Prevent self-review" off if you are the only reviewer, "Allow administrators to
     bypass configured protection rules" off, deployment branches `test/**` only. Create
     `nvidia-release` the same way with deployment branch `main` only.
  3. Confirm both before any secret is set. This must print `1` and then `false` (one reviewer
     rule, administrators cannot bypass), for `nvidia-release` and again for `nvidia-candidate`:
     `gh api repos/nizho-os/nizho/environments/nvidia-release --jq '([.protection_rules[] | select(.type=="required_reviewers")] | length), .can_admins_bypass'`
     Check the branch rule too: `gh api repos/nizho-os/nizho/environments/nvidia-release/deployment-branch-policies --jq '.branch_policies[].name'`
     must print only `main`, and for `nvidia-candidate` only `test/**`.
  4. Add the secrets. `nvidia-candidate`: `MODSIGN_KEY` = the test module key, `SIGNING_SECRET`
     and `SIGNING_PASSWORD` = the test image key. `nvidia-release`, only when `main` needs it:
     `MODSIGN_KEY` = the release module key, `SIGNING_SECRET` and `SIGNING_PASSWORD` = the
     production image key. GitHub does not show stored secrets again, so the image keys come
     from your own copies, not from the `candidate` and `release` environments.
  5. Create the package `ghcr.io/nizho-os/nizho-nvidia` by hand, as private (push a placeholder
     with your own login). In its settings give this repository's Actions write access, and
     turn "Inherit access from source repository" off.
  6. Check that it is private. Leave `NVIDIA_CANDIDATE` unset for the first NVIDIA build, so it
     is built and checked but not pushed. Then set the repository variable `NVIDIA_CANDIDATE` to
     `yes`.
- The workflow refuses to push to a package that is missing, public, or whose visibility it cannot
  tell, and checks again after the push and after signing. A public package cannot be made private
  again. The image carries an empty `org.opencontainers.image.source` label while it is private, so
  that the registry has no repository to link it to; put the label back when it is published.
- Candidates are pushed only while the repository variable `NVIDIA_CANDIDATE` is `yes`, releases
  only while `NVIDIA_PUBLISH` is `yes`. Test-branch images are signed with the test image key,
  which installed computers refuse, and their module with the test module key, which
  `nizho gpu on` enrols only when it is run with `--test-key`.
- The First apps window of this image shows VLC with the plain app sign, not its logo
  (`nvidia/plain-first-apps.py`), until VideoLAN has answered whether the logo may be in an image
  that also holds NVIDIA's closed driver.
- Making the package public is a separate decision (licences, hardware test), and needs the
  private-only check in `nvidia/ci/require-private.sh` changed on purpose.
