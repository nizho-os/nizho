#!/bin/bash
# Containerfile.nvidia, "prepare" stage: which kernel is in the base image, and its headers.
# The headers come from Fedora's build server, signed copy, and their signature is checked here
# (the same way system/kernel/newer-kernel.sh fetches a kernel). The mirrors drop old kernels.
# The stages built on this one ("kmod", "sign") are thrown away. Needs MODULE_KEY.
set -euo pipefail

# shellcheck source=/dev/null
. "$(dirname "${BASH_SOURCE[0]}")/module-key.sh"

# Which module key this build uses (MODULE_KEY: release or test) decides which certificate goes
# with it. Fail in seconds, not after the module build. The later stages read these two files,
# so the certificate that ships is always the one of the key that signed.
keys=${NIZHO_KMOD_KEYS:-/tmp/keys}
root=${NIZHO_KMOD_ROOT:-}
module_key_kind "${MODULE_KEY:-}"
name=$(module_cert_file "$MODULE_KEY")
if [ ! -s "$keys/$name" ]; then
    echo "kmod: keys/$name is missing. Create it with the openssl command in keys/README.md." >&2
    exit 1
fi
module_cert_is "$MODULE_KEY" "$keys/$name"
cp "$keys/$name" "$root/module-cert.der"
echo "$MODULE_KEY" > "$root/module-key-kind"
echo "kmod: this is a $MODULE_KEY build; modules will be signed for keys/$name"
[ -z "${NIZHO_KMOD_ONLY_KEY:-}" ] || exit 0   # scripts/test-nvidia-module-signing.py stops here

# Every kernel module the base image has, so that check-image.sh can tell what this build added.
find /usr/lib/modules -type f \( -name '*.ko' -o -name '*.ko.*' \) | LC_ALL=C sort > /modules-before

mapfile -t cores < <(rpm -q --qf '%{VERSION}-%{RELEASE}.%{ARCH}\n' kernel-core)
dirs=$(ls /usr/lib/modules)
if [ "${#cores[@]}" != 1 ] || [ "$dirs" != "${cores[0]}" ]; then
    echo "kmod: expected one kernel; packages: ${cores[*]}; /usr/lib/modules: $dirs" >&2
    exit 1
fi
kver=${cores[0]}
echo "$kver" > /kver
version=$(rpm -q --qf '%{VERSION}' kernel-core)
release=$(rpm -q --qf '%{RELEASE}' kernel-core)
arch=$(rpm -q --qf '%{ARCH}' kernel-core)
[[ $release =~ \.fc([0-9]+)$ ]] || { echo "kmod: cannot tell the Fedora release of kernel $kver" >&2; exit 1; }
key=/etc/pki/rpm-gpg/RPM-GPG-KEY-fedora-${BASH_REMATCH[1]}-primary
echo "kmod: building for kernel $kver"

dnf install -y -q --setopt=install_weak_deps=False gnupg2

tmp=$(mktemp -d)
rpmkeys --dbpath "$tmp/keys" --import "$key"
mkdir -m 700 "$tmp/gpg"
keyid=$(GNUPGHOME=$tmp/gpg gpg --show-keys --with-colons "$key" | awk -F: '$1 == "pub" { print tolower(substr($5, 9)); exit }')
files=()
for name in kernel-devel kernel-devel-matched; do
    file=$name-$version-$release.$arch.rpm
    curl -fsSL --retry 5 --retry-all-errors -o "$tmp/$file" \
        "https://kojipkgs.fedoraproject.org/packages/kernel/$version/$release/data/signed/$keyid/$arch/$file"
    # "digests OK" alone is what an unsigned package gets
    rpmkeys --dbpath "$tmp/keys" --checksig "$tmp/$file" | grep -q ': digests signatures OK$' ||
        { echo "kmod: $file is not signed by Fedora" >&2; exit 1; }
    files+=("$tmp/$file")
done

# The headers go in with the build tools, so that akmods' "a matching kernel-devel" requirement
# is met by exactly this kernel and dnf has no reason to bring in another one.
dnf install -y -q --setopt=install_weak_deps=False --setopt=localpkg_gpgcheck=0 \
    "${files[@]}" gcc make cpio xz zstd kmod openssl akmods rpmdevtools
rm -rf "$tmp"
test -x "/usr/src/kernels/$kver/scripts/sign-file" || { echo "kmod: no sign-file for $kver" >&2; exit 1; }
[ "$(ls /usr/lib/modules)" = "$kver" ] || { echo "kmod: installing the headers changed /usr/lib/modules" >&2; exit 1; }
