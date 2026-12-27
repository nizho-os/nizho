#!/bin/bash
# Last check of the NVIDIA image (Containerfile.nvidia). Every line here is something a broken
# build could otherwise ship without anyone noticing before a computer fails to start its card.
set -euo pipefail
# shellcheck source=/dev/null
. "$(dirname "${BASH_SOURCE[0]}")/verify-module.sh"
fail() { echo "check-image: $1" >&2; exit 1; }

# shellcheck source=/dev/null
. "$(dirname "${BASH_SOURCE[0]}")/module-key.sh"
root=${NIZHO_CHECK_ROOT:-}   # scripts/test-nvidia-module-signing.py points this at a pretend image

# Which module key: MODULE_KEY says what was asked for (release or test). The certificate in the
# image is the one the modules were signed for, and it must be of that kind.
kind=${MODULE_KEY:-}
module_key_kind "$kind" || fail "MODULE_KEY is not set"
cert=$root/usr/share/nizho-nvidia/module-cert.der
enrolled=$root/usr/share/nizho/keys/nizho-kmod.der
test -s "$cert" || fail "the image has no module certificate ($cert)"
test -s "$enrolled" || fail "the base image has no module certificate"
module_cert_is "$kind" "$cert" || fail "the module certificate is not the $kind one"
grep -q "\"module_key\": \"$kind\"" "$root/usr/share/nizho-nvidia/build-info.json" ||
    fail "build-info.json does not say that this is a $kind build"
if [ "$kind" = release ]; then
    # What `nizho gpu on` enrols on the default image is this same file.
    cmp -s "$cert" "$enrolled" || fail "the modules' certificate is not the one the default image enrols"
    # A release never carries the test certificate, under any name.
    while IFS= read -r -d '' f; do
        subject=$(module_cert_subject "$f")
        [ "$subject" != "CN=$MODULE_CN_TEST" ] || fail "a release build contains the test certificate: $f"
        case "$f" in *kmod-test*) fail "a release build contains a test key file: $f" ;; esac
    done < <(find "$root/usr/share/nizho" "$root/usr/share/nizho-nvidia" "$root/etc/pki" -type f \
                  \( -name '*.der' -o -name '*.cer' -o -name '*.crt' -o -name '*kmod-test*' \) -print0 2>/dev/null)
else
    ! cmp -s "$cert" "$enrolled" || fail "a test build carries the release certificate as its module certificate"
fi
[ -z "${NIZHO_CHECK_ONLY_KEY:-}" ] || { echo "check-image: module key is the $kind one"; exit 0; }

kver=$(rpm -q --qf '%{VERSION}-%{RELEASE}.%{ARCH}\n' kernel-core)
[ "$(ls /usr/lib/modules)" = "$kver" ] || fail "expected exactly one kernel in /usr/lib/modules"

# The build added the NVIDIA modules under extra/ and no other kernel module: everything that
# was not in the base image (modules-before, from kmod-prepare.sh) must be one of the five names,
# and signed with this build's key. The four the desktop and CUDA need must be there.
before=$(dirname "${BASH_SOURCE[0]}")/modules-before
test -s "$before" || fail "the list of the base image's modules is missing"
n=0
while IFS= read -r file; do
    rel=${file#/usr/lib/modules/}
    allowed_module_path "$rel" "$kver" || fail "the build added a kernel module that is not one of ours: $file"
    check_module "$file" "$cert" "$kver" || fail "a module did not pass"
    n=$((n + 1))
done < <(find /usr/lib/modules -type f \( -name '*.ko' -o -name '*.ko.*' \) | LC_ALL=C sort | LC_ALL=C comm -13 "$before" -)
# A module the base image already had under one of our names would not be in that list.
while IFS= read -r -d '' file; do
    check_module "$file" "$cert" "$kver" || fail "a module did not pass"
done < <(find "/usr/lib/modules/$kver/extra" -type f -name 'nvidia*.ko*' -print0)
# extra/ only: the kernel's own nvidiafb and nvidia-wmi-ec-backlight carry Fedora's signature.
for module in nvidia nvidia-modeset nvidia-drm nvidia-uvm; do
    path=$(modinfo -k "$kver" -n "$module") || fail "$module is not in the module index"
    [[ $path == */"$kver"/extra/* ]] || fail "$module resolves to $path, not to the module we signed"
done

for f in /usr/share/vulkan/icd.d/nvidia_icd.x86_64.json /usr/share/vulkan/icd.d/nvidia_icd.i686.json \
         /usr/lib64/libGLX_nvidia.so.0 /usr/lib/libGLX_nvidia.so.0 /usr/lib64/libcuda.so.1 \
         /usr/bin/nvidia-smi /usr/bin/nvidia-ctk /usr/share/nizho-nvidia/build-info.json /usr/share/licenses/nizho-nvidia/LICENSE \
         /usr/share/licenses/nizho-nvidia/open-kernel-modules-COPYING \
         /usr/lib/bootc/kargs.d/30-nizho-nvidia.toml /usr/lib/modprobe.d/60-nizho-nvidia.conf \
         /usr/lib/greenboot/check/required.d/23_nizho_nvidia.sh; do
    [ -e "$f" ] || fail "$f is missing"
done

# Sleep: the driver saves the video memory in a folder that systemd-sleep may write.
bash "$(dirname "${BASH_SOURCE[0]}")/check-sleep.sh" || fail "this image would not sleep"

repos=$(dnf -q repo list --all)
keys=$(rpm -qa 'gpg-pubkey*' --qf '%{SUMMARY}\n')
packages=$(rpm -qa --qf '%{NAME}\n')
! grep -qi 'nvidia-container-toolkit' <<<"$repos" || fail "NVIDIA's repository is still listed"
! ls /etc/pki/rpm-gpg/RPM-GPG-KEY-rpmfusion* >/dev/null 2>&1 || fail "an RPM Fusion key file is left"
! grep -qiE 'rpm ?fusion|nvidia' <<<"$keys" || fail "an RPM Fusion or NVIDIA key is still trusted"
! grep -qE '^(rpmfusion-(free|nonfree)-release|akmod-nvidia|akmods)$' <<<"$packages" ||
    fail "a build-only package is in the image"
enabled=$(dnf -q repo list --enabled)
! grep -qi 'rpmfusion' <<<"$enabled" || fail "an RPM Fusion repository is on"

for unit in nvidia-suspend.service nvidia-resume.service nvidia-powerd.service switcheroo-control.service \
            nvidia-cdi-refresh.service; do
    systemctl is-enabled -q "$unit" || fail "$unit is not enabled"
done
! systemctl is-enabled -q nvidia-persistenced.service || fail "nvidia-persistenced is enabled"

version=$(modinfo -k "$kver" -F version nvidia)
[ "$(rpm -q --qf '%{VERSION}' xorg-x11-drv-nvidia)" = "$version" ] ||
    fail "the module ($version) and the driver packages are different versions"
echo "check-image: $n module file(s) signed with the $kind key, driver $version, kernel $kver"
