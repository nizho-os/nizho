#!/bin/bash
# Containerfile.nvidia, "kmod" stage: build NVIDIA's OPEN kernel module with akmods, for
# the base image's kernel only. Needs NVIDIA_EVR (epoch:version-release of the pinned driver).
# The build fails if no module RPM comes out.
set -euo pipefail
: "${NVIDIA_EVR:?}"
kver=$(cat /kver)
version=${NVIDIA_EVR#*:}
version=${version%%-*}

# Before akmod-nvidia is installed: its install script may already start a build.
mkdir -p /etc/rpm
echo '%_with_kmod_nvidia_open 1' > /etc/rpm/macros.nvidia_kmod
dnf install -y -q --setopt=install_weak_deps=False \
    "akmod-nvidia-$NVIDIA_EVR" "xorg-x11-drv-nvidia-kmodsrc-$NVIDIA_EVR"
if ! akmods --force --kernels "$kver" --kmod nvidia; then
    cat /var/cache/akmods/nvidia/*.log >&2 || true
    echo "kmod: the module did not build for $kver" >&2
    exit 1
fi

mapfile -t rpms < <(find /var/cache/akmods -name "kmod-nvidia-$kver-$version-*.rpm")
if [ "${#rpms[@]}" != 1 ]; then
    cat /var/cache/akmods/nvidia/*.log >&2 || true
    echo "kmod: expected one kmod-nvidia $version RPM for $kver, found: ${rpms[*]:-none}" >&2
    exit 1
fi
mkdir -p /stage /rpms
cp "${rpms[0]}" /rpms/
(cd /stage && rpm2cpio "${rpms[0]}" | cpio -idm --quiet --no-absolute-filenames)
[ -n "$(find /stage -name 'nvidia.ko*')" ] || { echo "kmod: no nvidia.ko in the built RPM" >&2; exit 1; }
echo "kmod: built $(basename "${rpms[0]}")"
