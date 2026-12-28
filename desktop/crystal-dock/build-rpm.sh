#!/bin/sh
# Rebuild Fedora's crystal-dock package with nizho-look.patch and
# nizho-per-user.patch, nizho-discovery.patch, nizho-scopes.patch, nizho-windows.patch, nizho-starting.patch and nizho-screens.patch. Runs in the dock-builder stage of the Containerfile, in two steps:
#   build-rpm.sh fetch          Fedora's source package, its signature, and what is needed to build it. Must succeed.
#   build-rpm.sh build FOLDER   patch and build it; the RPM lands in FOLDER. When a patch no longer fits, this fails
#                               and the image takes Fedora's own dock (system/build/nizho-part).
set -eu
# The patches are written for crystal-dock 2.16.0; take that version from
# whichever Fedora release builds the image (1.fc44, 2.fc45, ...).
version=2.16.0
cd /build
spec=~/rpmbuild/SPECS/crystal-dock.spec
patches="nizho-look nizho-per-user nizho-discovery nizho-scopes nizho-windows nizho-starting nizho-screens"

source_rpm() { dnf --setopt=zchunk=False --setopt=retries=10 download -q --source "$1"; }

fetch() {
    # A version that Fedora no longer has is something else than a download that failed. The first is left to "build",
    # which then says so: another version of the same source does come. The second stops here.
    if ! source_rpm "crystal-dock-$version"; then
        mkdir -p /build/other
        # A mirror that answers badly gets more tries (scripts/retry.sh), and the version's own source is asked for after that.
        (cd /build/other && bash /build/retry.sh dnf --setopt=zchunk=False --setopt=retries=10 download -q --source crystal-dock) ||
            { echo 'could not download the source of crystal-dock' >&2; exit 1; }
        source_rpm "crystal-dock-$version" || { echo "Fedora no longer has the source of crystal-dock $version"; return 0; }
    fi
    # The Fedora keyring is provisioned by the signed base image/repository packages.
    # Download-only commands do not enforce source-RPM signatures themselves.
    for source in crystal-dock-*.src.rpm; do
        verification=$(rpmkeys --checksig --verbose "$source")
        printf '%s\n' "$verification"
        printf '%s\n' "$verification" | grep -Eiq 'signature.*: OK' || {
            echo 'Source RPM has no valid trusted signature' >&2; exit 1;
        }
        rpm -i "$source"
    done
    # "dnf builddep" cannot only download, "dnf install" can: the same packages, read from the spec. Only the download is
    # tried again; installing, where dnf checks signatures, runs once.
    { rpmspec -q --buildrequires "$spec"; echo 'cmake(KF6WindowSystem)'; } | xargs -r -d '\n' bash /build/retry.sh dnf install -y -q --setopt=keepcache=True --downloadonly
    dnf builddep -y -q --setopt=keepcache=True "$spec"
    dnf install -y -q --setopt=keepcache=True 'cmake(KF6WindowSystem)'
}

build() {
    out=$1
    [ -f "$spec" ] || { echo "error: Fedora no longer has the source of crystal-dock $version" >&2; exit 1; }
    # From Fedora's spec each time: this may be a second try.
    [ -f "$spec.fedora" ] || cp "$spec" "$spec.fedora"
    cp "$spec.fedora" "$spec"
    lines='' n=100
    for name in $patches; do
        cp "$name.patch" ~/rpmbuild/SOURCES/
        lines="$lines\\nPatch$n:       $name.patch"
        n=$((n + 1))
    done
    sed -i -e 's/^Release:\( *\)\([^%]*\)/Release:\1\2.nizho6/' \
           -e "s/^Source0:.*/&$lines/" \
           -e '/^BuildRequires:  cmake(LayerShellQt)/a BuildRequires:  cmake(KF6WindowSystem)' "$spec"
    n=100
    for name in $patches; do
        grep -q "^Patch$n:  *$name.patch\$" "$spec" || { echo "error: $name.patch is missing in the spec" >&2; exit 1; }
        n=$((n + 1))
    done
    grep -q 'cmake(KF6WindowSystem)' "$spec" || { echo 'error: the spec has changed: no place for KF6WindowSystem' >&2; exit 1; }
    rpmbuild -bb --nocheck --define 'debug_package %{nil}' "$spec" >/build/rpmbuild.log 2>&1 || { tail -40 /build/rpmbuild.log; exit 1; }
    mkdir -p "$out"
    cp ~/rpmbuild/RPMS/x86_64/crystal-dock-[0-9]*.rpm "$out/"
}

case ${1:-} in
    fetch) fetch ;;
    build) build "${2:?a folder for the RPM}" ;;
    *) echo 'usage: build-rpm.sh fetch | build FOLDER' >&2; exit 2 ;;
esac
