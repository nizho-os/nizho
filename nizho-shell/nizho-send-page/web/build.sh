#!/bin/sh
# Builds page.js from page.src.js and the pinned libraries in package-lock.json.
#   sh build.sh          rebuild page.js
#   sh build.sh check    fail if page.js is not what the sources give
# The libraries are installed into a folder outside the source tree (NIZHO_WEB_MODULES, or a new
# temporary one), with their install scripts off.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
mods=${NIZHO_WEB_MODULES:-$(mktemp -d)}
cp "$here/package.json" "$here/package-lock.json" "$mods/"
(cd "$mods" && npm ci --ignore-scripts --no-audit --no-fund >/dev/null)
out=$mods/page.js
NODE_PATH="$mods/node_modules" "$mods/node_modules/.bin/esbuild" "$here/page.src.js" --bundle --minify \
    --format=iife --target=es2020 --charset=utf8 --log-level=warning --outfile="$out"
if [ "${1:-}" = check ]; then
    cmp "$out" "$here/page.js" || { echo "page.js does not match page.src.js and the pinned libraries" >&2; exit 1; }
else
    cp "$out" "$here/page.js"
fi
