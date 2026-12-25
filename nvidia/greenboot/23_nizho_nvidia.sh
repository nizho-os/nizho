#!/bin/bash
# Required greenboot check of the NVIDIA image (nizho-nvidia): if the computer has an NVIDIA
# graphics card, NVIDIA's driver took it over. Computers without one always pass.
#
# Exit 1 makes greenboot restart the computer and, after 3 starts, go back to the previous
# version. That is only worth it when the previous version is better off, so a start counts as
# failed only when ALL of this holds:
#   - an update is on trial (GRUB holds greenboot_next_deployment_id) and it is what started;
#   - the previous version can be read from `bootc status`;
#   - the previous version is not the NVIDIA image (the open driver ran the card there), or
#     it is the NVIDIA image, the driver worked on it (WORKED below), and the reason is not one
#     that follows the computer to every version: Secure Boot off, or the key not enrolled.
# In every other case, for example a fresh USB stick, an older card the driver does not support,
# or any doubt, the reason is written down and the check passes: restarting three times and going
# back would end in the same state and would keep the computer from ever taking an update.
# A card bound to vfio-pci or pci-stub was given to a virtual machine on purpose and is not a
# failure.
#
# When the start is not counted as failed and the card has no driver at all, the open nouveau
# driver is asked for (keep_card_driven): this image keeps nouveau from loading by itself at
# start, and a card with no driver is never put to sleep by the kernel. Only when another
# graphics card runs the screen: loading nouveau takes the screen away from the kernel's simple
# display driver, and the desktop ends when its main graphics device goes. The load runs as a
# unit of its own, so a load that hangs cannot hold this check. Not tried on hardware.
#
# The result goes to stdout (journal) and to NIZHO_NVIDIA_RESULT for `nizho gpu status`.
# Test overrides: NIZHO_NVIDIA_SYSFS, NIZHO_NVIDIA_RESULT, NIZHO_NVIDIA_CERT, NIZHO_NVIDIA_IMAGE_CERT,
# NIZHO_NVIDIA_WORKED;
# sleep, mokutil, grub2-editenv, bootc, python3 and systemd-run are found on PATH. The time budget is counted
# in sleeps, so tests need no clock. greenboot runs this with "bash -C" and reads only the exit
# status.
set -u
LIMIT=120
STEP=2
SYSFS=${NIZHO_NVIDIA_SYSFS:-/sys}
RESULT=${NIZHO_NVIDIA_RESULT:-/var/lib/nizho/nvidia-check.txt}
# The certificate of the key that signed THIS image's modules (the release one, or the test one
# in a test build). The default image's copy is only the fallback.
IMAGE_CERT=${NIZHO_NVIDIA_IMAGE_CERT:-/usr/share/nizho-nvidia/module-cert.der}
CERT=${NIZHO_NVIDIA_CERT:-$IMAGE_CERT}
[ -s "$CERT" ] || CERT=/usr/share/nizho/keys/nizho-kmod.der
# Holds the image digest of the last version on which the nvidia driver had the card.
WORKED=${NIZHO_NVIDIA_WORKED:-/var/lib/nizho/nvidia-worked}
NVIDIA_IMAGE=ghcr.io/nizho-os/nizho-nvidia

write_result() {
    mkdir -p "$(dirname "$RESULT")" 2>/dev/null
    # ">|": greenboot runs checks with "bash -C", where ">" refuses to replace an existing file.
    printf '%s\n' "$1" >| "$RESULT" 2>/dev/null
    echo "nizho-nvidia: $1"
}

# Called only when this start stays: load nouveau if an NVIDIA card is still without any driver.
# The kernel option modprobe.blacklist only stops automatic loading, not a load by name.
keep_card_driven() {
    local d bare=0 shows=0 other=0
    for d in "${devs[@]}"; do
        [ "$(driver_of "$d")" = none ] || continue
        bare=1
        # boot_vga 1: the firmware started the screen on this card.
        [ "$(cat "$d/boot_vga" 2>/dev/null)" != 1 ] || shows=1
    done
    [ "$bare" = 1 ] || return 0
    # Another graphics card (any vendor) that has a driver must be there to run the screen.
    for d in "$SYSFS"/bus/pci/devices/*; do
        case "$(cat "$d/class" 2>/dev/null)" in 0x03*) ;; *) continue ;; esac
        [ "$(cat "$d/vendor" 2>/dev/null)" != 0x10de ] || continue
        [ "$(driver_of "$d")" = none ] || other=1
    done
    if [ "$shows" = 1 ] || [ "$other" = 0 ]; then
        echo "nizho-nvidia: the NVIDIA card has no driver and runs the screen, so the open nouveau driver was not loaded (the desktop would end)"
        return 0
    fi
    # --no-block: do not wait for it. A load stuck in the kernel stays in its own unit.
    if systemd-run --no-block --collect --quiet --unit=nizho-nvidia-nouveau modprobe nouveau 2>/dev/null; then
        echo "nizho-nvidia: asked for the open nouveau driver, so that the card is not left without a driver (unit nizho-nvidia-nouveau)"
    else
        echo "nizho-nvidia: could not ask for the open nouveau driver; the card has no driver"
    fi
}

# NVIDIA display devices: PCI vendor 0x10de and class 0x03xxxx (display controller).
devs=()
for d in "$SYSFS"/bus/pci/devices/*; do
    if [ ! -r "$d/vendor" ] || [ ! -r "$d/class" ]; then continue; fi
    [ "$(cat "$d/vendor")" = 0x10de ] || continue
    case "$(cat "$d/class")" in 0x03*) devs+=("$d") ;; esac
done

if [ "${#devs[@]}" -eq 0 ]; then
    write_result "ok: no NVIDIA graphics card in this computer, nothing to check"
    exit 0
fi

driver_of() {
    if [ -L "$1/driver" ]; then basename "$(readlink "$1/driver")"; else echo none; fi
}

# Secure Boot as the kernel sees it: off in the firmware, or switched off in shim
# ("validation is disabled"), both mean the enrolled key is not loaded.
secure_boot() {
    local out
    out=$(mokutil --sb-state 2>&1)
    case "$out" in
        *"SecureBoot disabled"* | *"validation is disabled"*) echo off ;;
        *"SecureBoot enabled"*) echo on ;;
        *) echo unknown ;;
    esac
}

# By mokutil's words, not its exit status: the status differs between versions.
key_state() {
    case "$(mokutil --test-key "$CERT" 2>&1)" in
        *"is already enrolled"* | *"is already in db"*) echo enrolled ;;
        *"enrollment request"*) echo waiting ;;
        *"is not enrolled"*) echo missing ;;
        *) echo unknown ;;
    esac
}

# "BOOTED ROLLBACK KIND": the image digests of the running and the previous version ("-" when
# there is none) and what the previous version is: nvidia, other, none. Empty when bootc or
# python3 gives no answer.
versions() {
    bootc status --json 2>/dev/null | NVIDIA_IMAGE=$NVIDIA_IMAGE python3 -I -c '
import json, os, sys
s = json.load(sys.stdin)["status"]
def image(slot):
    return (s.get(slot) or {}).get("image") or {}
def name(slot):
    n = (image(slot).get("image") or {}).get("image") or ""
    n = n.split("@")[0]
    last = n.rsplit("/", 1)[-1]
    return n[:len(n) - len(last)] + last.split(":")[0]
kind = "none"
if s.get("rollback"):
    kind = "nvidia" if name("rollback") == os.environ["NVIDIA_IMAGE"] else "other"
print(image("booted").get("imageDigest") or "-", image("rollback").get("imageDigest") or "-", kind)
' 2>/dev/null
}

# Secure Boot and the key only matter while the kernel is locked down (the image's option
# lockdown=integrity, or Secure Boot itself). Without that the kernel loads the module whatever
# key signed it, so a slow driver is waited for and neither of the two is given as the reason.
# No answer counts as locked.
locked() {
    ! grep -q '\[none\]' "$SYSFS/kernel/security/lockdown" 2>/dev/null
}

sb=$(secure_boot)
key=$(key_state)
if ! locked; then sb=irrelevant key=irrelevant; fi

waited=0
while :; do
    all_fine=1
    running=0
    nouveau=0
    for d in "${devs[@]}"; do
        drv=$(driver_of "$d")
        case "$drv" in
            nvidia) running=1 ;;
            vfio-pci | pci-stub) ;;
            nouveau) all_fine=0; nouveau=1 ;;
            *) all_fine=0 ;;
        esac
    done
    if [ "$all_fine" = 1 ] && [ "$running" = 1 ]; then
        # Remember the version, so that a later update that breaks the driver can be told from
        # a computer on which it never ran.
        read -r booted _ < <(versions)
        if [ -n "${booted:-}" ] && [ "$booted" != - ] && [ "$(cat "$WORKED" 2>/dev/null)" != "$booted" ]; then
            mkdir -p "$(dirname "$WORKED")" 2>/dev/null
            printf '%s\n' "$booted" >| "$WORKED" 2>/dev/null
        fi
        write_result "ok: the nvidia driver is running the NVIDIA graphics card"
        exit 0
    fi
    if [ "$all_fine" = 1 ]; then
        write_result "ok: the NVIDIA graphics card is reserved for a virtual machine (vfio-pci or pci-stub), so the nvidia driver is not expected to have it"
        exit 0
    fi
    # Waiting cannot help: nouveau has the card, or the kernel will refuse the module.
    [ "$nouveau" = 0 ] || break
    [ "$sb" != off ] || break
    case "$key" in missing | waiting) break ;; esac
    [ "$waited" -ge "$LIMIT" ] && break
    sleep "$STEP"
    waited=$((waited + STEP))
done

if [ "$sb" = off ]; then
    reason="Secure Boot is off: the NVIDIA driver cannot load. Turn Secure Boot on in the firmware settings."
elif [ "$key" = missing ] || [ "$key" = waiting ]; then
    reason="The Nizho module key is not enrolled on this computer, so the kernel refuses the NVIDIA module. Run: sudo nizho gpu on, then finish the blue screen at the next start."
elif [ "$nouveau" = 1 ]; then
    reason="The open nouveau driver has the NVIDIA graphics card, not the nvidia driver."
else
    reason="The nvidia driver did not take over the NVIDIA graphics card. See: journalctl -k | grep -iE 'nvidia|lockdown'"
fi

# Lockdown refuses modules whose key the kernel does not trust; say it for the journal.
if grep -q '\[integrity\]\|\[confidentiality\]' "$SYSFS/kernel/security/lockdown" 2>/dev/null; then
    reason="$reason (kernel lockdown is on)"
fi

# Would going back to the previous version help? Only then is the start counted as failed.
id=$(grub2-editenv list 2>/dev/null | sed -n 's/^greenboot_next_deployment_id=//p')
if [ -z "$id" ]; then
    write_result "FAIL: $reason No update is on trial, so there is nothing to go back to and the start is not counted as failed."
    keep_card_driven
    exit 0
fi
booted=
previous=
kind=
read -r booted previous kind < <(versions)
persistent=0
if [ "$sb" = off ] || [ "$key" = missing ] || [ "$key" = waiting ]; then persistent=1; fi
if [ -z "$kind" ]; then
    why="The previous version could not be read"
elif [ "$booted" != "$id" ]; then
    why="This start is not the update on trial"
elif [ "$kind" = none ]; then
    why="There is no previous version"
elif [ "$kind" = other ]; then
    write_result "FAIL: $reason The previous version is not the NVIDIA image, so this start is counted as failed."
    exit 1
elif [ "$persistent" = 1 ]; then
    why="The previous version is the NVIDIA image too and would be stopped by the same thing"
elif [ "$previous" != - ] && [ "$(cat "$WORKED" 2>/dev/null)" = "$previous" ]; then
    write_result "FAIL: $reason The driver worked on the previous version, so this start is counted as failed."
    exit 1
else
    why="The driver is not known to have worked on the previous version either"
fi
write_result "FAIL: $reason $why, so going back would not help and the start is not counted as failed."
keep_card_driven
exit 0
