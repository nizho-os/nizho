#!/bin/bash
# Before .github/workflows/nvidia.yml hands the module key to a build: the secret must be the
# private half of the certificate that belongs to this kind of build, and of no other.
#   release (main, environment nvidia-release):          keys/nizho-kmod.der
#   test    (test/**, environment nvidia-candidate):     keys/nizho-kmod-test.der
# So the real key in nvidia-candidate stops the run here, on the runner, before the key reaches
# a build that starts from a test branch's base image. The same goes for the test key in
# nvidia-release. Prints the SHA-256 of the certificate file, for the image's label.
# Usage: check-module-key.sh release|test [KEYS_DIR] < private key (PEM)
set -euo pipefail
# shellcheck source=/dev/null
. "$(dirname "${BASH_SOURCE[0]}")/../module-key.sh"
kind=${1:-}
keys=${2:-keys}
refuse() { echo "::error::$1" >&2; exit 1; }

module_key_kind "$kind" || refuse "check-module-key.sh needs 'release' or 'test'"
other=release
[ "$kind" != release ] || other="test"
cert=$keys/$(module_cert_file "$kind")
other_cert=$keys/$(module_cert_file "$other")

test -s "$cert" || refuse "$cert is missing. Create it with the openssl command in keys/README.md."
module_cert_is "$kind" "$cert" || refuse "$cert is not the $kind certificate."
want=$(module_public_key_hash cert "$cert") || refuse "$cert cannot be read."
have=$(module_public_key_hash key -) ||
    refuse "MODSIGN_KEY is not a private key openssl can read without a passphrase."
if [ -s "$other_cert" ]; then
    theirs=$(module_public_key_hash cert "$other_cert") || refuse "$other_cert cannot be read."
    [ "$theirs" != "$want" ] || refuse "The release and the test certificate hold the same key. Make a separate test key (keys/README.md)."
    if [ "$have" = "$theirs" ]; then
        advice=""
        [ "$kind" != test ] || advice=" The release key was in an environment that test branches build in, so it may have been read: make a new one."
        refuse "MODSIGN_KEY in this environment is the $other module key. A $kind build takes only the $kind key. Nothing was built.$advice"
    fi
fi
[ "$have" = "$want" ] || refuse "MODSIGN_KEY is not the private half of $cert. Nothing was built."
sha256sum < "$cert" | cut -d' ' -f1
