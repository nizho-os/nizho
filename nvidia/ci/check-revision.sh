#!/bin/bash
# Which commit an image was built from, read from its org.opencontainers.image.revision label.
# .github/workflows/nvidia.yml uses it twice (needs a registry login for skopeo):
#
#   check-revision.sh base IMAGE@DIGEST SHA
#       The base image must have been built from SHA. Its tag (sha-<7> or candidate-<7>) can be
#       pointed at another image by anyone who can push to the package; an older image still has
#       a good signature. Run this after the signature check: the label is part of what is signed.
#
#   check-revision.sh newer IMAGE SHA      (needs gh and GH_TOKEN, GITHUB_REPOSITORY)
#       SHA must not be older than the commit IMAGE:latest was built from, so that building an
#       old commit again never moves latest back. No latest tag yet is fine: a first release.
#
# No clear answer refuses.
set -euo pipefail
mode=${1:-}
image=${2:-}
sha=${3:-}
refuse() { echo "::error::$1" >&2; exit 1; }
revision_of() {
    skopeo inspect --no-tags --format '{{index .Labels "org.opencontainers.image.revision"}}' "docker://$1"
}
[[ $sha =~ ^[0-9a-f]{40}$ ]] || refuse "check-revision.sh: '$sha' is not a full commit id."

case "$mode" in
    base)
        rev=$(revision_of "$image") || refuse "Cannot read which commit $image was built from."
        [ -n "$rev" ] || refuse "$image does not say which commit it was built from."
        [ "$rev" = "$sha" ] ||
            refuse "The base image was built from $rev, not from $sha. Its tag points at another build. Nothing was built."
        echo "The base image was built from $sha."
        ;;
    newer)
        tags=$(skopeo list-tags "docker://$image") || refuse "Cannot list the tags of $image, so cannot tell what latest is."
        if ! grep -q '"latest"' <<<"$tags"; then
            echo "$image has no latest tag yet: a first release."
            exit 0
        fi
        rev=$(revision_of "$image:latest") || refuse "Cannot read which commit $image:latest was built from."
        [[ $rev =~ ^[0-9a-f]{40}$ ]] || refuse "$image:latest does not say which commit it was built from."
        if [ "$rev" = "$sha" ]; then
            echo "latest was built from this same commit."
            exit 0
        fi
        # "ahead": SHA has every commit of latest's and more.
        status=$(gh api "repos/$GITHUB_REPOSITORY/compare/$rev...$sha" --jq .status) ||
            refuse "Cannot compare $sha with $rev, the commit latest was built from."
        [ "$status" = ahead ] ||
            refuse "$sha is not newer than $rev, the commit latest was built from (GitHub says: $status). An older build must not become latest. Nothing was built."
        echo "$sha is newer than $rev, the commit latest was built from."
        ;;
    *) refuse "check-revision.sh: unknown mode '$mode'" ;;
esac
