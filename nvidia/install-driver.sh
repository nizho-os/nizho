#!/bin/bash
# Containerfile.nvidia, final stage: NVIDIA's driver from RPM Fusion, at the pinned version, then
# RPM Fusion is removed again. Needs NVIDIA_EVR, RPMFUSION_FREE_FPR, RPMFUSION_NONFREE_FPR, the
# module RPM built in the kmod stage in /tmp/kmod-rpms, and rpmfusion-trust.sh next to this file.
# The driver is NVIDIA's closed code, packaged by RPM Fusion, a third party.
set -euo pipefail
: "${NVIDIA_EVR:?}" "${RPMFUSION_FREE_FPR:?}" "${RPMFUSION_NONFREE_FPR:?}"

before=$(printf '%s\n' /etc/yum.repos.d/*.repo)
dnf install -y -q --setopt=install_weak_deps=False gnupg2 cpio
bash "$(dirname "${BASH_SOURCE[0]}")/rpmfusion-trust.sh" "$RPMFUSION_FREE_FPR" "$RPMFUSION_NONFREE_FPR"

# The module RPM is our own build and not signed, so local files are not signature-checked in
# this one command. Packages from the repositories are still checked (gpgcheck=1 in their files).
# It goes in the same transaction as the driver: each requires the other.
# -libs.i686 is for 32-bit games (Steam, Proton); -cuda brings libcuda and nvidia-smi, not the
# CUDA toolkit. switcheroo-control is Fedora's own and lets the desktop offer "run on the other GPU".
dnf install -y -q --setopt=install_weak_deps=False --setopt=localpkg_gpgcheck=0 \
    /tmp/kmod-rpms/kmod-nvidia-*.rpm \
    "xorg-x11-drv-nvidia-$NVIDIA_EVR" \
    "xorg-x11-drv-nvidia-libs-$NVIDIA_EVR.x86_64" \
    "xorg-x11-drv-nvidia-libs-$NVIDIA_EVR.i686" \
    "xorg-x11-drv-nvidia-cuda-$NVIDIA_EVR" \
    "xorg-x11-drv-nvidia-power-$NVIDIA_EVR" \
    switcheroo-control

# NVIDIA's licence has to reach everyone who gets the driver.
mkdir -p /usr/share/licenses/nizho-nvidia
cp /usr/share/licenses/xorg-x11-drv-nvidia/LICENSE /usr/share/licenses/nizho-nvidia/LICENSE

# Remove RPM Fusion again: release packages, the repo files they added, and the imported keys.
# The installed packages stay; the image no longer lists or trusts the repository.
rpm -e rpmfusion-nonfree-release rpmfusion-free-release
for f in /etc/yum.repos.d/*.repo; do
    grep -qxF "$f" <<<"$before" || rm -f "$f"
done
rm -f /etc/pki/rpm-gpg/RPM-GPG-KEY-rpmfusion*
for k in $(rpm -qa 'gpg-pubkey*' --qf '%{NAME}-%{VERSION}-%{RELEASE}\t%{SUMMARY}\n' |
           awk -F'\t' 'tolower($2) ~ /rpm ?fusion/ { print $1 }'); do
    rpm -e "$k"
done
dnf clean all -q
