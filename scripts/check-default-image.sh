#!/bin/bash
# Build step of the DEFAULT image (Containerfile), near the end: the default image must hold no
# RPM Fusion package or key, no RPM Fusion repository that is switched on, and no NVIDIA driver
# package. Fedora's own nvidia-gpu-firmware
# (used by the open driver) is expected and allowed.
# fedora-workstation-repositories (a KDE dependency) ships rpmfusion-nonfree-*.repo files that
# are switched off; only a repository that is on counts.
set -euo pipefail

# Read each list into a variable first: a failing command must fail the build, not look clean.
repos=$(dnf -q repo list --enabled)
keys=$(rpm -qa 'gpg-pubkey*' --qf '%{SUMMARY}\n')
packages=$(rpm -qa --qf '%{NAME}\n')

bad=0
if grep -qi 'rpmfusion' <<<"$repos"; then
    echo "default image: an RPM Fusion repository is on" >&2; bad=1
fi
if grep -qiE 'rpm ?fusion|nvidia' <<<"$keys"; then
    echo "default image: an RPM Fusion or NVIDIA signing key is imported" >&2; bad=1
fi
found=$(grep -E '^(kmod-nvidia|akmod-nvidia|nvidia-kmod|xorg-x11-drv-nvidia|rpmfusion-|nvidia-(container|driver|modprobe|persistenced|settings)|libnvidia-|cuda)' <<<"$packages" || true)
if [ -n "$found" ]; then
    echo "default image: NVIDIA or RPM Fusion packages are installed: ${found//$'\n'/ }" >&2; bad=1
fi
[ "$bad" = 0 ] || exit 1
echo "default image: no RPM Fusion packages, no RPM Fusion repository switched on, and no NVIDIA driver"
