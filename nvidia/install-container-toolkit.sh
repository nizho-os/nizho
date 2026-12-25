#!/bin/bash
# Containerfile.nvidia, final stage: NVIDIA's container toolkit (the "base" package: nvidia-ctk,
# which writes the CDI file podman reads, and its systemd units) from NVIDIA's own repository.
# The signing key is compared with the pinned fingerprint before anything is trusted; repository
# and key are removed afterwards. Needs TOOLKIT_VERSION and NVIDIA_TOOLKIT_FPR.
set -euo pipefail
: "${TOOLKIT_VERSION:?}" "${NVIDIA_TOOLKIT_FPR:?}"
base=https://nvidia.github.io/libnvidia-container
work=$(mktemp -d)
mkdir -m 700 "$work/gpg"
curl -fsSL --retry 3 -o "$work/key" "$base/gpgkey"
got=$(GNUPGHOME=$work/gpg gpg --show-keys --with-colons "$work/key" |
      awk -F: '$1 == "pub" { want = 1 } $1 == "fpr" && want { print $10; want = 0 }')
if [ "$got" != "$NVIDIA_TOOLKIT_FPR" ]; then
    echo "nvidia: container toolkit key fingerprint mismatch: got $got, want $NVIDIA_TOOLKIT_FPR" >&2
    exit 1
fi
cp "$work/key" /etc/pki/rpm-gpg/RPM-GPG-KEY-nvidia-container-toolkit
rpmkeys --import /etc/pki/rpm-gpg/RPM-GPG-KEY-nvidia-container-toolkit
# NVIDIA's own repo file says gpgcheck=0; packages are signed with this key, so check them.
repo=/etc/yum.repos.d/nizho-build-nvidia-toolkit.repo
printf '%s\n' '[nvidia-container-toolkit]' 'name=nvidia-container-toolkit' \
    "baseurl=$base/stable/rpm/\$basearch" 'enabled=1' 'gpgcheck=1' 'repo_gpgcheck=1' \
    'gpgkey=file:///etc/pki/rpm-gpg/RPM-GPG-KEY-nvidia-container-toolkit' > "$repo"
dnf install -y -q --setopt=install_weak_deps=False "nvidia-container-toolkit-base-$TOOLKIT_VERSION"

rm -f "$repo" /etc/pki/rpm-gpg/RPM-GPG-KEY-nvidia-container-toolkit
for k in $(rpm -qa 'gpg-pubkey*' --qf '%{NAME}-%{VERSION}-%{RELEASE}\t%{SUMMARY}\n' |
           awk -F'\t' 'tolower($2) ~ /nvidia/ { print $1 }'); do
    rpm -e "$k"
done
rm -rf "$work"
dnf clean all -q
