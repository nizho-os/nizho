#!/bin/bash
# pull-bases.sh CONTAINERFILE: gets the images its FROM lines name, before the build starts (run as root, as the build is).
#
# "podman build" asks a registry four times within two minutes and then ends. Here each image has five tries over
# five minutes (retry.sh).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
file=${1:?usage: pull-bases.sh CONTAINERFILE}
version=$(sed -n 's/^ARG FEDORA_VERSION=//p' "$file" | head -1)
# FROM [--platform=x] IMAGE [AS NAME]: not "scratch", not an earlier stage, each image once.
images=$(awk '$1 == "FROM" { i = 2; while ($i ~ /^--/) i++
    if ($i != "scratch" && !($i in stage) && !seen[$i]++) print $i
    if (toupper($(i + 1)) == "AS") stage[$(i + 2)] }' "$file")
while read -r image; do
    image=${image//\$\{FEDORA_VERSION\}/$version}
    echo "Getting $image"
    bash "$here/retry.sh" podman pull -q "$image" < /dev/null
done <<< "$images"
