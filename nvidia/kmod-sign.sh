#!/bin/bash
# Containerfile.nvidia, "sign" stage: sign the NVIDIA modules with one of Nizho's two module keys
# (release or test, module-key.sh), then check signature, licence and kernel of the files that
# ship. Only the five NVIDIA modules under extra/ are accepted; any other module file that came
# out of the module build stops the build, and nothing is signed. The private key is a build secret: it
# exists only while this step runs and is never part of a layer. This stage has no network and
# RPM Fusion's packages never ran in it: only the built modules are copied in.
# Writes OUT/<kernel>/..., which the final stage copies over /usr/lib/modules.
# The NIZHO_KMOD_* variables are for scripts/test-nvidia-module-signing.py.
set -euo pipefail
# shellcheck source=/dev/null
. "$(dirname "${BASH_SOURCE[0]}")/verify-module.sh"
# shellcheck source=/dev/null
. "$(dirname "${BASH_SOURCE[0]}")/module-key.sh"

kver=${NIZHO_KMOD_KVER:-$(cat /kver)}
stage=${NIZHO_KMOD_STAGE:-/stage}
out=${NIZHO_KMOD_OUT:-/signed}
key=${NIZHO_KMOD_KEY:-/run/secrets/modsign}
# Which key this build uses, and its certificate: both written by kmod-prepare.sh.
kind=${NIZHO_KMOD_KIND:-$(cat /module-key-kind)}
cert=${NIZHO_KMOD_CERT:-/module-cert.der}
sign=${NIZHO_KMOD_SIGN_FILE:-/usr/src/kernels/$kver/scripts/sign-file}
module_key_kind "$kind"
name=keys/$(module_cert_file "$kind")

test -s "$key" || { echo "kmod: build secret 'modsign' is missing or empty (--secret id=modsign,src=<key file>)" >&2; exit 1; }
test -s "$cert" || { echo "kmod: $name is missing. Create it with the openssl command in keys/README.md." >&2; exit 1; }
# A release build never signs with the test certificate, and a test build never with the real one.
module_cert_is "$kind" "$cert" || exit 1
# sign-file accepts a key that does not belong to the certificate; check that it does.
from_key=$(module_public_key_hash key "$key") ||
    { echo "kmod: the secret is not a private key openssl can read without a passphrase" >&2; exit 1; }
from_cert=$(module_public_key_hash cert "$cert") || { echo "kmod: $name cannot be read" >&2; exit 1; }
[ "$from_key" = "$from_cert" ] ||
    { echo "kmod: the private key does not belong to $name (a $kind build takes only the $kind key)" >&2; exit 1; }

# Look at everything first: one unexpected module file stops the build before the key is used.
files=()
seen=" "
while IFS= read -r -d '' file; do
    rel=${file#*lib/modules/}
    if [ "$rel" = "$file" ] || ! allowed_module_path "$rel" "$kver"; then
        echo "kmod: unexpected module file $file. Only these are signed, under $kver/extra/: $NVIDIA_MODULES" >&2
        exit 1
    fi
    base=${rel##*/}
    base=${base%%.ko*}
    case "$seen" in *" $base "*) echo "kmod: the module $base is there twice" >&2; exit 1 ;; esac
    seen="$seen$base "
    files+=("$file")
done < <(find "$stage" -type f \( -name '*.ko' -o -name '*.ko.*' \) -print0)

n=0
for file in ${files[@]+"${files[@]}"}; do
    rel=${file#*lib/modules/}
    dest=$out/$rel
    mkdir -p "$(dirname "$dest")"
    plain=${dest%.xz}
    plain=${plain%.zst}
    case "$file" in
        *.ko.xz) xz -d -c "$file" > "$plain" ;;
        *.ko.zst) zstd -d -q -c "$file" > "$plain" ;;
        *.ko) cp "$file" "$plain" ;;
    esac
    strip_module_signatures "$plain"
    "$sign" sha256 "$key" "$cert" "$plain"
    case "$file" in
        # CRC32: the kernel's own xz reader does not handle xz's default check (CRC64).
        *.ko.xz) xz -f --check=crc32 "$plain" ;;
        *.ko.zst) zstd -q -f --rm "$plain" -o "$dest" ;;
    esac
    check_module "$dest" "$cert" "$kver"
    n=$((n + 1))
done
[ "$n" -gt 0 ] || { echo "kmod: nothing was signed" >&2; exit 1; }
echo "kmod: signed and checked $n module file(s) with the $kind key"
