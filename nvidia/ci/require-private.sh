#!/bin/bash
# Before .github/workflows/nvidia.yml pushes anything: the package ghcr.io/nizho-os/nizho-nvidia
# must exist and be private. A package made by a workflow can take the public repository's
# visibility, and a public package cannot be made private again, so it is created by hand
# first (docs/NVIDIA-GPU.md). Public, missing and "cannot tell" all refuse.
# The workflow runs it again after pushing, with "after-push".
# Usage: require-private.sh OWNER/PACKAGE [after-push]   (needs a registry login for skopeo)
set -euo pipefail
repo=$1
outcome="Nothing was pushed."
[ "${2:-}" != after-push ] ||
    outcome="The image WAS pushed: open the package settings now and make sure it is private, or delete the package."
refuse() { echo "::error::$1 $outcome" >&2; exit 1; }

# 1. Signed in, the package must be there. Otherwise a push would create it.
skopeo list-tags "docker://ghcr.io/$repo" >/dev/null ||
    refuse "ghcr.io/$repo cannot be listed: it does not exist yet or this workflow has no access to it."

# 2. Signed out, the registry must say no. 200 means anyone can pull: public.
code=$(curl -s -o /dev/null -w '%{http_code}' --retry 3 "https://ghcr.io/token?scope=repository:$repo:pull" || true)
case "$code" in
    401 | 403) echo "ghcr.io/$repo exists and cannot be pulled without signing in." ;;
    200) refuse "ghcr.io/$repo is PUBLIC." ;;
    *) refuse "Cannot tell whether ghcr.io/$repo is private (the registry answered '$code')." ;;
esac
