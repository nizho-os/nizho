#!/bin/bash
# install-disk.sh IMAGE@DIGEST DISK: put a published Nizho image on a new disk file, as "Stick image" does
# (run as root). The installed system follows IMAGE:latest, like every installed computer.
set -euo pipefail
ref=${1:?usage: install-disk.sh IMAGE@DIGEST DISK}
disk=$(realpath -m "${2:?usage: install-disk.sh IMAGE@DIGEST DISK}")
[[ $ref =~ ^[a-z0-9./-]+@sha256:[0-9a-f]{64}$ ]] || { echo "not an image with a digest: $ref" >&2; exit 2; }
[ ! -e "$disk" ] || { echo "$disk exists already" >&2; exit 2; }
for try in 1 2 3; do
    podman pull -q "$ref" && break
    [ "$try" -lt 3 ] || exit 1
    echo "::warning::try $try of 3 failed to get $ref, next one in 30 s"
    sleep 30
done
truncate -s 40G "$disk"
podman run --rm --privileged --pid=host --security-opt label=disable \
    -v /var/lib/containers:/var/lib/containers -v /dev:/dev -v "$(dirname "$disk"):/output" "$ref" \
    bootc install to-disk --via-loopback --generic-image \
    --target-imgref "${ref%@*}:latest" --filesystem xfs "/output/$(basename "$disk")"
podman rmi -f "$ref" > /dev/null
du -sh "$disk"
