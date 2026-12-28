#!/bin/bash
# retry.sh COMMAND [ARGUMENT...]: runs a download, and again when a registry or a mirror answers badly.
#
# For downloads only (podman pull, dnf, apt-get). Never put a test, a build, a signature or a checksum check behind it.
# Five tries, with 20, 40, 80 and 160 seconds between them. Each further try is a warning at the top of the GitHub run.
# When the command itself says that a signature or a checksum is wrong, that is final: no further try, exit code 65.
set -u
tries=${RETRY_TRIES:-5}
pause=20
said=$(mktemp) || exit 1
told=$(mktemp) || exit 1
trap 'rm -f "$said" "$told"' EXIT
# The words of podman and skopeo, dnf, and apt. "Getting image source signatures" is in every good pull.
final='did not match, expected|not match provided manifest digest|signature verification failed|signatures were invalid|signature was required|image rejected|checksum|PGP check|GPG check|hash sum mismatch|NO_PUBKEY|BADSIG|is not signed'

try=1
while :; do
    # Both streams are read and passed on as they are: standard error through "$said", standard output through "$told".
    { { "$@" 2>&4 3>&- 4>&- | tee "$told" 4>&-; exit "${PIPESTATUS[0]}"; } 4>&1 >&3 3>&- | tee "$said" >&2; code=${PIPESTATUS[0]}; } 3>&1
    [ "$code" -ne 0 ] || exit 0
    if grep -qiE "$final" "$said" "$told"; then
        echo "::error::a signature or a checksum is wrong, not tried again: $*" >&2
        exit 65
    fi
    if [ "$try" -ge "$tries" ]; then
        [ "$tries" -eq 1 ] || echo "::error::no good answer in $tries tries: $*" >&2
        exit "$code"
    fi
    echo "::warning::try $try of $tries failed (exit code $code), next one in $pause s: $*" >&2
    sleep "$pause"
    pause=$((pause * 2))
    try=$((try + 1))
done
