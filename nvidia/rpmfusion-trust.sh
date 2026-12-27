#!/bin/bash
# Used only by Containerfile.nvidia, inside build stages. Installs RPM Fusion's release packages
# after checking them against the repository keys whose fingerprints are pinned in the
# Containerfile (from https://rpmfusion.org/keys).
#
# The key comes from Fedora's distribution-gpg-keys package when the base image has it. Only if
# it does not, the one key file is read out of the release RPM to standard output: nothing from
# an unchecked package is ever unpacked onto the file system. Either way the key must have the
# pinned fingerprint, and the release RPM must carry a signature of that key, before dnf sees it.
# Usage: rpmfusion-trust.sh FREE_FINGERPRINT NONFREE_FINGERPRINT
# NIZHO_RPMFUSION_KEYDIR is for scripts/test-nvidia-containerfile.py.
set -euo pipefail
fpr_free=$1
fpr_nonfree=$2
keydir=${NIZHO_RPMFUSION_KEYDIR:-/usr/share/distribution-gpg-keys/rpmfusion}
rel=$(rpm -E %fedora)
work=$(mktemp -d)
mkdir -m 700 "$work/gpg"

check_and_install() {
    local flavour=$1 want=$2 name rpmfile keyfile got
    name=RPM-GPG-KEY-rpmfusion-$flavour-fedora-2020
    rpmfile=$work/rpmfusion-$flavour-release.rpm
    keyfile=$work/$name
    curl -fsSL --retry 3 -o "$rpmfile" \
        "https://mirrors.rpmfusion.org/$flavour/fedora/rpmfusion-$flavour-release-$rel.noarch.rpm"
    if [ -f "$keydir/$name" ]; then
        cp "$keydir/$name" "$keyfile"
    else
        rpm2cpio "$rpmfile" |
            cpio -i --quiet --to-stdout --no-absolute-filenames "./etc/pki/rpm-gpg/$name" > "$keyfile"
    fi
    test -s "$keyfile"
    # Exactly one primary key in the file, and it is the pinned one.
    got=$(GNUPGHOME=$work/gpg gpg --show-keys --with-colons "$keyfile" |
          awk -F: '$1 == "pub" { want = 1 } $1 == "fpr" && want { print $10; want = 0 }')
    if [ "$got" != "$want" ]; then
        echo "nvidia: RPM Fusion $flavour key fingerprint mismatch: got $got, want $want" >&2
        exit 1
    fi
    # Checked against a database that holds only this key; "digests OK" alone is what an
    # unsigned package gets.
    mkdir "$work/db-$flavour"
    rpmkeys --dbpath "$work/db-$flavour" --import "$keyfile"
    if ! rpmkeys --dbpath "$work/db-$flavour" --checksig "$rpmfile" | grep -q ': digests signatures OK$'; then
        echo "nvidia: the RPM Fusion $flavour release package is not signed with the pinned key" >&2
        exit 1
    fi
    rpmkeys --import "$keyfile"
    dnf install -y -q --setopt=localpkg_gpgcheck=1 "$rpmfile"
}

check_and_install free "$fpr_free"
check_and_install nonfree "$fpr_nonfree"
rm -rf "$work"
