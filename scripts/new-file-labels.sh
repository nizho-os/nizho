#!/bin/bash
# Does the new image bring an SELinux file label that the public version does not know?
#
#     scripts/new-file-labels.sh ghcr.io/nizho-os/nizho localhost/nizho:build
#
# bootc may write such a label only from its own SELinux domain. Computers whose update timer does not start it there
# (public versions from 17 December 2026 until SELinuxContext= came into its drop-in) refuse the update:
# "fsetxattr(security.selinux): Invalid argument".
# This only marks the build with a warning and never stops it: the update also carries security fixes. By the policy, such a
# computer can still take it from the Updates app or a terminal. When nothing could be compared (registry down), it says so.
#
# How: the policy of the public version is taken from its one layer that holds it (about 300 MB). The labels of the
# files in the new image come from the new image's own rules, and SELinux's setfiles names each one the old policy refuses.
set -uo pipefail

image=${1:?the public image}
new=${2:?the new image}
registry=${image%%/*}
name=${image#*/}

cannot() {
  echo "::warning::File labels were not compared with $image:latest: $1"
  exit 0
}

old=$(mktemp -d) || cannot "no temporary folder"
trap 'rm -rf "$old"' EXIT

digest=$(timeout 120 skopeo inspect --raw "docker://$image:latest" | jq -r '[.layers[]
  | select((.annotations["ostree.components"] // "") | split(",") | index("rpmostree-unpackaged-content"))][0].digest // empty')
[ -n "$digest" ] || cannot "the layer with the policy was not found"
token=$(curl -sSf --max-time 60 "https://$registry/token?scope=repository:$name:pull" | jq -r '.token // empty')
[ -n "$token" ] || cannot "no answer from the registry"
# The policy is a link to a numbered object in the same layer, so the objects are unpacked too. No owner, no device files.
curl -sSfL --max-time 900 -H "Authorization: Bearer $token" "https://$registry/v2/$name/blobs/$digest" \
  | tar -xz -C "$old" --no-same-owner --no-same-permissions --wildcards 'sysroot/ostree/repo/objects/*.file' 'etc/selinux/targeted/policy/policy.*' \
  || cannot "the layer with the policy could not be read"
policy=$(find "$old/etc/selinux/targeted/policy" -name 'policy.*' | sort -V | tail -n 1)
[ -s "$policy" ] || cannot "the public version's policy was not found"

# In the new image: list the labels its files get, then ask the old policy until it accepts what is left. setfiles stops
# at the first one it does not know. /var is not part of an update.
# shellcheck disable=SC2016,SC2024 # expanded in the container; the policy is ours to read
found=$(sudo podman run --rm -i --network=none --security-opt label=disable --entrypoint /bin/bash "$new" -c '
  set -uo pipefail
  cat > /tmp/policy
  find / -xdev \( -path /proc -o -path /sys -o -path /dev -o -path /run -o -path /tmp -o -path /var -o -path /sysroot \) -prune -o -print0 \
    | xargs -0 matchpathcon -n -f /etc/selinux/targeted/contexts/files/file_contexts | grep :object_r: | sort -u > /tmp/labels
  [ "$(wc -l < /tmp/labels)" -ge 100 ] || { echo "the labels of the new image could not be listed" >&2; exit 3; }
  while awk "{ print \"/\" NR, \$0 }" /tmp/labels > /tmp/rules; ! out=$(setfiles -c /tmp/policy /tmp/rules 2>&1); do
    bad=$(sed -n "s/^invalid context //p" <<< "$out" | head -n 1)
    if [ -z "$bad" ] || ! grep -qxF "$bad" /tmp/labels; then echo "$out" >&2; exit 4; fi
    echo "$bad"
    grep -vxF "$bad" /tmp/labels > /tmp/rest
    mv /tmp/rest /tmp/labels
  done' < "$policy") || cannot "the new image could not be asked"

if [ -z "$found" ]; then
  echo "No file label that $image:latest does not know."
  exit 0
fi
list=$(paste -sd ' ' <<< "$found")
echo "::warning::New SELinux file labels: $list - a computer whose update timer lacks the SELinuxContext line refuses this update every day. Say in the release text: open Updates and install it there."
