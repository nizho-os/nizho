ARG FEDORA_VERSION=44
# Stage 1: build nizhod as a static musl binary
FROM public.ecr.aws/docker/library/rust:alpine AS builder
RUN apk add --no-cache musl-dev
COPY nizhod/ /build/
COPY nizho-shell/nizho-shell-common/ /nizho-shell/nizho-shell-common/
WORKDIR /build
RUN cargo build --locked --release --target x86_64-unknown-linux-musl

# nizho-pulsed: the reliability daemon, also a static musl binary (its D-Bus
# surface uses the same zbus stack as nizhod). Built after nizhod so a change to
# one does not invalidate the other's layer. --features dbus turns on the
# optional daemon; the core stays zero-dep without it.
COPY nizho-pulse/ /nizho-pulse/
RUN cargo build --locked --release --target x86_64-unknown-linux-musl \
      --features dbus --manifest-path /nizho-pulse/Cargo.toml

# nizho-install: the installer backend (disk probe, repart plan, bootc apply), static musl.
# Its screens (nizho-install-ui) are built with the other GTK apps below.
COPY nizho-install/ /nizho-install/
RUN cargo build --locked --release --target x86_64-unknown-linux-musl \
      --manifest-path /nizho-install/Cargo.toml

# Stage 2: build the nizho-shell GTK4 apps (glibc required, not musl)
FROM public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS shell-builder
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q gtk4-devel gtk4-layer-shell-devel libadwaita-devel rust cargo gcc pkgconf-pkg-config
COPY nizho-shell/ /build/
WORKDIR /build
# Quick Share in the "Send to phone" window: 0 leaves it out, and the window has only the browser page. image.yml
# sets 1 for test/** branches. What only that way needs goes into /quick, which is empty without it.
ARG NIZHO_QUICK_SHARE=0
RUN mkdir -p /quick/usr/libexec && \
    case "$NIZHO_QUICK_SHARE" in \
      0) cargo build --locked --release ;; \
      1) cargo build --locked --release --workspace --features nizho-send/quick-share && \
         install -m 755 target/release/nizho-send-quick /quick/usr/libexec/ && \
         install -D -m 644 -t /quick/usr/share/licenses/nizho-send-quick/ \
           nizho-send-quick/NOTICE.md nizho-send-quick/THIRD-PARTY-LICENSES.txt ;; \
      *) echo "NIZHO_QUICK_SHARE must be 0 or 1" >&2; exit 1 ;; \
    esac

# App Library (binary nizho-capsule) is its own public repository, built from an exact commit.
# The commit has no tag; source-ref there names its branch and is for people only.
FROM public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS applib-builder
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q gtk4-devel libadwaita-devel rust cargo gcc git pkgconf-pkg-config
COPY integrations/app-library/source-revision /integration/source-revision
RUN git init /applib && cd /applib && \
    git remote add origin https://github.com/nizho-os/app-library.git && \
    git fetch --depth 1 origin "$(cat /integration/source-revision)" && \
    git checkout --detach FETCH_HEAD && \
    test "$(git rev-parse HEAD)" = "$(cat /integration/source-revision)" && \
    cargo build --locked --release

# Archon remains an independent source project, checked out at an exact revision.
FROM public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS archon-builder
RUN dnf install -y rust cargo gcc git pkgconf-pkg-config
COPY integrations/archon/source-tag integrations/archon/source-revision integrations/archon/flathub.flatpakrepo integrations/archon/flathub.sha256 /integration/
RUN cd /integration && sha256sum -c flathub.sha256 && \
    git init /archon && cd /archon && \
    git remote add origin https://github.com/nizho-os/archon.git && \
    git fetch --depth 1 origin "refs/tags/$(cat /integration/source-tag)" && \
    git checkout --detach FETCH_HEAD && \
    test "$(git rev-parse HEAD)" = "$(cat /integration/source-revision)" && \
    cargo build --locked --release -p archon-cli --bin archon
COPY archon-service/ /service/
RUN mkdir -p /integrations/archon && ln -s /archon /integrations/archon/source
RUN cargo build --locked --release --manifest-path /service/Cargo.toml

# Stage 2b: the dock. Fedora's crystal-dock source package rebuilt with
# crystal-dock/nizho-look.patch (blurred background, label bubble, divider
# before Trash), nizho-per-user.patch (one dock per account, not per
# computer), nizho-discovery.patch (new apps and their icons found while the
# dock runs), nizho-scopes.patch (each app runs apart from the dock) and
# nizho-windows.patch (a click shows all the windows of an app that has several) and
# nizho-starting.patch (a starting app's icon dims to half, no bounce) and
# nizho-screens.patch (the dock stays when a screen changes) and nizho-menu.patch (a short right-click
# menu, one style) and nizho-one-dock.patch (the same dock on every screen) and nizho-fit.patch (it
# never grows past its screen) and nizho-metal.patch (the Metal style) and
# nizho-sharp.patch (sharp icons above 100 % scale).
FROM public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS dock-builder
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q rpm-build 'dnf-command(builddep)' 'dnf-command(download)'
COPY desktop/crystal-dock/nizho-screens.patch desktop/crystal-dock/nizho-look.patch desktop/crystal-dock/nizho-per-user.patch desktop/crystal-dock/nizho-discovery.patch \
     desktop/crystal-dock/nizho-scopes.patch desktop/crystal-dock/nizho-windows.patch desktop/crystal-dock/nizho-starting.patch desktop/crystal-dock/nizho-menu.patch \
     desktop/crystal-dock/nizho-one-dock.patch desktop/crystal-dock/nizho-fit.patch desktop/crystal-dock/nizho-metal.patch desktop/crystal-dock/nizho-sharp.patch desktop/crystal-dock/build-rpm.sh \
     scripts/retry.sh /build/
COPY system/build/ /part/
ARG NIZHO_BREAK=
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked sh /build/build-rpm.sh fetch
# When a patch no longer fits, /out has a note instead of the package, and the image takes Fedora's own dock.
RUN sh /part/nizho-part make dock /out /build/nizho-look.patch -- sh /build/build-rpm.sh build /out

# Stage 2b2: the Ribbon Dock (desktop/nizho-ribbon-dock/), a Qt Quick layer-shell dock.
# The QML ships as files and is read from /usr/share/nizho-ribbon-dock/qml; its default
# launchers come from the same list Classic's skel config carries.
FROM docker.io/library/fedora:${FEDORA_VERSION} AS ribbon-builder
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q cmake ninja-build gcc-c++ qt6-qtbase-devel qt6-qtdeclarative-devel qt6-qtsvg-devel layer-shell-qt-devel kf6-kglobalaccel-devel libpng-devel
COPY desktop/nizho-ribbon-dock/ /build-ribbon/
COPY system/build/ /part/
ARG NIZHO_BREAK=
RUN sh /part/nizho-part make ribbon-dock /out /build-ribbon/main.cpp -- sh -ec '\
    cmake -G Ninja -S /build-ribbon -B /build-ribbon/out -DCMAKE_BUILD_TYPE=Release \
      -DRIBBON_QML_DIR=/usr/share/nizho-ribbon-dock/qml -DRIBBON_PINS_CONF=/etc/skel/.config/crystal-dock/KDE/panel_1.conf; \
    cmake --build /build-ribbon/out; \
    install -D /build-ribbon/out/nizho-ribbon-dock /out/usr/bin/nizho-ribbon-dock'

# Stage 2c: the format wheel (convert/wheel), a small Qt Quick program that
# waits in the session and shows a ring of formats at the cursor.
FROM public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS wheel-builder
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q cmake gcc-c++ extra-cmake-modules qt6-qtbase-devel qt6-qtdeclarative-devel qt6-qtmultimedia-devel kf6-kglobalaccel-devel kf6-kwindowsystem-devel layer-shell-qt-devel \
    wayland-devel wayland-protocols-devel plasma-wayland-protocols
COPY desktop/nizho-motion/ /build-motion/
COPY convert/wheel/ /build/
# Each program below goes into a folder of its own under /out, which the image takes as it is. One that no longer
# compiles leaves a note there instead, and the image is built without it (system/build/nizho-part).
COPY system/build/ /part/
ARG NIZHO_BREAK=
RUN sh /part/nizho-part make wheel /out/wheel /build/main.cpp -- sh -ec '\
    cmake -S /build -B /build/out -DCMAKE_BUILD_TYPE=Release -DNIZHO_MOTION_DIR=/build-motion; cmake --build /build/out -j"$(nproc)"; \
    install -D /build/out/nizho-wheel /out/wheel/usr/bin/nizho-wheel'
# The edit window (convert/edit): crop, black out, annotate, background, trim, split, beep.
COPY convert/edit/ /build-edit/
RUN sh /part/nizho-part make edit-window /out/edit /build-edit/main.cpp -- sh -ec '\
    cmake -S /build-edit -B /build-edit/out -DCMAKE_BUILD_TYPE=Release -DNIZHO_MOTION_DIR=/build-motion; cmake --build /build-edit/out -j"$(nproc)"; \
    install -D /build-edit/out/nizho-edit /out/edit/usr/bin/nizho-edit'
# Pastes what was picked in the clipboard history, Meta + V; and the copied picture for Crest (desktop/clipboard/).
COPY desktop/clipboard/nizho-paste.c desktop/clipboard/nizho-copied.c desktop/clipboard/build.sh /build-paste/
RUN sh /part/nizho-part make paste-program /out/paste /build-paste/nizho-paste.c -- sh -ec '\
    mkdir -p /out/paste/usr/libexec; sh /build-paste/build.sh /out/paste/usr/libexec/nizho-paste'
# The lock screen's wait after five wrong passwords (desktop/lockscreen/pam_nizho_lock_wait.c), a part of its lock screen.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q pam-devel
COPY desktop/lockscreen/pam_nizho_lock_wait.c desktop/lockscreen/build.sh /build-lock/
RUN sh /part/nizho-part make lockscreen /out/lock-wait /build-lock/pam_nizho_lock_wait.c -- sh -ec '\
    mkdir -p /out/lock-wait/usr/lib64/security; sh /build-lock/build.sh /out/lock-wait/usr/lib64/security/pam_nizho_lock_wait.so'
# The wallpaper at once, until Plasma's desktop has loaded (desktop/first-picture/).
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q libjpeg-turbo-devel libpng-devel
COPY desktop/first-picture/ /build-first/
RUN sh /part/nizho-part make first-picture /out/first /build-first/nizho-first-picture.c -- sh -ec '\
    mkdir -p /out/first/usr/libexec; sh /build-first/build.sh /out/first/usr/libexec/nizho-first-picture'
# Crest, the tab at the top edge of each screen (desktop/nizho-crest). QML is read from /usr/share/nizho-crest/qml at run time.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q qt6-qtsvg-devel
COPY desktop/nizho-crest/ /build-crest/
RUN sh /part/nizho-part make crest /out/crest /build-crest/main.cpp -- sh -ec '\
    cmake -S /build-crest -B /build-crest/out -DCMAKE_BUILD_TYPE=Release -DCREST_QML_DIR=/usr/share/nizho-crest/qml; cmake --build /build-crest/out -j"$(nproc)"; \
    install -D /build-crest/out/nizho-crest /out/crest/usr/bin/nizho-crest'
# The picture of the screen saver (desktop/screen-saver); nizho-screen-saver decides when it may show.
# Its shaders are committed built: qsb must be able to read them with this Fedora's Qt.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q libkscreen-devel qt6-qtshadertools
COPY desktop/screen-saver/ /build-saver/
RUN for f in field faces final; do qsb-qt6 -d /build-saver/$f.frag.qsb | grep -q 'Stage: Fragment' || exit 1; done && \
    cmake -S /build-saver -B /build-saver/out -DCMAKE_BUILD_TYPE=Release && cmake --build /build-saver/out -j"$(nproc)"

# Stage 2c2: two KWin binary plugins, the touchpad gestures (desktop/kwin-gestures/) and Crest at the
# top edge (desktop/kwin-crest-edge/).
# KWin loads binary plugins only when built for its exact release, so the version of
# kwin-devel used here is written down and the final stage leaves the plugins out
# if its kwin differs. One that no longer compiles or loads is left out too (system/build/nizho-part).
FROM public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS gestures-builder
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q kwin-devel extra-cmake-modules qt6-qtbase-devel qt6-qtdeclarative-devel kf6-kconfig-devel kf6-kcoreaddons-devel kf6-kglobalaccel-devel kf6-kwindowsystem-devel wayland-devel libepoxy-devel libdrm-devel vulkan-headers cmake gcc-c++
COPY desktop/kwin-gestures/ /build-gestures/
COPY system/build/ /part/
ARG NIZHO_BREAK=
RUN rpm -q kwin-devel --qf '%{VERSION}-%{RELEASE}' > /kwin-version
RUN sh /part/nizho-part make swipes /out/swipes /build-gestures/plugin.cpp -- sh -ec '\
    cmake -S /build-gestures -B /build-gestures/out -DCMAKE_BUILD_TYPE=Release; cmake --build /build-gestures/out -j"$(nproc)"; \
    cd /build-gestures/out; ./test_decision; QT_QPA_PLATFORM=offscreen ./check_load ./nizho-gestures.so; \
    install -D -m 755 nizho-gestures.so /out/swipes/usr/lib64/qt6/plugins/kwin/plugins/nizho-gestures.so'
# check_load.cpp is the one of the gestures plugin, so the two folders stay side by side as in the source.
COPY desktop/kwin-crest-edge/ /build-crest-edge/
RUN mkdir /kwin-gestures && cp /build-gestures/check_load.cpp /kwin-gestures/ && \
    sh /part/nizho-part make crest-edge /out/crest-edge /build-crest-edge/plugin.cpp -- sh -ec '\
    cmake -S /build-crest-edge -B /build-crest-edge/out -DCMAKE_BUILD_TYPE=Release; cmake --build /build-crest-edge/out -j"$(nproc)"; \
    cd /build-crest-edge/out; ./test_push; QT_QPA_PLATFORM=offscreen ./check_load ./nizho-crest-edge.so; \
    install -D -m 755 nizho-crest-edge.so /out/crest-edge/usr/lib64/qt6/plugins/kwin/plugins/nizho-crest-edge.so'

# Stage 2d: VARA, version control (github.com/thulasiramk-2310/vara), built
# from its v0.4.4 release, with the web files of its Hub. The checkout must be
# exactly the release commit, so a moved tag fails the build instead of
# changing what ships. Pure Go, static.
FROM public.ecr.aws/docker/library/golang:alpine AS vara-builder
RUN apk add --no-cache git
ARG VARA_TAG=v0.4.4
ARG VARA_COMMIT=33098ed279a8bb731a049f2512f0ef04836058fb
RUN git clone --quiet --depth 1 --branch "$VARA_TAG" https://github.com/thulasiramk-2310/vara /src && \
    test "$(git -C /src rev-parse HEAD)" = "$VARA_COMMIT" && \
    cd /src && CGO_ENABLED=0 go build -trimpath -ldflags "-s -w -X main.version=${VARA_TAG#v}" -o /out/vara ./cmd/vara && \
    cp -r /src/web /out/hub && rm -f /out/hub/README.md

# The Dot style's icons: rounded monochrome tiles (desktop/nizho-icons-dot/make-dot-icons.py) from vendored pixelarticons
# glyphs (MIT), as two icon themes. Only python3 is needed. No Firefox/Mozilla name and no symlink may appear.
FROM docker.io/library/fedora:${FEDORA_VERSION} AS dot-icons-builder
RUN dnf install -y -q --setopt=retries=25 python3
COPY desktop/nizho-icons-dot/ /src/
RUN python3 -I /src/make-dot-icons.py /src/glyphs /src/icons.tsv /out && \
    test -f /out/Nizho-Dot/scalable/apps/nizho-settings.svg && test -f /out/Nizho-Dot-Dark/scalable/apps/nizho-settings.svg && \
    ! find /out \( -iname '*firefox*' -o -iname 'org.mozilla*' \) | grep -q . && [ -z "$(find /out -type l)" ]

# App Library's list of apps that Fedora has and Flathub has not (scripts/make-fedora-apps.py). appstream-data itself is not
# in the image: it is ten times the size. dnf is asked twice: for the files of each app's package, then for those of the
# packages they need. That tells the apps apart that need the system itself.
# On a day when Fedora or Flathub does not answer, /out has a note instead, and the image is built without the list.
FROM public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS fedora-apps-builder
RUN dnf install -y -q --setopt=retries=25 python3 curl findutils
COPY scripts/make-fedora-apps.py /src/make-fedora-apps.py
COPY system/build/ /part/
ARG NIZHO_BREAK=
RUN sh /part/nizho-part make fedora-apps /out /src/make-fedora-apps.py -- bash -euo pipefail -c '\
    dnf install -y -q --setopt=retries=25 appstream-data; data=/usr/share/swcatalog; \
    make() { python3 -I /src/make-fedora-apps.py "$@"; }; \
    ask() { xargs -r -d "\n" dnf -q repoquery --setopt=retries=25 --latest-limit=1 --arch x86_64,noarch \
        --qf "P %{name} %{sourcerpm}\n%{files}\n==requires\n%{requires}\n"; }; \
    make packages $data/xml/fedora.xml.gz | ask > /tmp/files; \
    make siblings /tmp/files > /tmp/siblings; ask < /tmp/siblings >> /tmp/files; \
    curl -fsS --retry 8 --retry-all-errors --connect-timeout 30 --max-time 600 -o /tmp/flathub.xml.gz \
        https://dl.flathub.org/repo/appstream/x86_64/appstream.xml.gz; \
    make make $data /tmp/flathub.xml.gz /tmp/files "$(rpm -E %fedora)" /out'

# Staging stages for the small, often-edited files and the built binaries,
# laid out at their final paths. Each COPY into the 11 GB bootc image costs
# about a minute and a half (the layer diff walks the whole image), so the
# final stage takes each tree in ONE step instead of ~35. COPY into an empty
# stage is near-instant.
# Stage 2f: the start menu's pictures, drawn once for each of three screen sizes (make-theme.py). It
# needs the variable Inter font; none of these tools ship.
FROM public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS grub-theme-builder
RUN dnf install -y -q --setopt=retries=25 grub2-tools-extra python3-pillow python3-numpy librsvg2-tools rsms-inter-vf-fonts fontconfig
COPY desktop/grub-theme-nizho/ /src/
COPY desktop/wallpapers/ribbon-dark.png /ribbon-dark.png
RUN python3 /src/make-theme.py /src /ribbon-dark.png /out && \
    for s in 720 1080 1440; do ls /out/$s/theme-2.txt /out/$s/theme-5.txt /out/$s/sans.pf2 /out/$s/background.png /out/$s/on_c.png /out/$s/off_c.png /out/$s/icons/nizho.png || exit 1; done

# The boot splash ("Ribbon lands"): make-assets.py cuts logo-src.png into its three parts and draws
# the opening (the ribbon flying onto the stones) as frames, plus the name, line and prompt
# pieces. Only its output goes into the image.
FROM public.ecr.aws/docker/library/fedora:${FEDORA_VERSION} AS plymouth-builder
RUN dnf install -y -q --setopt=retries=25 python3-pillow python3-numpy rsms-inter-fonts fontconfig
COPY desktop/plymouth-theme-nizho/ /src/
RUN python3 /src/make-assets.py /src /out && \
    ls /out/nizho.script /out/nizho.plymouth /out/a0.png /out/g0.png /out/l4.png \
       /out/entry.png /out/dot.png /out/bar.png /out/barback.png \
       /out/lineL.png /out/lineR.png /out/o0.png /out/s0.png /out/s27.png /out/a152.png && \
    ! grep -q '@FRAMES@' /out/nizho.script

# The Dot style's wallpapers: the two ribbons drawn as round dots (desktop/wallpapers/make-dot.py), one picture per
# screen shape, as KDE wallpaper packages. Only Pillow is needed. Each package must hold exactly 8 jpg and no symlink.
FROM docker.io/library/fedora:${FEDORA_VERSION} AS dot-wallpaper-builder
RUN dnf install -y -q --setopt=retries=25 python3-pillow
COPY desktop/wallpapers/make-dot.py /src/make-dot.py
RUN for look in Light Dark; do \
      l=$(echo $look | tr A-Z a-z); d=/out/Nizho-Dot-$look; \
      python3 -I /src/make-dot.py $d/contents/images $l && \
      printf '{"KPlugin":{"Id":"Nizho-Dot-%s","Name":"Nizho Dot %s","License":"GPL-3.0-or-later","Authors":[{"Name":"Nizho"}]}}\n' "$look" "$look" > $d/metadata.json && \
      [ "$(find $d/contents/images -maxdepth 1 -name '*.jpg' | wc -l)" = 8 ] && [ -z "$(find $d -type l)" ] || { echo "wallpaper package Nizho-Dot-$look: want exactly 8 jpg and no symlink" >&2; exit 1; }; \
    done

FROM scratch AS files
COPY --from=dot-wallpaper-builder /out/ /usr/share/wallpapers/
COPY --from=archon-builder /archon/target/release/archon /usr/bin/archon
COPY --from=archon-builder /service/target/release/nizho-archon-service /usr/libexec/nizho-archon-service
COPY archon-service/archon-service.service /usr/lib/systemd/system/archon-service.service
COPY archon-service/org.nizho.Archon1.conf /usr/share/dbus-1/system.d/org.nizho.Archon1.conf
COPY archon-service/org.nizho.Archon1.service /usr/share/dbus-1/system-services/org.nizho.Archon1.service
COPY archon-service/org.nizho.archon.policy /usr/share/polkit-1/actions/org.nizho.archon.policy
COPY archon-service/nizho-archon.conf /usr/lib/tmpfiles.d/nizho-archon.conf
COPY integrations/archon/source-revision /usr/share/nizho/archon-source-revision
COPY integrations/archon/source-tag /usr/share/nizho/archon-source-tag
COPY integrations/archon/flathub.flatpakrepo /usr/share/nizho/flathub.flatpakrepo
COPY system/firewalld/nizho.xml /usr/lib/firewalld/zones/nizho.xml
COPY system/firewalld/nizho-home.xml /usr/lib/firewalld/zones/nizho-home.xml
COPY system/firewalld/policies/nizho-away-quiet.xml /usr/lib/firewalld/policies/nizho-away-quiet.xml
# A hotspot: guests reach DHCP and DNS here and nothing else; and its name is not the login name.
COPY system/firewalld/nm-shared.xml /etc/firewalld/zones/nm-shared.xml
COPY system/plasma-nm /etc/xdg/plasma-nm
COPY system/kernel/10-nizho-hardening.toml /usr/lib/bootc/kargs.d/10-nizho-hardening.toml
COPY system/kernel/60-nizho-hardening.conf /usr/lib/sysctl.d/60-nizho-hardening.conf
COPY system/kernel/20-nizho-recovery.toml /usr/lib/bootc/kargs.d/20-nizho-recovery.toml
# Battery settings (docs/PERFORMANCE.md); the RUN after "COPY --from=files" switches tuned-ppd over.
COPY system/kernel/30-nizho-battery.toml /usr/lib/bootc/kargs.d/30-nizho-battery.toml
COPY system/kernel/70-nizho-battery.conf /usr/lib/sysctl.d/70-nizho-battery.conf
COPY system/tuned/nizho-balanced-battery/tuned.conf /usr/lib/tuned/profiles/nizho-balanced-battery/tuned.conf
COPY system/tuned/nizho-powersave/tuned.conf /usr/lib/tuned/profiles/nizho-powersave/tuned.conf
COPY system/nizho-arm-boot-counter /usr/libexec/nizho-arm-boot-counter
COPY system/nizho-phone-link /usr/libexec/nizho-phone-link
COPY system/polkit/org.nizho.phone-link.policy /usr/share/polkit-1/actions/org.nizho.phone-link.policy
COPY system/nizho-home-network /usr/libexec/nizho-home-network
COPY system/systemd/nizho-home-watch.service /usr/lib/systemd/system/nizho-home-watch.service
COPY system/polkit/org.nizho.home-network.policy /usr/share/polkit-1/actions/org.nizho.home-network.policy
# Phone Transfer: opens one port on the firewall for the file being sent (nizho-shell/nizho-send).
COPY system/nizho-send-port /usr/libexec/nizho-send-port
COPY system/polkit/org.nizho.send-port.policy /usr/share/polkit-1/actions/org.nizho.send-port.policy
COPY system/nizho-remote-login /usr/libexec/nizho-remote-login
COPY system/polkit/org.nizho.remote-login.policy /usr/share/polkit-1/actions/org.nizho.remote-login.policy
# What is typed at start: the disk PIN alone or a password too (Settings), and how the disk is opened (setup, Settings).
COPY system/nizho-sign-in /usr/libexec/nizho-sign-in
COPY system/polkit/org.nizho.sign-in.policy /usr/share/polkit-1/actions/org.nizho.sign-in.policy
COPY system/systemd/nizho-disk-unlock.service /usr/lib/systemd/system/nizho-disk-unlock.service
# Hotspot: the root helper that lists devices and stops an address, its polkit action, the session-bus
# file that starts /usr/bin/nizho-hotspot on demand, and the dispatcher script (in no-wait.d, linked
# below) with the unit it starts, which runs the helper when a Wi-Fi card goes up or down.
# Nothing on screen offers it yet (hotspotOffered in the menu's main.qml).
COPY system/nizho-hotspot-devices /usr/libexec/nizho-hotspot-devices
COPY system/polkit/org.nizho.hotspot-devices.policy /usr/share/polkit-1/actions/org.nizho.hotspot-devices.policy
COPY system/dbus-1-org.nizho.Hotspot.service /usr/share/dbus-1/services/org.nizho.Hotspot.service
COPY system/NetworkManager/50-nizho-hotspot /usr/lib/NetworkManager/dispatcher.d/no-wait.d/50-nizho-hotspot
COPY system/systemd/nizho-hotspot-rules.service /usr/lib/systemd/system/nizho-hotspot-rules.service
COPY system/NetworkManager/60-nizho-home /usr/lib/NetworkManager/dispatcher.d/no-wait.d/60-nizho-home
COPY system/NetworkManager/70-nizho-recheck /usr/lib/NetworkManager/dispatcher.d/no-wait.d/70-nizho-recheck
COPY system/nizho-stale-trigger-check /usr/libexec/nizho-stale-trigger-check
COPY --chmod=755 system/nizho-fallback-guard /usr/libexec/nizho-fallback-guard
COPY --chmod=755 system/nizho-picture-guard /usr/libexec/nizho-picture-guard
COPY system/nizho-kalendarac-if-used /usr/libexec/nizho-kalendarac-if-used
# How the bar widgets start programs: apps in a systemd unit of their own, short commands time-limited
# with capped output, so nothing a program prints piles up inside plasmashell (system/nizho-shell-run).
COPY system/nizho-shell-run /usr/libexec/nizho-shell-run
# Second line only: a ceiling on plasmashell, so a fault there ends in a restart of the bar and not in a
# full machine (system/systemd/plasmashell/50-nizho-memory.conf).
COPY system/systemd/plasmashell/50-nizho-memory.conf /usr/lib/systemd/user/plasma-plasmashell.service.d/50-nizho-memory.conf
# Old crashes are not read again at every sign-in; one that still waits to be shown is (the file says more).
COPY system/systemd/drkonqi-pickup/50-nizho-waiting-only.conf /usr/lib/systemd/user/drkonqi-coredump-pickup.service.d/50-nizho-waiting-only.conf
# Plasma sources this before KWin starts: no on-screen keyboard process without a touchscreen,
# unless the user turned it on (Virtual Keyboard in System Settings). Stays installed.
COPY system/plasma-env/nizho-virtual-keyboard.sh /etc/xdg/plasma-workspace/env/nizho-virtual-keyboard.sh
COPY system/autostart/nizho-privacy-dots.desktop /etc/xdg/autostart/nizho-privacy-dots.desktop
# Which dock starts is decided by the user services below (nizho-dock-switch); this entry stays as an application
# file so the dock keeps its Wayland interfaces, but it no longer autostarts.
COPY desktop/crystal-dock/nizho-dock.desktop /usr/share/applications/nizho-dock.desktop
COPY desktop/nizho-ribbon-dock/org.nizho.ribbon-dock.desktop /usr/share/applications/org.nizho.ribbon-dock.desktop
COPY desktop/nizho-ribbon-dock/qml/ /usr/share/nizho-ribbon-dock/qml/
COPY desktop/nizho-ribbon-dock/assets/ /usr/share/nizho-ribbon-dock/assets/
COPY desktop/crystal-dock/nizho-dock-start /usr/libexec/nizho-dock-start
# Meta+D: KDE's own Show Desktop hides the dock too, so a small KWin script minimizes the windows instead,
# and a login step hands it the key.
COPY desktop/kwin-scripts/nizho-showdesktop /usr/share/kwin/scripts/nizho-showdesktop
COPY desktop/kwin-scripts/nizho-showdesktop-keys /usr/libexec/nizho-showdesktop-keys
# The app in front gets a larger share of the processor and disk when apps compete: a KWin script reports the
# window in front, nizho-priority marks its cgroup, uresourced does the weighting.
COPY desktop/kwin-scripts/nizho-focus /usr/share/kwin/scripts/nizho-focus
COPY system/systemd/nizho-priority.service /usr/lib/systemd/user/nizho-priority.service
COPY system/dbus-1-org.nizho.Priority.service /usr/share/dbus-1/services/org.nizho.Priority.service
# The screen saver: nizho-priority starts this unit after the chosen time without use, while plugged in. Never enabled by itself.
COPY system/systemd/nizho-screen-saver.service /usr/lib/systemd/user/nizho-screen-saver.service
COPY desktop/screen-saver/fullscreen.js /usr/share/nizho/screen-saver/fullscreen.js
COPY system/autostart/nizho-showdesktop-keys.desktop /etc/xdg/autostart/nizho-showdesktop-keys.desktop
# A browser whose graphics process is stuck freezes with all its tabs, and KDE only offers to end the whole
# browser. Restart just the graphics process instead.
COPY desktop/kwin-scripts/nizho-unstick-helper /usr/libexec/nizho-unstick
COPY desktop/kwin-scripts/nizho-unstick@.service /usr/lib/systemd/user/nizho-unstick@.service
COPY desktop/kwin-scripts/nizho-unstick /usr/share/kwin/scripts/nizho-unstick
# A display scale once for each new screen from its size in the EDID, for screens KWin left at 100%
# (system/nizho-display-scale). Runs at every login, acts once per screen, never blocks login.
COPY system/nizho-display-scale /usr/libexec/nizho-display-scale
# Settings a few Flatpak apps need, given once per person at sign-in through their own overrides and
# never against a choice they made (system/nizho-flatpak-defaults; the list and each cost are in
# system/flatpak-defaults.conf). Today: Brave starts each tab on its own; on the one laptop where Brave
# froze, it has not frozen since (less than a day when this was written).
COPY system/nizho-flatpak-defaults /usr/libexec/nizho-flatpak-defaults
COPY system/flatpak-defaults.conf /usr/share/nizho/flatpak-defaults.conf
# Crest: its QML, the KWin script that reports full-screen windows (on by default), a hidden launcher entry
# for the portal and shortcut ids, the user service that runs it, and the switch that turns it off.
COPY desktop/nizho-crest/qml/ /usr/share/nizho-crest/qml/
COPY desktop/nizho-crest/kwin-script /usr/share/kwin/scripts/nizho-crest-cover
COPY desktop/nizho-crest/org.nizho.crest.desktop /usr/share/applications/org.nizho.crest.desktop
COPY system/systemd/nizho-crest.service /usr/lib/systemd/user/nizho-crest.service
COPY system/nizho-crest-switch /usr/libexec/nizho-crest-switch
COPY system/nizho-crest-timer /usr/libexec/nizho-crest-timer
# Opening a Windows program (.exe, .msi): hands it to Bottles if installed, else explains (system/nizho-windows-app).
COPY system/nizho-windows-app /usr/libexec/nizho-windows-app
# The developer container: compilers and languages in one distrobox container (system/nizho-dev).
COPY system/nizho-dev /usr/bin/nizho-dev
# In an interactive bash, dnf install goes to the developer container instead of failing (system/profile.d/nizho-dnf.sh).
COPY system/profile.d/nizho-dnf.sh /etc/profile.d/nizho-dnf.sh
# Once Python is in that container, python, python3 and pip in an interactive bash all run it (system/profile.d/nizho-python.sh).
COPY system/profile.d/nizho-python.sh /etc/profile.d/nizho-python.sh
# Adding packages to the system image, only when asked: nizho-dev system-add, through pkexec (system/nizho-system-add).
COPY system/nizho-system-add /usr/libexec/nizho-system-add
# Double-clicking a .rpm asks, then installs it into the developer container (system/nizho-open-rpm).
COPY system/nizho-open-rpm /usr/libexec/nizho-open-rpm
# Updates: bootc upgrade, or rpm-ostree upgrade once packages were added to the system (system/nizho-upgrade).
COPY system/nizho-upgrade /usr/libexec/nizho-upgrade
COPY system/polkit/org.nizho.update.policy /usr/share/polkit-1/actions/org.nizho.update.policy
COPY system/autostart/nizho-update-notice.desktop /etc/xdg/autostart/nizho-update-notice.desktop
COPY system/polkit/org.nizho.system-add.policy /usr/share/polkit-1/actions/org.nizho.system-add.policy
# App Library reads its icons from /usr/share/nizho-capsule/icons; its launcher is named "App Library".
COPY --from=applib-builder /applib/icons/ /usr/share/nizho-capsule/icons/
COPY --from=applib-builder /applib/data/org.nizho.capsule.desktop /usr/share/applications/org.nizho.capsule.desktop
COPY system/autostart/nizho-display-scale.desktop /etc/xdg/autostart/nizho-display-scale.desktop
COPY system/autostart/nizho-flatpak-defaults.desktop /etc/xdg/autostart/nizho-flatpak-defaults.desktop
COPY desktop/crystal-dock/panel_1.conf /etc/skel/.config/crystal-dock/KDE/panel_1.conf
COPY desktop/crystal-dock/appearance.conf /etc/skel/.config/crystal-dock/KDE/appearance.conf
COPY desktop/crystal-dock/panel_1.conf /etc/skel/.config/crystal-dock/generic/panel_1.conf
COPY desktop/crystal-dock/appearance.conf /etc/skel/.config/crystal-dock/generic/appearance.conf
COPY system/nizho-rtc-mode /usr/libexec/nizho-rtc-mode
COPY system/systemd/nizho-rtc-mode.service /usr/lib/systemd/system/nizho-rtc-mode.service
COPY --chmod=755 system/nizho-braille-key /usr/libexec/nizho-braille-key
COPY system/systemd/nizho-braille-key.service /usr/lib/systemd/system/nizho-braille-key.service
# A USB braille display starts brltty while it is plugged in and someone uses the desktop (the rules file says which,
# and why not all).
COPY system/udev/72-nizho-braille.rules /usr/lib/udev/rules.d/72-nizho-braille.rules
COPY system/systemd/nizho-braille@.service /usr/lib/systemd/system/nizho-braille@.service
COPY system/tmpfiles/nizho-braille.conf /usr/lib/tmpfiles.d/nizho-braille.conf
COPY --chmod=755 system/nizho-braille-session /usr/libexec/nizho-braille-session
COPY system/nizho-hide-system-image /usr/libexec/nizho-hide-system-image
COPY system/systemd/nizho-hide-system-image.service /usr/lib/systemd/system/nizho-hide-system-image.service
# Each boot: warn (file in /run for the Updates app, and the journal) when this
# computer follows an image other than ghcr.io/nizho-os/nizho, for example
# because the installer's `bootc switch` step failed. Reports only.
COPY system/nizho-image-ref-check /usr/libexec/nizho-image-ref-check
COPY system/systemd/nizho-image-ref-check.service /usr/lib/systemd/system/nizho-image-ref-check.service
COPY system/nizho-dns-after-clock /usr/libexec/nizho-dns-after-clock
COPY system/systemd/nizho-dns-after-clock.service /usr/lib/systemd/system/nizho-dns-after-clock.service
COPY system/systemd/nizho-remote-login-resume.service /usr/lib/systemd/system/nizho-remote-login-resume.service
COPY system/tmpfiles/nizho-nizhosetup.conf /usr/lib/tmpfiles.d/nizho-nizhosetup.conf
COPY system/tmpfiles/nizho-state.conf /usr/lib/tmpfiles.d/nizho-state.conf
COPY system/speakers/hp-8dcd.conf /usr/share/nizho/speakers/hp-8dcd.conf
COPY system/speakers/nizho-speakers-hp-8dcd.service /usr/lib/systemd/user/nizho-speakers-hp-8dcd.service
COPY system/wireplumber/50-nizho-first-volume.conf /usr/share/wireplumber/wireplumber.conf.d/50-nizho-first-volume.conf
COPY --chmod=755 system/nizho-sleep-again /usr/libexec/nizho-sleep-again
COPY system/systemd/nizho-sleep-again.service /usr/lib/systemd/system/nizho-sleep-again.service
COPY system/systemd/systemd-suspend.service.d/50-nizho-sleep-again.conf /usr/lib/systemd/system/systemd-suspend.service.d/50-nizho-sleep-again.conf
COPY system/systemd/systemd-suspend.service.d/60-nizho-clock.conf /usr/lib/systemd/system/systemd-suspend.service.d/60-nizho-clock.conf
# The logo stays until the desktop draws: no black screen in between.
COPY system/systemd/sddm.service.d/10-nizho-keep-logo.conf /usr/lib/systemd/system/sddm.service.d/10-nizho-keep-logo.conf
COPY system/systemd/nizho-logo-end.service /usr/lib/systemd/system/nizho-logo-end.service
COPY system/nizho-logo-end /usr/libexec/nizho-logo-end
COPY system/systemd/nizho-logo-ahead.service /usr/lib/systemd/system/nizho-logo-ahead.service
COPY system/systemd/plymouth-reboot.service.d/10-nizho-first.conf /usr/lib/systemd/system/plymouth-reboot.service.d/10-nizho-first.conf
COPY system/systemd/plymouth-reboot.service.d/10-nizho-first.conf /usr/lib/systemd/system/plymouth-poweroff.service.d/10-nizho-first.conf
COPY system/systemd/sleep.conf.d/10-nizho-one-try.conf /usr/lib/systemd/sleep.conf.d/10-nizho-one-try.conf
COPY system/systemd/user@.service.d/50-nizho-stop.conf /usr/lib/systemd/system/user@.service.d/50-nizho-stop.conf
# When KWin cannot show a picture: offers basic graphics on a text console (system/nizho-picture-guard).
COPY system/systemd/nizho-picture-guard@.service /usr/lib/systemd/system/nizho-picture-guard@.service
COPY system/systemd/user@.service.d/60-nizho-picture-guard.conf /usr/lib/systemd/system/user@.service.d/60-nizho-picture-guard.conf
COPY system/systemd/greenboot-healthcheck.service.d/10-nizho-stale-trigger.conf /usr/lib/systemd/system/greenboot-healthcheck.service.d/10-nizho-stale-trigger.conf
COPY system/systemd/greenboot-set-rollback-trigger.service.d/10-nizho-stop-at-shutdown.conf /usr/lib/systemd/system/greenboot-set-rollback-trigger.service.d/10-nizho-stop-at-shutdown.conf
COPY system/systemd/10-nizho-low-memory.preset /usr/lib/systemd/system-preset/10-nizho-low-memory.preset
COPY system/udev/90-nizho-modemmanager.rules /usr/lib/udev/rules.d/90-nizho-modemmanager.rules
# USB serial boards (Arduino, ESP32): the person logged in at the computer may open the port (uaccess, no group).
COPY system/udev/70-nizho-serial.rules /usr/lib/udev/rules.d/70-nizho-serial.rules
# A second NVIDIA card that no driver runs may sleep.
COPY system/udev/81-nizho-unused-nvidia.rules /usr/lib/udev/rules.d/81-nizho-unused-nvidia.rules
COPY system/zram/60-nizho-low-memory.conf /usr/lib/systemd/zram-generator.conf.d/60-nizho-low-memory.conf
COPY system/systemd/plocate-updatedb.service.d/10-nizho-ac-power.conf /usr/lib/systemd/system/plocate-updatedb.service.d/10-nizho-ac-power.conf
COPY system/zram/61-nizho-zram-vm.conf /usr/lib/sysctl.d/61-nizho-zram-vm.conf
# Crash dumps: one dump is cut off at 2 GiB while it is written and old ones are deleted to keep space
# free. With systemd's defaults (32G) one crashing browser process filled a disk; the file says how each
# setting works. A RUN after "COPY --from=files" checks that systemd reads these values.
COPY system/coredump/50-nizho-limits.conf /usr/lib/systemd/coredump.conf.d/50-nizho-limits.conf
# The computer's name is not sent in DHCP requests, on saved and new networks (the file says how, and
# what stops working: the router no longer knows the computer by name).
COPY system/NetworkManager/10-nizho-no-dhcp-hostname.conf /usr/lib/NetworkManager/conf.d/10-nizho-no-dhcp-hostname.conf
# The identifier in DHCPv6 requests is made from the card's current (made-up) address instead of the
# machine ID, so it is not the same on every network (the file quotes the source and says what changes).
COPY system/NetworkManager/11-nizho-dhcp6-id.conf /usr/lib/NetworkManager/conf.d/11-nizho-dhcp6-id.conf
# Gentler background updates: idle priority; skipped below 40 % battery, on battery for up to 3 days and on a
# metered network for up to 14 days after the last download (system/nizho-update-gate).
COPY system/nizho-update-gate /usr/libexec/nizho-update-gate
COPY system/systemd/bootc-fetch-apply-updates.service.d/20-nizho-update-gate.conf /usr/lib/systemd/system/bootc-fetch-apply-updates.service.d/20-nizho-update-gate.conf
# Nizho's own greenboot checks. required.d: the login screen and the privacy daemon
# run (a failure counts toward going back to the previous version). wanted.d: a
# display, NetworkManager and firewalld (reported only). greenboot (0.16.4 when this was written, 0.16.6 in Fedora 44 now) reads
# /usr/lib/greenboot and /etc/greenboot; /usr/lib is used so the checks always
# match the image. See docs/RECOVERY.md and scripts/test-greenboot-checks.py.
COPY system/greenboot/check/ /usr/lib/greenboot/check/
COPY system/greenboot/nizho-greenboot-unit-check /usr/libexec/nizho-greenboot-unit-check
COPY system/greenboot/green.d/ /usr/lib/greenboot/green.d/
COPY system/greenboot/red.d/ /usr/lib/greenboot/red.d/
COPY system/nizho-apply-look /usr/libexec/nizho-apply-look
COPY system/nizho-look-button /usr/libexec/nizho-look-button
COPY system/nizho-wallpaper /usr/libexec/nizho-wallpaper
COPY system/nizho-wallpaper-still /usr/libexec/nizho-wallpaper-still
COPY system/plasma-env/nizho-wallpaper.sh /etc/xdg/plasma-workspace/env/nizho-wallpaper.sh
COPY convert/nizho-convert /usr/bin/nizho-convert
COPY convert/tmpfiles/nizho-convert.conf /usr/share/user-tmpfiles.d/nizho-convert.conf
COPY apps/nizho-install /usr/bin/nizho
COPY apps/apps.json /usr/share/nizho/apps.json
COPY apps/first-apps.json /usr/share/nizho/first-apps.json
COPY apps/first-apps-icons/ /usr/share/nizho/first-apps-icons/
COPY apps/first-apps-licences/ /usr/share/licenses/nizho-first-apps/
# nizho-backup: encrypted backups of your files, to a drive you choose. nizho-import brings
# personal files in from a Windows or macOS drive. nizho-hwreport prints a privacy-first
# hardware report for testers. None of them send anything over the network. This stage is
# FROM scratch, so it can only hold COPY lines; restic and the timer are set up in the final stage.
COPY backup/nizho-backup /usr/bin/nizho-backup
COPY system/systemd/nizho-backup.service /usr/lib/systemd/user/nizho-backup.service
COPY system/systemd/nizho-backup.timer /usr/lib/systemd/user/nizho-backup.timer
# App updates: a daily user timer runs nizho-app-update (system/nizho-app-update), which updates the user's
# Flatpak apps on mains power and an unmetered network unless Settings turned it off.
COPY system/systemd/nizho-app-update.service /usr/lib/systemd/user/nizho-app-update.service
COPY system/systemd/nizho-app-update.timer /usr/lib/systemd/user/nizho-app-update.timer
COPY system/nizho-app-update /usr/libexec/nizho-app-update
COPY system/nizho-app-update-perms /usr/libexec/nizho-app-update-perms
# Meeting mode: an agent that Settings starts and stops (system/systemd/nizho-meeting.service).
COPY system/systemd/nizho-meeting.service /usr/lib/systemd/user/nizho-meeting.service
# Meeting mode: update and upkeep jobs that have not started wait while it is on (system/nizho-meeting-wait).
# Left out on purpose: nizho-bootc-status, systemd-tmpfiles-clean, grub-boot-success, greenboot, unbound-anchor.
COPY system/nizho-meeting-wait /usr/libexec/nizho-meeting-wait
COPY system/systemd/meeting-gate/50-nizho-meeting-update.conf /usr/lib/systemd/system/bootc-fetch-apply-updates.service.d/50-nizho-meeting.conf
COPY system/systemd/meeting-gate/50-nizho-meeting.conf /usr/lib/systemd/system/fstrim.service.d/50-nizho-meeting.conf
COPY system/systemd/meeting-gate/50-nizho-meeting.conf /usr/lib/systemd/system/logrotate.service.d/50-nizho-meeting.conf
COPY system/systemd/meeting-gate/50-nizho-meeting.conf /usr/lib/systemd/system/plocate-updatedb.service.d/50-nizho-meeting.conf
COPY system/systemd/meeting-gate/50-nizho-meeting.conf /usr/lib/systemd/system/raid-check.service.d/50-nizho-meeting.conf
COPY system/systemd/meeting-gate/50-nizho-meeting.conf /usr/lib/systemd/system/rpm-ostree-countme.service.d/50-nizho-meeting.conf
COPY system/systemd/meeting-gate/50-nizho-meeting-user.conf /usr/lib/systemd/user/nizho-backup.service.d/50-nizho-meeting.conf
COPY system/systemd/meeting-gate/50-nizho-meeting-user.conf /usr/lib/systemd/user/nizho-app-update.service.d/50-nizho-meeting.conf
COPY import/nizho-import /usr/bin/nizho-import
COPY hardware/nizho-hwreport /usr/bin/nizho-hwreport
COPY convert/menus/ /usr/share/kio/servicemenus/
COPY convert/nizho-convert-pdf.desktop /usr/share/kio/servicemenus/nizho-convert-pdf.desktop
COPY convert/nizho-convert-office.desktop /usr/share/kio/servicemenus/nizho-convert-office.desktop
COPY convert/nizho-convert-text.desktop /usr/share/kio/servicemenus/nizho-convert-text.desktop
COPY convert/nizho-smaller.desktop /usr/share/kio/servicemenus/nizho-smaller.desktop
COPY convert/nizho-zip.desktop /usr/share/kio/servicemenus/nizho-zip.desktop
COPY convert/nizho-wheel-servicemenu.desktop /usr/share/kio/servicemenus/nizho-wheel.desktop
COPY convert/nizho-wheel-edit-servicemenu.desktop /usr/share/kio/servicemenus/nizho-wheel-edit.desktop
COPY convert/nizho-clean.desktop /usr/share/kio/servicemenus/nizho-clean.desktop
COPY convert/nizho-edit-image.desktop /usr/share/kio/servicemenus/nizho-edit-image.desktop
COPY convert/nizho-edit-pdf.desktop /usr/share/kio/servicemenus/nizho-edit-pdf.desktop
COPY convert/nizho-edit-pdf-merge.desktop /usr/share/kio/servicemenus/nizho-edit-pdf-merge.desktop
COPY convert/nizho-edit-media.desktop /usr/share/kio/servicemenus/nizho-edit-media.desktop
COPY convert/nizho-edit-video.desktop /usr/share/kio/servicemenus/nizho-edit-video.desktop
COPY convert/nizho-edit-media-join.desktop /usr/share/kio/servicemenus/nizho-edit-media-join.desktop
COPY desktop/servicemenus/nizho-send-phone.desktop /usr/share/kio/servicemenus/nizho-send-phone.desktop
COPY convert/org.nizho.edit.desktop /usr/share/applications/org.nizho.edit.desktop
COPY convert/org.nizho.wheel.desktop /usr/share/applications/org.nizho.wheel.desktop
COPY desktop/clipboard/org.nizho.paste.desktop /usr/share/applications/org.nizho.paste.desktop
COPY convert/nizho-wheel-autostart.desktop /etc/xdg/autostart/nizho-wheel.desktop
COPY system/systemd/vara-hub.service /usr/lib/systemd/user/vara-hub.service
COPY desktop/plasma-style/panel /usr/share/plasma/desktoptheme/nizho-dark
COPY desktop/plasma-style/panel /usr/share/plasma/desktoptheme/nizho-light
COPY desktop/plasma-style/text-colours.py /tmp/text-colours.py
COPY nizhod/org.nizho.nizhod.policy /usr/share/polkit-1/actions/org.nizho.nizhod.policy
COPY system/nizho-firefox /usr/bin/firefox-sandbox
# Fedora's own Firefox launcher (rpms/firefox f44, org.mozilla.firefox.desktop)
# with one more action, "New private session, nothing saved". It replaces the
# packaged copy because the files stage is copied in after Firefox is installed.
COPY system/org.mozilla.firefox.desktop /usr/share/applications/org.mozilla.firefox.desktop
# The browser's name in the desktop's questions; without these they show its app id.
COPY system/org.nizho.SandboxedFirefox.desktop /usr/share/applications/org.nizho.SandboxedFirefox.desktop
COPY system/org.nizho.SandboxedFirefox.Private.desktop /usr/share/applications/org.nizho.SandboxedFirefox.Private.desktop
COPY nizhod/nizhod.service /usr/lib/systemd/system/nizhod.service
COPY nizhod/nizhod.toml /etc/nizhod/nizhod.toml
# What nizhod sets, also for the time before its first check: the resolver and the network start before it,
# and a live session starts new every time. nizhod's own resolver file in /etc has the same name, so it
# replaces this one. The IPv6 file has the lowest number, so a file in /etc/sysctl.d wins over it.
COPY nizhod/99-nizhod-dot.conf /usr/lib/systemd/resolved.conf.d/99-nizhod-dot.conf
COPY nizhod/00-nizho-ipv6-privacy.conf /usr/lib/sysctl.d/00-nizho-ipv6-privacy.conf
COPY nizhod/org.nizho.nizhod.conf /etc/dbus-1/system.d/org.nizho.nizhod.conf
COPY nizhod/org.nizho.nizhod.service /usr/share/dbus-1/system-services/org.nizho.nizhod.service
COPY nizho-pulse/nizho-pulsed.service /usr/lib/systemd/system/nizho-pulsed.service
COPY nizho-pulse/org.nizho.pulse.conf /etc/dbus-1/system.d/org.nizho.pulse.conf
COPY nizho-pulse/org.nizho.pulse.service /usr/share/dbus-1/system-services/org.nizho.pulse.service
COPY docs/RELIABILITY-NIZHO-PULSE.md /usr/share/doc/nizho/RELIABILITY-NIZHO-PULSE.md
COPY system/firefox-policies.json /usr/lib64/firefox/distribution/policies.json
COPY system/firefox-autoconfig.js /usr/lib64/firefox/defaults/pref/nizho-autoconfig.js
COPY system/firefox-nizho.cfg /usr/lib64/firefox/nizho.cfg
COPY system/pipewire-firefox-names.conf /usr/share/pipewire/pipewire-pulse.conf.d/50-nizho-firefox-names.conf
COPY system/pipewire-no-airplay.conf /usr/share/pipewire/pipewire.conf.d/60-nizho-no-airplay.conf
COPY desktop/fonts/doto/Doto.ttf /usr/share/fonts/nizho-doto/Doto.ttf
COPY desktop/fonts/doto/NizhoDot.ttf /usr/share/fonts/nizho-doto/NizhoDot.ttf
COPY desktop/fonts/doto/OFL.txt /usr/share/licenses/nizho-doto/OFL.txt
COPY desktop/fonts/departure-mono/DepartureMono-Regular.otf /usr/share/fonts/nizho-departure-mono/DepartureMono-Regular.otf
COPY desktop/fonts/departure-mono/OFL.txt /usr/share/licenses/nizho-departure-mono/OFL.txt

FROM scratch AS bins
COPY --from=builder /build/target/x86_64-unknown-linux-musl/release/nizhod /usr/bin/nizhod
COPY --from=builder /nizho-pulse/target/x86_64-unknown-linux-musl/release/nizho-pulsed /usr/bin/nizho-pulsed
COPY --from=shell-builder /build/target/release/nizho-send /usr/bin/nizho-send
COPY --from=shell-builder /build/target/release/nizho-send-page /usr/libexec/nizho-send-page
COPY --from=shell-builder /quick/ /
COPY --from=shell-builder /build/target/release/nizho-update    /usr/bin/nizho-update
COPY --from=shell-builder /build/target/release/nizho-hotkeys   /usr/bin/nizho-hotkeys
COPY --from=applib-builder /applib/target/release/nizho-capsule /usr/bin/nizho-capsule
COPY --from=shell-builder /build/target/release/nizho-settings /usr/bin/nizho-settings-gtk
COPY --from=shell-builder /build/target/release/nizho-welcome  /usr/bin/nizho-welcome
COPY --from=shell-builder /build/target/release/nizho-privacy-tray /usr/bin/nizho-privacy-tray
COPY --from=shell-builder /build/target/release/nizho-meeting /usr/bin/nizho-meeting
COPY --from=shell-builder /build/target/release/nizho-oobe /usr/bin/nizho-oobe
COPY --from=shell-builder /build/target/release/nizho-privacy-dots /usr/bin/nizho-privacy-dots
COPY --from=shell-builder /build/target/release/nizho-priority /usr/bin/nizho-priority
COPY --from=shell-builder /build/target/release/nizho-screen-saver /usr/libexec/nizho-screen-saver
COPY --from=wheel-builder /build-saver/out/nizho-screen-saver-view /usr/libexec/nizho-screen-saver-view
COPY --from=shell-builder /build/target/release/nizho-hotspot /usr/bin/nizho-hotspot
COPY --from=builder /nizho-install/target/x86_64-unknown-linux-musl/release/nizho-install /usr/libexec/nizho-install
COPY --from=shell-builder /build/target/release/nizho-install-ui /usr/bin/nizho-install-ui
COPY nizho-install/org.nizho.install.policy /usr/share/polkit-1/actions/org.nizho.install.policy
# The program, or the note that it could not be built.
COPY --from=wheel-builder /out/wheel/ /
COPY --from=ribbon-builder /out/ /
COPY --from=wheel-builder /out/edit/ /
COPY --from=wheel-builder /out/paste/ /
COPY --from=wheel-builder /out/first/ /
COPY --from=wheel-builder /out/crest/ /
COPY --from=vara-builder /out/vara /usr/bin/vara
COPY --from=vara-builder /out/hub /usr/share/vara/hub

# Stage 3: bootc image
FROM quay.io/fedora/fedora-bootc:${FEDORA_VERSION}

# Every part of ours that changes a file of KDE's or Fedora's, or is built for one exact version of theirs, goes in
# through system/build/nizho-part. When it no longer fits, their own part stays as it is and the image is built
# without ours; Settings and `nizho-upgrade status` say so. What keeps something private or keeps updates working is
# not done that way: there the build stops. docs/LEFT-OUT-PARTS.md has the list.
# NIZHO_BREAK spoils parts on purpose, for a test. Never set on main.
ARG NIZHO_BREAK=

# A newer kernel than this Fedora release has, when system/kernel/newer-kernel.txt names one.
COPY system/kernel/newer-kernel.sh system/kernel/newer-kernel.txt /tmp/
RUN bash /tmp/newer-kernel.sh /tmp/newer-kernel.txt && rm /tmp/newer-kernel.sh /tmp/newer-kernel.txt

RUN mkdir -p /etc/NetworkManager/conf.d && \
    printf '[device]\nwifi.scan-rand-mac-address=yes\n\n[connection]\nwifi.cloned-mac-address=stable-ssid\nethernet.cloned-mac-address=stable\n' \
      > /etc/NetworkManager/conf.d/00-nizho-mac-random.conf

RUN mkdir -p /usr/lib/bootc/install && \
    printf '[install.filesystem.root]\ntype = "xfs"\n' \
      > /usr/lib/bootc/install/00-defaults.toml

# Phase 3a: UKI toolchain + systemd-boot EFI binary
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y systemd-ukify systemd-boot-unsigned binutils

# Switch kernel-install to UKI layout
RUN printf 'layout=uki\nuki_generator=ukify\n' > /etc/kernel/install.conf

# Phase 4: bubblewrap-sandboxed Firefox
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y firefox bubblewrap xdg-dbus-proxy

# Graphical session: full KDE Plasma spin + SDDM login manager.
# Plasma provides the panel, launcher, settings, file manager, window
# management and login — replacing the custom Hyprland shell. The Nizho
# privacy apps (dashboard, capsule, settings) run as regular Plasma apps.
# rootfiles is excluded: it ships /root dotfiles that already exist in the
# bootc base, so its cpio unpack fails the whole transaction. It's cosmetic.
# steam-devices: udev rules only, so that the person who is signed in can open game controllers and VR headsets. No service.
# retries=25 + fastestmirror ride out the transient Fedora mirror hiccups that
# otherwise fail this 1500-package transaction ("All mirrors were tried").
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y --setopt=retries=25 --setopt=fastestmirror=True \
    --setopt=max_parallel_downloads=10 --exclude=rootfiles \
    @kde-desktop-environment sddm \
    pipewire pipewire-utils wireplumber pipewire-pulseaudio xorg-x11-server-Xwayland \
    libadwaita flatpak flatpak-libs toolbox distrobox python3-gobject xdg-user-dirs brightnessctl \
    bluez bluez-tools zram-generator-defaults steam-devices

# One of its rules also opens /dev/uinput, and then any program of that person could type and click like a real
# keyboard. Take it out; when it is written in another way one day, leave the whole file out. Steam's own remapping of
# controllers needs that rule, a controller that games read directly does not.
RUN r=/usr/lib/udev/rules.d/60-steam-input.rules; sed -i '/^KERNEL=="uinput"/d' $r || true; \
    if grep -qi uinput $r 2>/dev/null; then echo "::warning::steam-devices opens uinput in a new way: its rules are left out"; rm -f $r; fi

# Enable SDDM (started once firstboot flips the default to graphical.target).
# Default to the Plasma Wayland session.
# Fedora 44's KDE install makes Plasma Login Manager (plasmalogin) the display
# manager. Nizho keeps SDDM for now (its login theme is an SDDM theme), so
# --force repoints display-manager.service at sddm.
RUN systemctl enable --force sddm.service && \
    mkdir -p /etc/sddm.conf.d && \
    printf '[General]\nDisplayServer=wayland\n\n[Wayland]\nSessionDir=/usr/share/wayland-sessions\n' \
      > /etc/sddm.conf.d/10-wayland.conf





# Firefox's policies (no telemetry, DNS from the system, a quiet start page) and
# nizho.cfg, which starts each profile with Firefox's own Strict tracking protection.
# Placed in Firefox's app-dir under /usr (which the bwrap sandbox binds read-only),
# NOT in /etc/firefox, which the sandbox deliberately does not expose. Verify at
# runtime in about:policies and in Firefox's privacy settings. Copied in the late
# block below so editing it doesn't bust the KDE cache.

# skel/Pictures for screenshots. Plasma shows the notifications.
RUN mkdir -p /etc/skel/Pictures

# Preserve the distribution's password-quality policy for installed accounts.

# Timezone: Asia/Kolkata (UTC+5:30)
RUN ln -sf /usr/share/zoneinfo/Asia/Kolkata /etc/localtime && \
    echo "Asia/Kolkata" > /etc/timezone

# Updates: keep systemd's ESP automount off /boot. On ostree 2026.4 + systemd 259 the
# gpt-auto generator stacks an autofs on ostree's /boot bind mount, and
# ostree-finalize-staged then fails at reboot ("Remounting /boot read-write: Invalid
# argument"), so the update is not applied (bootc-dev/bootc#2402, #2772; fixed in
# ostree 2026.7). root= is always on the command line, so the generator has nothing
# else to do here. Seen and fixed in a VM 2026-12-18. Drop once ostree >= 2026.7.
RUN mkdir -p /etc/systemd/system-generators && \
    ln -sf /dev/null /etc/systemd/system-generators/systemd-gpt-auto-generator

# Silence console: kernel printk level=1 (EMERG+ALERT only) + no systemd status lines
RUN mkdir -p /etc/sysctl.d /etc/systemd/system.conf.d && \
    printf 'kernel.printk = 1 4 1 7\n' \
      > /etc/sysctl.d/00-nizho-quiet.conf && \
    printf '[Manager]\nShowStatus=no\n' \
      > /etc/systemd/system.conf.d/00-nizho-quiet.conf

# First-boot setup wizard
COPY system/nizho-firstboot         /usr/libexec/nizho-firstboot
COPY system/nizho-firstboot.service /usr/lib/systemd/system/nizho-firstboot.service
RUN chmod 755 /usr/libexec/nizho-firstboot

# Coming from ArkaOS: a computer switched over with `bootc switch` keeps its /etc
# and /var. This service moves ArkaOS's privacy files aside (nothing is deleted),
# and copies the settings Nizho can use; the autostart entry does the per-user
# desktop part at the first login. It runs only if ArkaOS's setup stamp exists.
COPY system/nizho-from-arkaos /usr/libexec/nizho-from-arkaos
COPY system/systemd/nizho-from-arkaos.service /usr/lib/systemd/system/nizho-from-arkaos.service
COPY system/systemd/nizho-from-arkaos-users.service /usr/lib/systemd/system/nizho-from-arkaos-users.service
COPY system/autostart/nizho-from-arkaos-session.desktop /etc/xdg/autostart/nizho-from-arkaos-session.desktop
COPY system/plasma-env/nizho-from-arkaos.sh /etc/xdg/plasma-workspace/env/nizho-from-arkaos.sh
COPY system/from-arkaos/arkaos-zone-default.xml /usr/share/nizho/from-arkaos/arkaos-zone-default.xml
RUN chmod 755 /usr/libexec/nizho-from-arkaos

# First boot must land on the CONSOLE (multi-user.target) so the first-run flow
# runs and creates the account BEFORE any display manager. The wizard then flips
# the default to graphical.target and reboots into SDDM. Without this the image
# defaults to graphical.target and SDDM shows an empty, unusable login on boot 1.
RUN systemctl set-default multi-user.target

# ── Graphical first-run wizard (OOBE) ────────────────────────────────────────
# A Wayland compositor cannot get a seat as a pre-login *system* service, so the
# wizard runs inside a real logind LOGIN SESSION — exactly how DP1's sway worked.
# A dedicated `nizhosetup` user auto-logs in on tty1 (first boot only), logind
# grants it seat0 (DRM+input), and its login shell launches cage + the nizho-oobe
# GTK wizard. nizho-oobe runs unprivileged and creates the account only through a
# tight NOPASSWD sudo helper. If cage can't start, it falls back to the TUI.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y --setopt=retries=25 cage
RUN useradd -m -s /bin/bash nizhosetup && passwd -l nizhosetup && \
    printf 'nizhosetup ALL=(root) NOPASSWD: /usr/libexec/nizho-oobe-apply, /usr/libexec/nizho-firstboot\n' \
      > /etc/sudoers.d/95-nizho-oobe && \
    mkdir -p /etc/systemd/system/getty@tty1.service.d && \
    printf '[Unit]\nConditionPathExists=!/var/lib/nizho-firstboot-done\n[Service]\nExecStart=\nExecStart=-/sbin/agetty --autologin nizhosetup --skip-login --noissue --nohostname --nohints --noclear %%I $TERM\n' \
      > /etc/systemd/system/getty@tty1.service.d/nizhosetup-autologin.conf && \
    touch /home/nizhosetup/.hushlogin && \
    chown nizhosetup:nizhosetup /home/nizhosetup/.hushlogin
COPY --chown=nizhosetup:nizhosetup --chmod=644 system/nizho-setup-profile /home/nizhosetup/.bash_profile
# From Fedora 45 on, kmscon takes tty1 instead of getty, and the sign-in above would never happen. On 44 this changes nothing.
RUN printf 'disable kmsconvt@.service\nenable getty@.service\n' > /usr/lib/systemd/system-preset/10-nizho-text-console.preset && \
    if [ -e /usr/lib/systemd/system/kmsconvt@.service ]; then systemctl disable kmsconvt@.service; fi && \
    systemctl enable getty@.service && \
    [ -L /etc/systemd/system/getty.target.wants/getty@tty1.service ] && \
    [ ! -L /etc/systemd/system/getty.target.wants/kmsconvt@tty1.service ]

# Nizho default wallpapers. The green desktop defaults are the emerald ribbon pictures (desktop/wallpapers/ribbon-*.png),
# one per screen shape so Plasma shows the closest (desktop/wallpapers/make-ribbon.sh). Both show the same ribbon at
# the same place; the dark one is the artwork itself, so it first loses the border the light one was cut to. The blue ones and the login and
# lock screen pictures are the generated outline of the Nizho mark, with three neutral contour lines around it, no text,
# rendered at 4K so HiDPI panels stay sharp (desktop/wallpapers/make-default.sh). default.png (the dark mark) backs the
# dark login screen, login-light.png the light one; the lock screen shows Nizho-Ribbon-Night. Users can change them.
COPY desktop/wallpapers/make-default.sh desktop/wallpapers/make-ribbon.sh /tmp/
COPY desktop/wallpapers/ribbon-light.png desktop/wallpapers/ribbon-dark.png /tmp/
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q ImageMagick && \
    mkdir -p /usr/share/nizho/wallpapers && \
    magick /tmp/ribbon-dark.png -crop 1647x927+12+3 +repage /tmp/ribbon-dark-cut.png && mv /tmp/ribbon-dark-cut.png /tmp/ribbon-dark.png && \
    for l in light dark; do \
      L=$(echo "$l" | sed 's/^./\U&/'); \
      sh /tmp/make-ribbon.sh /tmp/ribbon-$l.png /usr/share/wallpapers/Nizho-$L/contents/images 0.60 0.42 /usr/share/nizho/wallpapers/default-$l.png; \
    done && \
    sh /tmp/make-default.sh /usr/share/nizho/wallpapers/default.png 3840 2160 dark && \
    sh /tmp/make-default.sh /usr/share/nizho/wallpapers/login-light.png 3840 2160 light && \
    sh /tmp/make-default.sh /usr/share/nizho/wallpapers/default-light-blue.png 3840 2160 light blue && \
    sh /tmp/make-default.sh /usr/share/nizho/wallpapers/default-dark-blue.png 3840 2160 dark blue && \
    rm /tmp/make-default.sh /tmp/make-ribbon.sh /tmp/ribbon-light.png /tmp/ribbon-dark.png && \
    dnf remove -y -q ImageMagick

# nizho-tools .desktop files for launcher search
COPY desktop/desktop-files/ /usr/share/applications/

# ── NizhoWM: brand KDE Plasma as Nizho ──────────────────────────────────────
# Inter typeface (Nizho design system) + the Nizho Plasma color scheme.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y rsms-inter-fonts
COPY desktop/Nizho.colors /usr/share/color-schemes/Nizho.colors
COPY desktop/NizhoLight.colors /usr/share/color-schemes/NizhoLight.colors
COPY desktop/NizhoBlue.colors /usr/share/color-schemes/NizhoBlue.colors
COPY desktop/NizhoLightBlue.colors /usr/share/color-schemes/NizhoLightBlue.colors
COPY desktop/NizhoDot.colors /usr/share/color-schemes/NizhoDot.colors
COPY desktop/NizhoDotLight.colors /usr/share/color-schemes/NizhoDotLight.colors
# The curated accent list: one file read by nizho-apply-look, nizho-oobe-apply and (compiled in) the Rust shell.
COPY nizho-shell/nizho-shell-common/accents.list /usr/share/nizho/accents.list
# Settings sidebar icons: Phosphor (MIT) regular weight, installed as GTK symbolic icons so they follow the text colour.
COPY nizho-shell/nizho-settings/icons/hicolor/ /usr/share/icons/hicolor/
COPY nizho-shell/nizho-settings/icons/PHOSPHOR-LICENSE.txt /usr/share/licenses/nizho-phosphor/LICENSE.txt
COPY nizho-shell/nizho-send-page/THIRD-PARTY-LICENSES.txt /usr/share/licenses/nizho-send-page/THIRD-PARTY-LICENSES.txt
RUN gtk-update-icon-cache -q -f /usr/share/icons/hicolor 2>/dev/null || true

# Design-system defaults for every new user (read from /etc/skel on account
# creation): Nizho color scheme, green #4DB491 accent, Inter font — applied
# from the first frame.
RUN mkdir -p /etc/skel/.config && \
    printf '[General]\nColorScheme=Nizho\nAccentColor=77,180,145\naccentColorFromWallpaper=false\nfont=Inter,10,-1,5,50,0,0,0,0,0\nfixed=JetBrains Mono,10,-1,5,50,0,0,0,0,0\nmenuFont=Inter,10,-1,5,50,0,0,0,0,0\nsmallestReadableFont=Inter,8,-1,5,50,0,0,0,0,0\ntoolBarFont=Inter,10,-1,5,50,0,0,0,0,0\n\n[KDE]\nwidgetStyle=Breeze\nLookAndFeelPackage=org.kde.breezedark.desktop\n\n[Icons]\nTheme=Nizho\n\n[Sounds]\nTheme=Nizho\n\n[WM]\nactiveFont=Inter,10,-1,5,75,0,0,0,0,0\n' \
      > /etc/skel/.config/kdeglobals

# First-login one-shot: apply the Nizho wallpaper + accent via the official
# Plasma CLI tools (reliable across versions), then disable itself.
# (nizho-plasma-firstrun and nizho-layout.js are installed in the late block.)
RUN mkdir -p /etc/skel/.config/autostart /usr/share/nizho && \
    printf '[Desktop Entry]\nType=Application\nName=Nizho Branding\nExec=/usr/libexec/nizho-plasma-firstrun\nX-KDE-autostart-phase=2\nOnlyShowIn=KDE\nNoDisplay=true\n' \
      > /etc/skel/.config/autostart/nizho-plasma-firstrun.desktop

# Privacy Activity tray (item 1) — StatusNotifierItem that makes nizhod's
# enforcement visible. Read-only; reads nizhod D-Bus + /var/log/nizho/privacy.jsonl.
RUN printf '[Desktop Entry]\nType=Application\nName=Nizho Privacy Activity\nExec=/usr/bin/nizho-privacy-tray\nX-KDE-autostart-phase=2\nOnlyShowIn=KDE\nNoDisplay=true\n' \
      > /etc/skel/.config/autostart/nizho-privacy-tray.desktop

# The First apps window, once, at a new account's first sign-in. In skel only, so accounts that already
# exist never get it after an update; nizho-welcome marks itself done the first time it opens.
RUN printf '[Desktop Entry]\nType=Application\nName=First apps\nExec=/usr/bin/nizho-welcome --first-login\nX-KDE-autostart-phase=2\nOnlyShowIn=KDE\nNoDisplay=true\n' \
      > /etc/skel/.config/autostart/nizho-welcome.desktop

# Custom Nizho SDDM login theme (dark, green accent, fade-in animation).
# The shared spring (desktop/nizho-motion) as the QML module org.nizho.motion: the bar widgets import it. (The sign-in theme carries its own copy in motion/, so it never depends on this.)
COPY desktop/nizho-motion/qmldir desktop/nizho-motion/Spring.qml desktop/nizho-motion/Motion.js /usr/lib64/qt6/qml/org/nizho/motion/
COPY desktop/sddm-theme-nizho/ /usr/share/sddm/themes/nizho/
RUN printf '[Theme]\nCurrent=nizho\n' > /etc/sddm.conf.d/30-nizho-theme.conf && \
    printf '[Users]\nHideUsers=nizhosetup\n' > /etc/sddm.conf.d/31-nizho-hide-setup.conf
# The login theme follows the desktop accent (theme.conf accent=auto), read
# from the sddm user's colour scheme. Seed it with the Nizho scheme so a fresh
# install matches the desktop default. "C" copies only when the file is
# missing, so "Apply Plasma Settings" (which rewrites it) always wins.
RUN printf 'd /var/lib/sddm/.config 0755 sddm sddm -\nC /var/lib/sddm/.config/kdeglobals - - - - /usr/share/color-schemes/Nizho.colors\nz /var/lib/sddm/.config/kdeglobals 0644 sddm sddm -\n' \
      > /usr/lib/tmpfiles.d/nizho-sddm-accent.conf

# Lock screen: Nizho wallpaper behind the (already dark+green) Plasma locker.
RUN printf '[Greeter][Wallpaper][org.kde.image][General]\nImage=file:///usr/share/wallpapers/Nizho-Ribbon-Night/\n' \
      > /etc/skel/.config/kscreenlockerrc
# Ask for the password as soon as the screen locks by itself. Plasma's default lets anyone in for 5 more seconds.
# This is a default for every account; Settings > Screen locking can change it.
# Appended, so a file from Fedora is kept (the last value wins).
RUN printf '\n[Daemon]\nLockGrace=0\n' >> /etc/xdg/kscreenlockerrc

# (The desktop wallpaper and panel layout now come from the Nizho global
# themes built in the late block, so the first frame is already Nizho.)

# Keep expensive optional effects off by default on modest graphics hardware.
# Users can enable them through Plasma Desktop Effects.
RUN printf '[Plugins]\nwobblywindowsEnabled=false\nmagiclampEnabled=false\nkwin4_effect_scaleEnabled=true\n\n[Desktops]\nNumber=3\nRows=1\n' \
      > /etc/skel/.config/kwinrc

# Filename/content indexing is opt-in; desktop search still launches apps.
RUN printf '[Basic Settings]\nIndexing-Enabled=false\n' > /etc/skel/.config/baloofilerc

# Brand the session name shown in SDDM.
RUN if [ -f /usr/share/wayland-sessions/plasma.desktop ]; then \
      sed -i 's/^Name=.*/Name=Nizho Desktop/' /usr/share/wayland-sessions/plasma.desktop; \
    fi

# ── Nizho brand identity: icons, cursor, sounds, boot splash ─────────────────

# OS identity: About screens, neofetch, bug reports all say Nizho + version. The version is
# written in one place, the file VERSION (docs/MAINTAINER.md, "The version").
# ID and VERSION_ID stay Fedora's: tools key repo/firmware behavior off them.
COPY VERSION /usr/lib/nizho-release
RUN version="$(cat /usr/lib/nizho-release)" && \
    [ "$(printf '%s\n' "$version" | wc -l)" = 1 ] && \
    printf '%s\n' "$version" | grep -qxE 'Preview|[0-9]+\.[0-9]+(\.[0-9]+)?(-dp[0-9]+|-preview)?' && \
    case "$version" in \
      Preview) shown="Nizho Preview" ;; \
      *-dp*) shown="Nizho $version (Developer Preview ${version##*-dp})" ;; \
      *-preview) shown="Nizho Preview ${version%-preview}" ;; \
      *) shown="Nizho $version" ;; \
    esac && \
    sed -i \
      -e 's/^NAME=.*/NAME="Nizho"/' \
      -e "s/^PRETTY_NAME=.*/PRETTY_NAME=\"$shown\"/" \
      -e "s/^VERSION=.*/VERSION=\"$version\"/" \
      -e 's|^HOME_URL=.*|HOME_URL="https://github.com/nizho-os/nizho"|' \
      -e 's|^BUG_REPORT_URL=.*|BUG_REPORT_URL="https://github.com/nizho-os/nizho/issues"|' \
      -e 's/^LOGO=.*/LOGO=nizho-start-dark/' \
      /usr/lib/os-release && \
    grep -qx "VERSION=\"$version\"" /usr/lib/os-release && \
    grep -qx 'LOGO=nizho-start-dark' /usr/lib/os-release && \
    printf '[General]\nLogoPath=/usr/share/icons/Nizho/scalable/apps/nizho-start-dark.svg\nUseOSReleaseVersion=true\n' > /etc/xdg/kcm-about-distrorc

# bootupd names the firmware boot entry after /etc/system-release and, before adding it,
# deletes every entry with that name. With Fedora's file the entry was "Fedora", so
# installing Nizho would have removed a real Fedora install's entry on the same computer.
RUN rm -f /etc/system-release && \
    printf 'Nizho release %s\n' "$(. /usr/lib/os-release && echo "$VERSION_ID")" > /etc/system-release

# A drive that starts without an entry of its own (a Nizho stick, or a computer that lost its start list) runs shim's
# fallback, which adds an entry with the name in this file: it was "Fedora". The file is plain text beside the signed
# ones and belongs to no signature. "Nizho OS" and not "Nizho": bootupd deletes entries with exactly that name, and
# the installer counts them. Only the name changes; the build stops if the file is not the one we know.
RUN n=0; for f in $(find /usr/lib/efi /usr/lib/bootupd/updates -name BOOTX64.CSV 2>/dev/null); do \
      iconv -f UTF-16LE -t UTF-8 "$f" | sed 's/shimx64\.efi,Fedora,/shimx64.efi,Nizho OS,/' | iconv -f UTF-8 -t UTF-16LE > "$f.new" && \
      [ "$(iconv -f UTF-16LE -t UTF-8 "$f.new" | grep -c .)" = 1 ] && \
      iconv -f UTF-16LE -t UTF-8 "$f.new" | grep -q 'shimx64\.efi,Nizho OS,,' && \
      chmod 644 "$f.new" && mv "$f.new" "$f" && n=$((n + 1)) || exit 1; \
    done; [ "$n" -ge 1 ]

# Nizho has its own welcome; KDE's Konqi tour would fight the identity.
# kded6's kded_plasma_welcome module launches it whenever plasma-welcomerc
# lacks [General] LastSeenVersion (verified via strings on the .so), so remove
# the package (rpm -e --test confirms no reverse deps) AND seed the config
# system-wide + in skel in case a future image update pulls it back in.
# mcelog: /dev/mcelog exists even in VMs, so gate on virtualization
# (the daemon starts then dies on the virtual CPU otherwise).
RUN rpm -e plasma-welcome && \
    printf '[General]\nLastSeenVersion=99.0.0\n' \
      > /etc/xdg/plasma-welcomerc && \
    printf '[General]\nLastSeenVersion=99.0.0\n' \
      > /etc/skel/.config/plasma-welcomerc && \
    mkdir -p /etc/systemd/system/mcelog.service.d && \
    printf '[Unit]\nConditionVirtualization=false\n' \
      > /etc/systemd/system/mcelog.service.d/10-hardware-only.conf

# Nizho icon theme: the ribbon icons, with simpler drawings for small sizes; inherits breeze-dark.
# Small Trash icons are Breeze's own, so lists that show them beside its folders stay one style.
COPY desktop/nizho-icons/ /usr/share/icons/Nizho/
RUN for s in 16 22 24; do \
      install -d /usr/share/icons/Nizho/places/$s && \
      cp -L /usr/share/icons/breeze-dark/places/$s/user-trash.svg /usr/share/icons/breeze-dark/places/$s/user-trash-full.svg /usr/share/icons/Nizho/places/$s/ || exit 1; \
    done
# The start button, dock and menus name these icons, and an icon that only the Nizho theme has
# is not found when another icon theme is in use. hicolor is searched by every theme.
RUN mkdir -p /usr/share/icons/hicolor/scalable/apps && \
    cp /usr/share/icons/Nizho/scalable/apps/nizho-*.svg /usr/share/icons/hicolor/scalable/apps/ && \
    { gtk-update-icon-cache -q -f /usr/share/icons/hicolor 2>/dev/null || true; }

# The KDE spin already ships power profiles (tuned-ppd — same D-Bus API as
# power-profiles-daemon, which CONFLICTS with it) plus kio-extras and
# ffmpegthumbs for file previews. Only the plymouth script engine is missing.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y --setopt=retries=25 plymouth-plugin-script

# NizhoCursor: white pointer with green outline and a white text cursor with a dark
# one, generated at build; every other shape (the hand over links, ...) inherits from
# Breeze_Light, white with a dark outline: the dark Breeze hand got lost on a dark
# desktop. NizhoSound: soft sine-based event
# sounds. Both need ImageMagick/xcursorgen/sox once. The boot splash comes ready-made from the
# plymouth-builder stage.
COPY --from=plymouth-builder /out/ /usr/share/plymouth/themes/nizho/
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q ImageMagick xcursorgen sox liberation-sans-fonts && \
    # -- cursor ---------------------------------------------------------------
    mkdir -p /tmp/cur /usr/share/icons/NizhoCursor/cursors && \
    cd /tmp/cur && \
    magick -size 96x96 xc:none \
      -fill "#f5f7fa" -stroke "#4db491" -strokewidth 6 \
      -draw "polygon 12,8 12,84 34,62 48,92 60,86 46,58 72,58" ptr96.png && \
    for s in 24 32 48; do \
      magick ptr96.png -resize ${s}x${s} ptr_${s}.png; \
    done && \
    printf '24 3 2 ptr_24.png\n32 4 3 ptr_32.png\n48 6 4 ptr_48.png\n' > ptr.cfg && \
    xcursorgen ptr.cfg /usr/share/icons/NizhoCursor/cursors/left_ptr && \
    magick -size 96x96 xc:none -fill none \
      -stroke "#14181d" -strokewidth 15 \
      -draw "stroke-linecap square line 48,14 48,82 line 36,14 60,14 line 36,82 60,82" \
      -stroke "#f5f7fa" -strokewidth 7 \
      -draw "stroke-linecap square line 48,14 48,82 line 36,14 60,14 line 36,82 60,82" ibeam96.png && \
    for s in 24 32 48; do \
      magick ibeam96.png -resize ${s}x${s} ibeam_${s}.png; \
    done && \
    printf '24 12 12 ibeam_24.png\n32 16 16 ibeam_32.png\n48 24 24 ibeam_48.png\n' > txt.cfg && \
    xcursorgen txt.cfg /usr/share/icons/NizhoCursor/cursors/text && \
    cd /usr/share/icons/NizhoCursor/cursors && \
    for a in default arrow top_left_arrow left_arrow; do ln -sf left_ptr $a; done && \
    for a in xterm ibeam; do ln -sf text $a; done && \
    printf '[Icon Theme]\nName=NizhoCursor\nComment=Nizho cursor theme\nInherits=Breeze_Light,breeze_cursors\n' \
      > /usr/share/icons/NizhoCursor/index.theme && \
    # -- sounds ---------------------------------------------------------------
    # 16-bit on purpose: sox writes 32-bit here by default, and libcanberra (which plays the login and
    # notification sounds) refuses anything but 8 or 16 bit with "Operation not supported".
    mkdir -p /usr/share/sounds/Nizho/stereo && cd /usr/share/sounds/Nizho/stereo && \
    sox -n -r 44100 -b 16 desktop-login.wav        synth 0.35 sine 523:784  fade t 0.02 0.35 0.15 vol 0.30 && \
    sox -n -r 44100 -b 16 message-new-instant.wav  synth 0.18 sine 880      fade t 0.01 0.18 0.09 vol 0.25 && \
    sox -n -r 44100 -b 16 dialog-error.wav         synth 0.25 sine 185      fade t 0.01 0.25 0.10 vol 0.30 && \
    sox -n -r 44100 -b 16 camera-shutter.wav       synth 0.06 whitenoise    fade t 0.005 0.06 0.03 vol 0.20 && \
    sox -n -r 44100 -b 16 device-added.wav         synth 0.15 sine 587:880  fade t 0.01 0.15 0.07 vol 0.25 && \
    sox -n -r 44100 -b 16 device-removed.wav       synth 0.15 sine 880:587  fade t 0.01 0.15 0.07 vol 0.25 && \
    sox -n -r 44100 -b 16 battery-low.wav          synth 0.30 sine 330:262  fade t 0.01 0.30 0.12 vol 0.30 && \
    sox -n -r 44100 -b 16 audio-volume-change.wav  synth 0.08 sine 660      fade t 0.005 0.08 0.04 vol 0.20 && \
    cp message-new-instant.wav bell.wav && \
    for f in *.wav; do [ "$(soxi -b "$f")" = 16 ] || { echo "sound $f is not 16-bit: libcanberra cannot play it" >&2; exit 1; }; done && \
    printf '[Sound Theme]\nName=Nizho\nComment=Nizho sound theme\nInherits=freedesktop\nDirectories=stereo\n\n[stereo]\nOutputProfile=stereo\n' \
      > /usr/share/sounds/Nizho/index.theme && \
    rm -rf /tmp/cur && \
    dnf remove -y -q ImageMagick xcursorgen sox

# Default cursor theme for new users.
RUN printf '[Mouse]\ncursorTheme=NizhoCursor\n' > /etc/skel/.config/kcminputrc

# Activate the boot splash: set the theme, rebuild the initramfs so plymouth
# carries it, and add rhgb+quiet kargs so the splash actually shows. Disk
# images get console=ttyS0 from bootc-image-builder, and plymouth falls back to
# text ("details") whenever a serial console is present, so tell it to leave
# serial consoles alone: splash on screen, boot log still on the serial port.
# Disk unlock with the computer's TPM chip and a PIN (nizho-install sets it up). dracut's
# tpm2-tss module needs tpm2-tools, and it goes into the initramfs only when asked for; the
# rebuild below picks it up.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y --setopt=retries=25 tpm2-tools tpm2-tss && \
    printf 'add_dracutmodules+=" tpm2-tss "\n' > /usr/lib/dracut/dracut.conf.d/50-nizho-tpm2.conf

# The disk PIN is typed in this first part of the start, with the keyboard the installer put on the kernel command line.
COPY scripts/test-start-keyboard.sh /tmp/test-start-keyboard.sh
RUN plymouth-set-default-theme nizho && \
    mkdir -p /var/roothome && \
    KVER=$(ls /usr/lib/modules | head -1) && \
    dracut --force --no-hostonly /usr/lib/modules/$KVER/initramfs.img $KVER && \
    lsinitrd /usr/lib/modules/$KVER/initramfs.img > /tmp/start-files && \
    sh /tmp/test-start-keyboard.sh /tmp/start-files && rm /tmp/start-files /tmp/test-start-keyboard.sh && \
    rmdir /var/roothome && \
    mkdir -p /usr/lib/bootc/kargs.d && \
    printf 'kargs = ["rhgb", "quiet", "plymouth.ignore-serial-consoles"]\n' > /usr/lib/bootc/kargs.d/10-nizho-splash.toml

# The start menu: shown for 5 s, in the Nizho theme (desktop/grub-theme-nizho). New installs get the
# drop-ins in grub.cfg; nizho-grub-theme.service copies the theme to /boot, names the lines and updates
# the blocks on machines installed earlier (bootupd never rewrites grub.cfg on updates).
# nizho-start-menu-names.service names the lines again at shutdown, after ostree wrote them for an update,
# and nizho-start-menu-names.path as soon as you go back a version.
COPY desktop/grub-theme-nizho/12_nizho_menu.cfg /usr/lib/bootupd/grub2-static/configs.d/12_nizho_menu.cfg
# Windows (custom.cfg) directly after the Nizho entries: 12_nizho_menu.cfg lists custom.cfg, and
# our copy of bootupd's 41_custom.cfg then skips it. The check stops the build if bootupd ever
# reads custom.cfg from another file, which would list those entries twice.
RUN d=/usr/lib/bootupd/grub2-static/configs.d && \
    test "$(grep -l 'custom\.cfg' "$d"/*.cfg | grep -v 12_nizho_menu.cfg)" = "$d/41_custom.cfg"
COPY desktop/grub-theme-nizho/41_custom.cfg /usr/lib/bootupd/grub2-static/configs.d/41_custom.cfg
COPY --from=grub-theme-builder /out/ /usr/lib/nizho/grub-theme/
COPY desktop/grub-theme-nizho/nizho-grub-theme /usr/libexec/nizho-grub-theme
COPY desktop/grub-theme-nizho/nizho-grub-theme.service /usr/lib/systemd/system/nizho-grub-theme.service
COPY desktop/grub-theme-nizho/nizho-start-menu-names.service desktop/grub-theme-nizho/nizho-start-menu-names.path /usr/lib/systemd/system/
# The program asks grub2-script-check before it writes a GRUB file, so an image without it must not be built. A new
# install takes the two drop-ins as they are, so they are checked here.
# The second file keeps kernel and udev chatter off the boot screen.
RUN command -v grub2-script-check && command -v fsfreeze && \
    systemctl enable nizho-grub-theme.service nizho-start-menu-names.service nizho-start-menu-names.path && \
    for f in 12_nizho_menu 41_custom; do grub2-script-check /usr/lib/bootupd/grub2-static/configs.d/$f.cfg || exit 1; done && \
    printf 'kargs = ["loglevel=3", "rd.udev.log_level=3"]\n' > /usr/lib/bootc/kargs.d/11-nizho-quiet.toml

# Fedora 44's KDE enables its own first-run wizard (plasma-setup) on top of
# Nizho's OOBE, so new users were asked to set up the machine twice. Mask it:
# Nizho's wizard creates the account. (Placed here, not by the SDDM step, so
# an existing build cache is not invalidated.)
RUN systemctl mask plasma-setup.service

# Monospace font the desktop config already names (kdeglobals fixed=) and the
# setup screen types its "hello world" in.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y jetbrains-mono-fonts

# Geist and Geist Mono for the Dot style. The packages' fontconfig files make Geist the preferred
# sans-serif/monospace system-wide, so they are removed here: Dot uses Geist only where it names it.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y vercel-geist-fonts vercel-geist-mono-fonts && \
    rm -f /etc/fonts/conf.d/63-vercel-geist.conf /etc/fonts/conf.d/63-vercel-geist-mono.conf && \
    fc-list : family | grep -qx 'Geist Mono' && fc-list : family | grep -qx 'Geist' && \
    ! fc-match -f '%{family}' sans-serif | grep -q '^Geist' && \
    ! fc-match -f '%{family}' monospace | grep -q '^Geist'

# Nizho Light icons: the same Nizho app icons, falling back to Breeze's
# light-background set instead of breeze-dark, so tray and launcher glyphs stay
# visible on the light look. nizho-plasma-firstrun switches to it for Light.
# The pale icons have a darker edge on light panels (desktop/nizho-icons-light).
COPY desktop/nizho-icons-light/ /tmp/nizho-icons-light/
RUN cp -a /usr/share/icons/Nizho /usr/share/icons/Nizho-Light && \
    cp -r /tmp/nizho-icons-light/. /usr/share/icons/Nizho-Light/ && rm -r /tmp/nizho-icons-light && \
    for s in 16 22 24; do \
      cp -L /usr/share/icons/breeze/places/$s/user-trash.svg /usr/share/icons/breeze/places/$s/user-trash-full.svg /usr/share/icons/Nizho-Light/places/$s/ || exit 1; \
    done && \
    sed -i -e 's/^Name=.*/Name=Nizho Light/' -e 's/^Inherits=.*/Inherits=breeze/' \
           -e 's/^Comment=.*/Comment=Nizho icon theme for the light look/' \
           /usr/share/icons/Nizho-Light/index.theme && \
    { gtk-update-icon-cache -q -f /usr/share/icons/Nizho-Light 2>/dev/null || true; }

# The Dot style's icon themes (Nizho-Dot light, Nizho-Dot-Dark), kept out of hicolor. The pixelarticons MIT licence text ships with them.
COPY --from=dot-icons-builder /out/ /usr/share/icons/
COPY desktop/nizho-icons-dot/glyphs/LICENSE /usr/share/licenses/nizho-icons-dot/PIXELARTICONS-LICENSE.txt
RUN gtk-update-icon-cache -q -f /usr/share/icons/Nizho-Dot && gtk-update-icon-cache -q -f /usr/share/icons/Nizho-Dot-Dark

# Update status for unprivileged apps (bootc status needs root): written to
# /run/nizho/bootc-status.json at boot, every hour, and when deployments change.
COPY system/systemd/nizho-bootc-status.service system/systemd/nizho-bootc-status.timer system/systemd/nizho-bootc-status.path system/systemd/nizho-start-choice.service /usr/lib/systemd/system/
RUN systemctl enable nizho-bootc-status.timer nizho-bootc-status.path nizho-start-choice.service

# Nizho wallpapers as real KDE wallpaper packages, and the system default
# (plasmarc [Wallpapers] defaultWallpaperTheme): the very first frame of a new
# desktop is Nizho's, instead of KDE's "Next" until a login script swaps it.
RUN for look in Dark Light; do for acc in "" -Blue; do \
      l=$(echo $look | tr A-Z a-z); s=$(echo "$acc" | tr A-Z a-z); d=/usr/share/wallpapers/Nizho-$look$acc; \
      mkdir -p $d/contents/images && \
      [ -e $d/contents/images/3840x2160.jpg ] || ln -sf /usr/share/nizho/wallpapers/default-$l$s.png $d/contents/images/3840x2160.png && \
      printf '{"KPlugin":{"Id":"Nizho-%s%s","Name":"Nizho %s%s","License":"GPL-3.0-or-later","Authors":[{"Name":"Nizho"}]}}\n' "$look" "$acc" "$look" "$(echo "$acc" | tr - ' ')" > $d/metadata.json; \
    done; done && \
    for L in Light Dark; do \
      d=/usr/share/wallpapers/Nizho-$L/contents/images; \
      [ "$(find $d -maxdepth 1 -name '*.jpg' | wc -l)" = 8 ] && [ -z "$(find $d -type l)" ] || { echo "wallpaper package Nizho-$L: want exactly 8 jpg and no symlink" >&2; exit 1; }; \
    done && \
    printf '[Wallpapers]\ndefaultWallpaperTheme=Nizho-Dark\ndefaultFileSuffix=.png\ndefaultWidth=3840\ndefaultHeight=2160\n' > /etc/xdg/plasmarc

# One Nizho artwork (the ribbon) lit for sunrise, morning, day, afternoon, evening and night, for the light
# look, and its dark companion Emerald Waves for the dark look (nizho-wallpaper). Plasma's
# dynamic wallpaper plugin blends between the lightings following the sun, and the same six are
# also installed as plain wallpapers. The plugin's automatic location is off by default because it
# asks the system location service, which can look the computer up over the network; nizho-wallpaper
# fills the coordinates from the place chosen in Settings, or else the time zone. As shipped, the plugin also starts that service
# every time the wallpaper loads, even with automatic location off; patch-location.py stops that, and
# the fade from black with which it showed its first picture. It also lets the plugin find Emerald Waves.
# The dynamic package has no metadata.json, like the plugin's own sample, so the Image plugin does
# not list it as a picture it cannot show. Frame order in the AVIF: night, sunrise, morning, day,
# afternoon, evening.
COPY desktop/wallpapers/dynamic/nizho-ribbon.avif desktop/wallpapers/dynamic/emerald-waves.avif /tmp/
COPY desktop/wallpapers/dynamic/patch-location.py /tmp/patch-location.py
# The Ribbon opens strand by strand on the first desktop after a start.
COPY desktop/wallpapers/reveal /tmp/reveal
COPY desktop/first-picture/NizhoShown.qml desktop/first-picture/patch-shown.py /tmp/first-picture/
COPY desktop/first-picture/pictures/ /usr/share/nizho/first/
COPY desktop/first-picture/nizho-first-picture.service /usr/lib/systemd/user/nizho-first-picture.service
# Places for "Sun times for" in Settings (GeoNames, CC BY 4.0; see NOTICE.md), read offline.
COPY desktop/wallpapers/dynamic/cities.tsv /usr/share/nizho/cities.tsv
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked --mount=type=bind,source=system/build,target=/tmp/part \
    dnf install --setopt=keepcache=True -y -q plasma-wallpapers-dynamic ImageMagick ImageMagick-heic && \
    d=/usr/share/wallpapers/Nizho-Ribbon && mkdir -p $d/contents/images && \
    cp /tmp/nizho-ribbon.avif $d/contents/images/dynamic.avif && cp /tmp/emerald-waves.avif $d/contents/images/ && \
    for m in Night:0:Night Sunrise:1:Sunrise Morning:2:Morning Day:3:Day Afternoon:4:Afternoon Evening:5:Evening; do \
      name=${m%%:*}; rest=${m#*:}; n=${rest%%:*}; label=${rest#*:}; d=/usr/share/wallpapers/Nizho-Ribbon-$name; \
      mkdir -p $d/contents/images && \
      magick "/tmp/nizho-ribbon.avif[$n]" -quality 92 $d/contents/images/3840x2160.jpg && \
      printf '{"KPlugin":{"Id":"Nizho-Ribbon-%s","Name":"Nizho Ribbon, %s","License":"GPL-3.0-or-later","Authors":[{"Name":"Nizho"}]}}\n' "$name" "$label" > $d/metadata.json || exit 1; \
    done && \
    d=/usr/share/plasma/wallpapers/com.github.zzag.dynamic/contents && \
    # Without the first the plugin asks the location service, so then it is not in the image at all (leave-out.sh).
    # Without the second only the opening is missing.
    sh /tmp/part/nizho-part try moving-wallpaper $d -- python3 -I /tmp/patch-location.py $d/ui $d/config/main.xml && \
    { sh /tmp/part/nizho-part is-out moving-wallpaper || \
      sh /tmp/part/nizho-part try wallpaper-opening $d -- python3 -I /tmp/reveal/patch-reveal.py $d; } && \
    # Both kinds of wallpaper say when they are there, which ends the first picture. No picture without that.
    systemctl --global enable nizho-first-picture.service && w=/usr/share/plasma/wallpapers && \
    if sh /tmp/part/nizho-part is-out moving-wallpaper; then only=org.kde.image; else only=; fi && \
    { sh /tmp/part/nizho-part is-out first-picture || \
      sh /tmp/part/nizho-part try first-picture $w/com.github.zzag.dynamic $w/org.kde.image -- python3 -I /tmp/first-picture/patch-shown.py $w $only; } && \
    for p in Nizho-Ribbon/contents/images/dynamic.avif Nizho-Ribbon/contents/images/emerald-waves.avif Nizho-Ribbon-Night/contents/images/3840x2160.jpg Nizho-Ribbon-Sunrise/contents/images/3840x2160.jpg Nizho-Ribbon-Morning/contents/images/3840x2160.jpg Nizho-Ribbon-Day/contents/images/3840x2160.jpg Nizho-Ribbon-Afternoon/contents/images/3840x2160.jpg Nizho-Ribbon-Evening/contents/images/3840x2160.jpg; do \
      test -s /usr/share/wallpapers/$p || exit 1; \
    done && \
    for n in Night Sunrise Morning Day Afternoon Evening; do \
      test -s /usr/share/wallpapers/Nizho-Ribbon-$n/metadata.json || exit 1; \
    done && \
    test ! -e /usr/share/wallpapers/Nizho-Ribbon/metadata.json && \
    rm -r /tmp/nizho-ribbon.avif /tmp/emerald-waves.avif /tmp/patch-location.py /tmp/reveal /tmp/first-picture && \
    dnf remove -y -q ImageMagick ImageMagick-heic && \
    rpm -q plasma-wallpapers-dynamic

# Setup helper and first-login script (here so editing them is a cheap rebuild).
COPY system/nizho-oobe-apply /usr/libexec/nizho-oobe-apply
# The keyboards that type the same in the installer and at the disk PIN question. The build stops if a common one does not.
COPY system/nizho-keyboards /usr/libexec/nizho-keyboards
COPY system/nizho-keyboard-env.sh /usr/share/nizho/keyboard-env.sh
RUN python3 -I /usr/libexec/nizho-keyboards > /usr/share/nizho/keyboards.tsv
# Tamil and Hindi typing: the helper setup runs, and the Tamil by-sound table for m17n.
COPY system/nizho-typing /usr/bin/nizho-typing
COPY system/plasma-env/nizho-typing.sh /etc/xdg/plasma-workspace/env/nizho-typing.sh
COPY system/typing/ta-nizho.mim /usr/share/m17n/ta-nizho.mim
# With typing on, KDE's administrator password window does not use the typing program: Qt 6.11 no
# longer marks a QML password box as hidden text, so fcitx5 let Tamil into it. If KDE renames the unit
# the drop-in belongs to, the drop-in is left out.
COPY system/nizho-polkit-agent-env /usr/libexec/nizho-polkit-agent-env
COPY system/systemd/plasma-polkit-agent/50-nizho-typing.conf /usr/lib/systemd/user/plasma-polkit-agent.service.d/50-nizho-typing.conf
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part try typing-password -- bash /tmp/part/fedora-changes typing-password
COPY system/nizho-plasma-firstrun /usr/libexec/nizho-plasma-firstrun
COPY system/nizho-layout.js /usr/share/nizho/nizho-layout.js
COPY desktop/plasma-launcher /usr/share/plasma/plasmoids/org.nizho.launcher
# The launcher filters its search with this QML module and would not load without it.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked m=/usr/lib64/qt6/qml/org/kde/kitemmodels/qmldir; \
    [ -f $m ] || { dnf install --setopt=keepcache=True -y -q kf6-kitemmodels && test -f $m; }
COPY desktop/plasma-brand /usr/share/plasma/plasmoids/org.nizho.brand
COPY desktop/plasma-search /usr/share/plasma/plasmoids/org.nizho.search
COPY desktop/plasma-statuspill /usr/share/plasma/plasmoids/org.nizho.statuspill
COPY desktop/plasma-quicksettings /usr/share/plasma/plasmoids/org.nizho.quicksettings
# The menu reads Wi-Fi, sound, battery and more from Plasma's own modules, many of them private. If a name it uses is
# gone it is left out, instead of showing blank values, and KDE's own icons are in the bar.
COPY scripts/check-plasma-api.py /tmp/check-plasma-api.py
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part try top-bar-menu -- \
      python3 -I /tmp/check-plasma-api.py --qml-dir /usr/lib64/qt6/qml \
      --backend /usr/share/plasma/plasmoids/org.nizho.quicksettings/contents/ui/backend
COPY desktop/plasma-spaces /usr/share/plasma/plasmoids/org.nizho.spaces
# Desktop widgets: the shared data layer, the Ribbon look, and one package per widget.
COPY desktop/plasma-widgets-common/BatteryData.qml desktop/plasma-widgets-common/BatteryMath.js desktop/plasma-widgets-common/BluetoothData.qml desktop/plasma-widgets-common/CaptureSource.qml desktop/plasma-widgets-common/ClockData.qml desktop/plasma-widgets-common/DesktopMath.js desktop/plasma-widgets-common/DesktopState.qml desktop/plasma-widgets-common/DndData.qml desktop/plasma-widgets-common/MediaData.qml desktop/plasma-widgets-common/MediaMath.js desktop/plasma-widgets-common/NightLightData.qml desktop/plasma-widgets-common/PowerData.qml desktop/plasma-widgets-common/PowerMath.js desktop/plasma-widgets-common/PressArea.qml desktop/plasma-widgets-common/PrivacyData.qml desktop/plasma-widgets-common/PrivacyMath.js desktop/plasma-widgets-common/RunCommand.qml desktop/plasma-widgets-common/TimeMath.js desktop/plasma-widgets-common/TimerAlert.qml desktop/plasma-widgets-common/TimerData.qml desktop/plasma-widgets-common/TimerMath.js desktop/plasma-widgets-common/ToggleState.qml desktop/plasma-widgets-common/WidgetScene.qml desktop/plasma-widgets-common/WifiData.qml desktop/plasma-widgets-common/ZoneData.qml desktop/plasma-widgets-common/ZoneMath.js desktop/plasma-widgets-common/Zones.qml desktop/plasma-widgets-common/qmldir /usr/lib64/qt6/qml/org/nizho/widgets/
COPY desktop/plasma-ribbon-common/AnalogView.qml desktop/plasma-ribbon-common/Bar.qml desktop/plasma-ribbon-common/BatteryView.qml desktop/plasma-ribbon-common/Blank.qml desktop/plasma-ribbon-common/Btn.qml desktop/plasma-ribbon-common/CalendarView.qml desktop/plasma-ribbon-common/Card.qml desktop/plasma-ribbon-common/ClockView.qml desktop/plasma-ribbon-common/Cover.qml desktop/plasma-ribbon-common/Dial.js desktop/plasma-ribbon-common/Icon.qml desktop/plasma-ribbon-common/Icons.js desktop/plasma-ribbon-common/Label.qml desktop/plasma-ribbon-common/MediaView.qml desktop/plasma-ribbon-common/Pill.qml desktop/plasma-ribbon-common/PowerView.qml desktop/plasma-ribbon-common/PrivacyDot.qml desktop/plasma-ribbon-common/PrivacyView.qml desktop/plasma-ribbon-common/Ribbon.js desktop/plasma-ribbon-common/Suffix.qml desktop/plasma-ribbon-common/TimerView.qml desktop/plasma-ribbon-common/TogglesView.qml desktop/plasma-ribbon-common/Words.js desktop/plasma-ribbon-common/WorldView.qml desktop/plasma-ribbon-common/qmldir /usr/lib64/qt6/qml/org/nizho/ribbon/
COPY desktop/plasma-widget-clock /usr/share/plasma/plasmoids/org.nizho.widget.clock
COPY desktop/plasma-widget-analog /usr/share/plasma/plasmoids/org.nizho.widget.analog
COPY desktop/plasma-widget-calendar /usr/share/plasma/plasmoids/org.nizho.widget.calendar
COPY desktop/plasma-widget-world /usr/share/plasma/plasmoids/org.nizho.widget.world
COPY desktop/plasma-widget-battery /usr/share/plasma/plasmoids/org.nizho.widget.battery
COPY desktop/plasma-widget-power /usr/share/plasma/plasmoids/org.nizho.widget.power
COPY desktop/plasma-widget-toggles /usr/share/plasma/plasmoids/org.nizho.widget.toggles
COPY desktop/plasma-widget-timer /usr/share/plasma/plasmoids/org.nizho.widget.timer
COPY desktop/plasma-widget-media /usr/share/plasma/plasmoids/org.nizho.widget.media
COPY desktop/plasma-widget-privacy /usr/share/plasma/plasmoids/org.nizho.widget.privacy
# The same check for what the widgets read. The Dot widgets read through the same files.
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part try desktop-widgets -- \
      python3 -I /tmp/check-plasma-api.py --qml-dir /usr/lib64/qt6/qml --backend /usr/lib64/qt6/qml/org/nizho/widgets && \
    { ! sh /tmp/part/nizho-part is-out desktop-widgets || \
      sh /tmp/part/nizho-part out dot-widgets "they read Plasma through the same files as Nizho's desktop widgets"; } && \
    rm /tmp/check-plasma-api.py
# The widgets start programs through nizho-shell-run, which needs these three.
RUN test -x /usr/bin/kstart && test -x /usr/bin/timeout && test -x /usr/bin/bash
# "Edit widgets": Plasma's desktop with our edit mode, beside Plasma's own (the script says how, and what to do when
# Plasma changes). New accounts get a link to it; without it, or when it does not load, they have Plasma's desktop.
RUN --mount=type=bind,source=desktop/plasma-desktop-edit,target=/tmp/desktop-edit \
    python3 -I /tmp/desktop-edit/install-desktop-edit /usr/share/plasma/plasmoids/org.kde.desktopcontainment \
      /tmp/desktop-edit /usr/share/nizho/plasma-desktop/org.kde.desktopcontainment && \
    mkdir -p /etc/skel/.local/share/plasma/plasmoids && \
    ln -s /usr/share/nizho/plasma-desktop/org.kde.desktopcontainment /etc/skel/.local/share/plasma/plasmoids/org.kde.desktopcontainment
COPY desktop/plasma-desktop-edit/nizho-desktop-guard /usr/libexec/nizho-desktop-guard
COPY desktop/plasma-desktop-edit/nizho-desktop-guard.service /usr/lib/systemd/user/nizho-desktop-guard.service
COPY desktop/plasma-desktop-edit/nizho-desktop-again.service /usr/lib/systemd/user/nizho-desktop-again.service
RUN chmod 755 /usr/libexec/nizho-desktop-guard && systemctl --global enable nizho-desktop-guard.service nizho-desktop-again.service
# The Dot style's widgets.
COPY desktop/plasma-dotclock /usr/share/plasma/plasmoids/org.nizho.dotclock
COPY desktop/plasma-dot-battery /usr/share/plasma/plasmoids/org.nizho.dot.battery
COPY desktop/plasma-dot-powermode /usr/share/plasma/plasmoids/org.nizho.dot.powermode
COPY desktop/plasma-dot-analogclock /usr/share/plasma/plasmoids/org.nizho.dot.analogclock
COPY desktop/plasma-dot-date /usr/share/plasma/plasmoids/org.nizho.dot.date
COPY desktop/plasma-dot-worldclock /usr/share/plasma/plasmoids/org.nizho.dot.worldclock
COPY desktop/plasma-dot-brightness /usr/share/plasma/plasmoids/org.nizho.dot.brightness
COPY desktop/plasma-dot-volume /usr/share/plasma/plasmoids/org.nizho.dot.volume
COPY desktop/plasma-dot-wifi /usr/share/plasma/plasmoids/org.nizho.dot.wifi
COPY desktop/plasma-dot-toggles /usr/share/plasma/plasmoids/org.nizho.dot.toggles
COPY desktop/plasma-dot-timer /usr/share/plasma/plasmoids/org.nizho.dot.timer
COPY desktop/plasma-dot-privacy /usr/share/plasma/plasmoids/org.nizho.dot.privacy
COPY desktop/plasma-dot-media /usr/share/plasma/plasmoids/org.nizho.dot.media
# Shared Dot widget components (QML module org.nizho.dot); DotGlyphs.js holds the pixelarticons glyph cells.
COPY desktop/plasma-dot-common/qmldir desktop/plasma-dot-common/Dot.js desktop/plasma-dot-common/DotTile.qml desktop/plasma-dot-common/DotPill.qml desktop/plasma-dot-common/DotSquare.qml desktop/plasma-dot-common/DotCircle.qml desktop/plasma-dot-common/DotIcon.qml desktop/plasma-dot-common/DotNumber.qml desktop/plasma-dot-common/DotNumberFit.qml desktop/plasma-dot-common/DotFrame.qml desktop/plasma-dot-common/DotBar.qml desktop/plasma-dot-common/DotCells.qml desktop/plasma-dot-common/DotLevels.qml desktop/plasma-dot-common/DotMinute.qml desktop/plasma-dot-common/DotLabel.qml desktop/plasma-dot-common/DotGlyphs.js desktop/plasma-dot-common/DotFont.js /usr/lib64/qt6/qml/org/nizho/dot/
COPY desktop/plasma-dot-common/icons/LICENSE /usr/share/licenses/nizho-dot-widgets/PIXELARTICONS-LICENSE.txt
# The Dot widgets import private Plasma QML modules. If an update drops one, or a type or member of it, they are left
# out (system/build/check-dot-imports).
RUN --mount=type=bind,source=desktop/plasma-dot-common,target=/tmp/dot --mount=type=bind,source=system/build,target=/tmp/part \
    sh /tmp/part/nizho-part try dot-widgets -- sh /tmp/part/check-dot-imports /tmp/dot/IMPORTS /tmp/dot/QMLTYPES

# Apps pinned in the launcher for a new account. Fedora's kde-settings pins
# Kontact and KWrite through its own kicker-extra-favoritesrc; /etc/xdg comes
# first in XDG_CONFIG_DIRS, so this list is the one Plasma reads.
RUN printf '[General]\nPrepend=%s\nIgnoreDefaults=true\n' \
      'org.mozilla.firefox.desktop;org.kde.dolphin.desktop;org.kde.konsole.desktop;org.nizho.capsule.desktop;org.nizho.settings.desktop;org.nizho.dashboard.desktop;libreoffice-writer.desktop;libreoffice-calc.desktop;org.kde.kcalc.desktop;org.kde.okular.desktop;org.kde.gwenview.desktop;org.kde.plasma-systemmonitor.desktop' \
      > /etc/xdg/kicker-extra-favoritesrc

# A top bar on every screen, including one connected later (panels/).
COPY desktop/panels/nizho-panels /usr/libexec/nizho-panels
COPY desktop/panels/nizho-panels.service /usr/lib/systemd/user/nizho-panels.service
COPY desktop/panels/kwin /usr/share/kwin/scripts/nizho-panels
RUN chmod 755 /usr/libexec/nizho-panels && systemctl --global enable nizho-panels.service

# The dock: Classic or the Ribbon Dock runs, chosen by nizho-dock-switch (Settings > Appearance > Dock). Both are user
# services that check the saved choice before they start. A new account starts with the Ribbon: its first file says so,
# and dock-spaces-done says that its bar has no spaces switcher, because the Ribbon shows the desktops. An account from
# before that has no such file and keeps Classic. Classic also takes over, once per sign-in, if the Ribbon keeps failing.
# (The binary itself comes in with the other built binaries, last.)
COPY desktop/nizho-ribbon-dock/nizho-ribbon-dock.service desktop/nizho-ribbon-dock/nizho-dock-fallback.service \
     desktop/nizho-ribbon-dock/nizho-crystal-dock.service desktop/nizho-ribbon-dock/nizho-dock-restart.service \
     desktop/nizho-ribbon-dock/nizho-dock-spaces.service /usr/lib/systemd/user/
COPY system/nizho-dock-switch system/nizho-dock-spaces /usr/libexec/
RUN chmod 755 /usr/libexec/nizho-dock-switch /usr/libexec/nizho-dock-spaces && ln -s ../libexec/nizho-dock-switch /usr/bin/nizho-dock-switch && \
    systemctl --global enable nizho-ribbon-dock.service nizho-crystal-dock.service nizho-dock-spaces.service && \
    mkdir -p /etc/skel/.config/nizho && echo ribbon > /etc/skel/.config/nizho/dock && : > /etc/skel/.config/nizho/dock-spaces-done

# KDE Connect is off by default: while it runs, it makes the computer visible
# to phones and computers on the same network. Opening the KDE Connect app
# still starts it. Its login autostart is hidden, its tray widget is taken out
# once per account (plasma-updates/), and Dolphin's send-to-device entry, which
# started it on every right-click, is off (Dolphin's settings can turn it on).
COPY desktop/plasma-updates/nizho-kdeconnect-off.js /usr/share/plasma/shells/org.kde.plasma.desktop/contents/updates/nizho-kdeconnect-off.js
RUN test -f /etc/xdg/autostart/org.kde.kdeconnect.daemon.desktop && \
    echo 'Hidden=true' >> /etc/xdg/autostart/org.kde.kdeconnect.daemon.desktop && \
    printf '[Show]\nkdeconnectfileitemaction=false\n' > /etc/xdg/kservicemenurc

# Discover's update notifier asks PackageKit, whose service does not start on an image system
# (/run/ostree-booted), so it showed "Could not activate remote peer 'org.freedesktop.PackageKit'"
# (seen on a Nokia, Dec 2026). System updates come from Updates; apps are updated once a day
# (nizho-app-update) and in App Library. Only the notifier stays off; Discover opens when asked.
RUN f=/etc/xdg/autostart/org.kde.discover.notifier.desktop && test -f $f && \
    test "$(grep -c '^\[' $f)" = 1 && echo 'Hidden=true' >> $f

# KDE Online Accounts: its background module starts the sign-on service at
# login, which asks KDE Wallet for a wallet. With automatic login no password
# opens the wallet, so a "create a new wallet" window popped up about 40 s after
# login (seen in a VM, 17 Dec 2026). The module stays installed; it is only off
# at login. Background Services in KDE settings can turn it back on.
RUN printf '[Module-kded_accounts]\nautoload=false\n' > /etc/xdg/kded5rc

# Updates come from ghcr.io/nizho-os/nizho, built and signed by the
# Image workflow. Only images signed with the Nizho key are accepted from
# there; a pull of an unsigned or differently signed image fails before
# anything is installed. Other registries keep Fedora's default policy.
COPY cosign.pub /etc/pki/containers/nizho.pub
COPY system/containers/nizho.yaml /etc/containers/registries.d/nizho.yaml
# A second copy of the key and the registry entry outside /etc, where local
# edits cannot reach it, and the tool that reads the policy the way an update
# fetch does (`nizho-update-trust check`). Its service adds the rule above once
# on a computer whose own policy.json lacks it; see docs/UPDATE-SIGNATURES.md.
COPY cosign.pub /usr/share/nizho/containers/nizho.pub
COPY system/containers/nizho.yaml /usr/share/nizho/containers/nizho.yaml
COPY system/nizho-update-trust /usr/libexec/nizho-update-trust
COPY system/systemd/nizho-update-trust.service /usr/lib/systemd/system/nizho-update-trust.service
# Fedora 46 moves the default policy to /usr/share/containers; a file in
# /etc still overrides it, so start from whichever one the release ships.
RUN python3 -c 'import json, os; p="/etc/containers/policy.json"; \
s=p if os.path.exists(p) else "/usr/share/containers/policy.json"; c=json.load(open(s)); \
c.setdefault("transports", {}).setdefault("docker", {})["ghcr.io/nizho-os/nizho"] = \
[{"type": "sigstoreSigned", "keyPath": "/etc/pki/containers/nizho.pub", "signedIdentity": {"type": "matchRepository"}}]; \
json.dump(c, open(p, "w"), indent=4)'
RUN chmod 755 /usr/libexec/nizho-oobe-apply /usr/libexec/nizho-plasma-firstrun /usr/libexec/nizho-update-trust

# Touchpads scroll the content with the fingers ("natural" scrolling), as on
# macOS, Windows and GNOME; KDE's own default is the opposite. KWin reads this
# default at login for every touchpad; System Settings can still turn it off.
RUN printf '[Libinput][Defaults][Touchpad]\nNaturalScroll=true\n' > /etc/xdg/kcminputrc

# Nizho global themes ("look-and-feel"), built from Breeze's. Plasma reads a
# new desktop's wallpaper and panel layout from the global theme, so these
# make the very first frame Nizho: colours, Plasma style, icons, cursor,
# wallpaper, top bar + dock. No splash between login and desktop. Every part
# stays changeable in System Settings.
RUN for v in dark light; do \
      if [ $v = dark ]; then base=org.kde.breezedark.desktop; scheme=Nizho; style=nizho-dark; icons=Nizho; wall=Nizho-Dark; \
      else base=org.kde.breeze.desktop; scheme=NizhoLight; style=nizho-light; icons=Nizho-Light; wall=Nizho-Light; fi; \
      d=/usr/share/plasma/look-and-feel/org.nizho.$v.desktop; \
      cp -a /usr/share/plasma/look-and-feel/$base $d && \
      python3 -c 'import json,sys; p=sys.argv[1]; m=json.load(open(p)); k=m["KPlugin"]; v=sys.argv[2]; \
k.update(Id="org.nizho."+v+".desktop", Name="Nizho "+v.title(), Description="The Nizho "+v+" look"); \
[k.pop(x) for x in list(k) if x.startswith(("Name[","Description["))]; json.dump(m,open(p,"w"),indent=1)' $d/metadata.json $v && \
      f=$d/contents/defaults && \
      kwriteconfig6 --file $f --group kdeglobals --group General --key ColorScheme $scheme && \
      kwriteconfig6 --file $f --group kdeglobals --group Icons --key Theme $icons && \
      kwriteconfig6 --file $f --group plasmarc --group Theme --key name $style && \
      kwriteconfig6 --file $f --group Wallpaper --key Image $wall && \
      kwriteconfig6 --file $f --group kcminputrc --group Mouse --key cursorTheme NizhoCursor && \
      kwriteconfig6 --file $f --group ksplashrc --group KSplash --key Theme None && \
      kwriteconfig6 --file $f --group ksplashrc --group KSplash --key Engine none && \
      cp /usr/share/nizho/nizho-layout.js $d/contents/layouts/org.kde.plasma.desktop-layout.js || exit 1; \
    done && \
    kwriteconfig6 --file /etc/skel/.config/kdeglobals --group KDE --key LookAndFeelPackage org.nizho.dark.desktop && \
    kwriteconfig6 --file /etc/xdg/kdeglobals --group KDE --key LookAndFeelPackage org.nizho.dark.desktop && \
    printf '[KSplash]\nEngine=none\nTheme=None\n' > /etc/skel/.config/ksplashrc

# Firewall on by default: the Nizho zone rejects unsolicited incoming
# connections (Fedora KDE's default zone allows ports 1025-65535). nizhod
# checks it and the Privacy dashboard shows it.
# greenboot: health checks after each boot. If a new version fails them, the
# computer restarts to retry (3 boots) and then goes back to the previous
# version on its own. greenboot-set-rollback-trigger records that version from
# its ExecStop during shutdown, but upstream's unit (v0.16.4 and main) has no
# shutdown conflict, so systemd never stopped it and ExecStop never ran:
# "Boot counter exhausted but no next-deployment-id set" (VM test 2026-10-11).
# Our drop-in adds Conflicts/Before=final.target (files stage); with it the
# same test rolled back unattended and a healthy update stayed.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked dnf install --setopt=keepcache=True -y -q \
      firewalld greenboot greenboot-default-health-checks && \
    systemctl enable firewalld.service && \
    # No SSH server until the user turns on remote login (decided 2026-11-13): Fedora's presets enable
    # sshd, and only the firewall kept port 22 closed. The preset file also wins on first boot, when
    # systemd applies presets again. The VM test harness reaches the guest over vsock, which
    # systemd-ssh-generator serves without sshd.service.
    printf 'disable sshd.service\ndisable sshd.socket\n' > /usr/lib/systemd/system-preset/10-nizho-no-sshd.preset && \
    systemctl disable sshd.service sshd.socket && \
    # No weekly Fedora install count (decided 2026-12-18): rpm-ostree-countme.timer sends one Fedora
    # mirror request a week carrying a rough install-age number. Updates come from our signed image.
    test -f /usr/lib/systemd/system/rpm-ostree-countme.timer && \
    printf 'disable rpm-ostree-countme.timer\n' > /usr/lib/systemd/system-preset/10-nizho-no-countme.preset && \
    systemctl disable rpm-ostree-countme.timer && \
    for u in $(rpm -ql greenboot | grep -E '^/usr/lib/systemd/system/[^/]+\.service$' | xargs -n1 basename); do \
      systemctl enable "$u" && echo "greenboot: enabled $u"; \
    done
# Small files and binaries: one COPY each from the staging stages above.
# Keep each file's purpose next to its line in the "files" stage; what the
# RUN below does with them:
#  - firewall: Nizho zone (rejects unsolicited incoming connections; Fedora
#    KDE's default zone allows ports 1025-65535) made the default. nizhod checks
#    it and the Privacy dashboard shows it.
#  - kernel hardening: boot options via bootc kargs.d, runtime via sysctl.d.
#  - updates download in the background but never restart the computer on
#    their own: Fedora's bootc-fetch-apply-updates timer runs `bootc upgrade
#    --apply`, which reboots. Keep the timer, drop --apply; the Updates app
#    shows "Restart needed" and the user picks the moment. The timer runs
#    nizho-upgrade, which is `bootc upgrade` unless packages were added to the
#    system image, and then `rpm-ostree upgrade`.
#  - light login screen: the same SDDM theme with look=light and the light
#    wallpaper; nizho-oobe-apply selects it when the user picks Light.
#  - Firefox runs through the bubblewrap sandbox wrapper.
#  - nizhod and nizho-pulsed (read-only org.nizho.pulse, mirrors nizhod) enabled.
#  - time and names after a wrong clock: chrony also asks four time servers by address
#    (so it works without DNS) and nizho-dns-after-clock restarts systemd-resolved once
#    when the clock jumps. Fixes "Server not found" on a dead-battery laptop (Nokia).
#  - nizho-rtc-mode (first boot): when the firmware lists Windows Boot Manager, read
#    the hardware clock as local time like Windows; otherwise Nizho shows a time
#    5 h 30 min off. Changes how Linux reads the clock only, never Windows.
#  - Nizho Plasma styles (nizho-dark/-light): Breeze's colours with Nizho
#    panels (16px corners, 1px border, soft shadow) and popups (corners cut at
#    45 degrees; plasma-style/). Plasma takes every other element from its
#    default style.
# Runtime library for the privacy dots overlay, and the dock (Crystal Dock with
# the Nizho patch, its own layer-shell window, so icons can grow above it;
# see crystal-dock/).
# A late layer: the big package layers above stay cached.
# When ours could not be built, or does not install beside today's libraries, it is Fedora's own package, unpatched.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked --mount=type=bind,from=dock-builder,source=/out,target=/tmp/dock --mount=type=bind,source=system/build,target=/tmp/part \
    dnf install --setopt=keepcache=True -y -q gtk4-layer-shell && \
    sh /tmp/part/nizho-part take /tmp/dock && \
    { sh /tmp/part/nizho-part is-out dock || \
      sh /tmp/part/nizho-part try dock -- sh -c 'dnf install --setopt=keepcache=True -y -q /tmp/dock/crystal-dock-*.rpm && rpm -q crystal-dock'; } && \
    { rpm -q crystal-dock || dnf install --setopt=keepcache=True -y -q crystal-dock; } && \
    test -x /usr/bin/crystal-dock
# Picking an item in the clipboard history (Meta + V) pastes it, as on Windows.
# Without the program that pastes, or when Plasma's popup has changed, KDE's popup stays as it is.
RUN --mount=type=bind,from=wheel-builder,source=/out/paste,target=/tmp/paste --mount=type=bind,source=system/build,target=/tmp/part \
    --mount=type=bind,source=desktop/clipboard/patch-popup.sh,target=/tmp/patch-popup.sh \
    d=/usr/lib64/qt6/qml/org/kde/plasma/private/clipboard && sh /tmp/part/nizho-part take /tmp/paste && \
    { sh /tmp/part/nizho-part is-out paste-program || sh /tmp/part/nizho-part try clipboard-paste $d -- sh /tmp/patch-popup.sh $d; }
# "Convert to" in the Dolphin right-click menu (convert/nizho-convert): ffmpeg for
# sound and video (Fedora's build includes MP3, AAC and H.264 through OpenH264),
# Pillow for pictures, poppler for PDF pages, mat2 for "Remove hidden details".
# The tool runs them with no network.
# The format wheel (nizho-wheel) needs Qt Quick, KGlobalAccel, KWindowSystem and
# LayerShellQt, which Plasma already brings; listed so they stay.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked \
    dnf install --setopt=keepcache=True -y -q ffmpeg-free python3-pillow poppler-utils mat2 tesseract tesseract-langpack-eng \
      qt6-qtdeclarative qt6-qtmultimedia kf6-kglobalaccel kf6-kwindowsystem layer-shell-qt
# Git, offered next to VARA in setup's Advanced options.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked \
    dnf install --setopt=keepcache=True -y -q git-core
# restic, from Fedora's own repository, for nizho-backup.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked \
    dnf install --setopt=keepcache=True -y -q restic
# Metric-compatible stand-ins for Microsoft's Calibri (Carlito, OFL-1.1), Cambria (Caladea, Apache-2.0),
# Arial, Times New Roman and Courier New (Liberation, OFL-1.1), so Word and Excel files keep their line
# and page breaks in LibreOffice. libreoffice-core already requires them in Fedora 44; this keeps them
# installed even if LibreOffice's dependencies change.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked \
    dnf install --setopt=keepcache=True -y -q google-carlito-fonts google-crosextra-caladea-fonts \
      liberation-sans-fonts liberation-serif-fonts liberation-mono-fonts
# The setup titles use Noto Serif (Crest will, once its pages have text); named here so it stays installed.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked \
    dnf install --setopt=keepcache=True -y -q google-noto-serif-fonts
# Packages a mainstream desktop ships. In Fedora 44 the KDE environment above already pulls in all of
# these except the scanner ones; naming them keeps them if Fedora's groups change.
#  - accessibility: the Orca screen reader, its speech service and voice, and Plasma's on-screen keyboard.
#  - hardware: firmware updates (fwupd starts only when asked over D-Bus), Thunderbolt device approval,
#    and sound firmware for Intel laptops that use SOF.
#  - printing: CUPS and its filters.
#  - fonts for the setup's language list: Tamil, Hindi, and Chinese, Japanese and Korean.
#  - scanning (new): SANE drivers and Skanpage, a small KDE scanning app.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked \
    dnf install --setopt=keepcache=True -y -q \
      orca speech-dispatcher espeak-ng plasma-keyboard \
      fwupd bolt alsa-sof-firmware \
      cups cups-filters \
      default-fonts-ta default-fonts-hi default-fonts-cjk-sans \
      sane-backends-drivers-scanners skanpage
# Typing Tamil and Hindi: fcitx5 and its m17n tables. Nothing runs until nizho-typing turns it on.
# Without the weak dependencies: its GTK and Qt modules are not needed on Wayland.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked \
    dnf install --setopt=keepcache=True --setopt=install_weak_deps=False -y -q fcitx5 fcitx5-m17n && \
    rm -f /etc/xdg/autostart/org.fcitx.Fcitx5.desktop
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part try typing -- bash /tmp/part/fedora-changes typing
# Remove two Fedora packages that only fail on Nizho:
#  - PackageKit-command-not-found: PackageKit never runs on an image-based system, so every mistyped
#    command in a terminal printed a "PackageKit unit failed" error.
#  - imsettings: an X11 input-method starter that exits with an error at every sign-in. Plasma on
#    Wayland sets up input methods itself (System Settings > Keyboard > Virtual Keyboard).
# Those that this Fedora does not have are already as they should be.
RUN there=$(rpm -q --qf '%{NAME}\n' PackageKit-command-not-found imsettings imsettings-qt imsettings-libs | grep -v ' ' || true); \
    { [ -z "$there" ] || dnf remove -y -q $there; } && \
    ! rpm -q PackageKit-command-not-found >/dev/null && ! rpm -q imsettings >/dev/null
# Discover without its PackageKit parts: PackageKit never runs on an image-based system, so Discover showed
# "There was an issue during the update or installation process" at every start. Flatpak apps and firmware stay.
RUN had=$(rpm -q --qf '%{NAME}\n' plasma-discover plasma-discover-flatpak fwupd | grep -v ' ' || true); \
    there=$(rpm -q --qf '%{NAME}\n' plasma-discover-packagekit plasma-discover-offline-updates | grep -v ' ' || true); \
    { [ -z "$there" ] || dnf remove -y -q --no-autoremove $there; } && \
    ! rpm -q plasma-discover-packagekit >/dev/null && ! rpm -q plasma-discover-offline-updates >/dev/null && \
    { [ -z "$had" ] || rpm -q $had >/dev/null; }
# No daily fetch of the DNS root key: unbound-anchor.timer (Fedora; it comes with unbound-libs, which the IPsec
# VPN part needs) asks the usual DNS server first and, when that gives no signed answer, the root servers directly,
# past the DNS server that was chosen. unbound itself is not in the image. The programs that can read the key
# (IPsec VPN, gnutls) find it in the image, and it changes with a system update. Fedora's preset turns the timer
# on, so ours says off.
RUN test -f /usr/lib/systemd/system/unbound-anchor.timer && test -s /etc/unbound/dnssec-root.key && \
    printf 'disable unbound-anchor.timer\n' > /usr/lib/systemd/system-preset/10-nizho-no-root-key-fetch.preset && \
    systemctl disable unbound-anchor.timer && \
    ! systemctl is-enabled -q unbound-anchor.timer
# Apps come from Flathub only: App Library, the first-apps window and the app updates use it for each account.
# Fedora's service adds registry.fedoraproject.org as a second source for everybody at the first start, and
# Discover then asks it too. Off here, so new installations do not get it. It runs once per installation, so a
# computer that already has that source keeps it, with the apps from it. To add it:
# sudo systemctl start flatpak-add-fedora-repos.service
RUN test -f /usr/lib/systemd/system/flatpak-add-fedora-repos.service && \
    printf 'disable flatpak-add-fedora-repos.service\n' > /usr/lib/systemd/system-preset/10-nizho-no-fedora-flatpaks.preset && \
    systemctl disable flatpak-add-fedora-repos.service && \
    ! systemctl is-enabled -q flatpak-add-fedora-repos.service
# Firmware lists are not shared with other computers on the network: fwupd's helper for that (passim) would
# announce this computer, which avahi refuses here, so it failed at every firmware check.
RUN mkdir -p /etc/fwupd && touch /etc/fwupd/fwupd.conf && \
    sed -i '/^P2pPolicy=/d' /etc/fwupd/fwupd.conf && \
    { grep -qx '\[fwupd\]' /etc/fwupd/fwupd.conf || printf '[fwupd]\n' >> /etc/fwupd/fwupd.conf; } && \
    sed -i 's/^\[fwupd\]$/[fwupd]\nP2pPolicy=nothing/' /etc/fwupd/fwupd.conf && \
    test "$(grep -c '^P2pPolicy=nothing$' /etc/fwupd/fwupd.conf)" = 1 && \
    ln -sf /dev/null /etc/systemd/system/passim.service
# Remove abrt, Fedora's crash reporter. It runs several services at every boot and a tray applet at every
# sign-in (about 15 MiB), and collects crashes to report them to Fedora. systemd-coredump keeps the dumps
# and DrKonqi still shows the crash dialog; it sends a report to KDE only if the user chooses to. The SELinux
# alert package stays (selinux-popup below hides its pop-up), and gdb stays for DrKonqi's backtraces (abrt pulled it in, so it is marked first;
# a Fedora release that no longer pulls in abrt or gdb gets gdb installed here, and nothing to remove).
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked \
    { rpm -q gdb-headless >/dev/null || dnf install --setopt=keepcache=True -y -q gdb-headless; } && \
    dnf mark user -y -q gdb-headless && \
    # What must not go with it, as far as this Fedora has it.
    had=$(rpm -q --qf '%{NAME}\n' plasma-workspace plasma-drkonqi gdb-headless setroubleshoot-server kmail korganizer | grep -v ' ' || true) && \
    abrt=$(rpm -qa 'abrt*' --qf '%{NAME}\n') && { [ -z "$abrt" ] || dnf remove -y -q $abrt; } && \
    ! rpm -qa '*abrt*' | grep -q . && \
    test ! -e /etc/xdg/autostart/org.freedesktop.problems.applet.desktop && \
    rpm -q $had >/dev/null
# Hotspot: what /usr/libexec/nizho-hotspot-devices runs by fixed path. iw reads the joined devices,
# nft holds the rule that stops a blocked address.
RUN --mount=type=cache,target=/var/cache/libdnf5,sharing=locked \
    dnf install --setopt=keepcache=True -y -q iw nftables && \
    test -x /usr/sbin/iw && test -x /usr/sbin/nft && test -x /usr/bin/nmcli && test -x /usr/bin/systemd-run && test -x /usr/bin/pkexec
COPY --from=files / /
# Hotspot: turning blocked addresses away (hotspot-refuse in system/build/fedora-changes).
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part try hotspot-refuse /etc/sysconfig/wpa_supplicant -- bash /tmp/part/fedora-changes hotspot-refuse
RUN chmod 755 /usr/libexec/nizho-hotspot-devices /usr/lib/NetworkManager/dispatcher.d/no-wait.d/50-nizho-hotspot && \
    ln -s no-wait.d/50-nizho-hotspot /usr/lib/NetworkManager/dispatcher.d/50-nizho-hotspot && \
    test -x /usr/lib/NetworkManager/dispatcher.d/50-nizho-hotspot && \
    chmod 755 /usr/lib/NetworkManager/dispatcher.d/no-wait.d/60-nizho-home && \
    ln -s no-wait.d/60-nizho-home /usr/lib/NetworkManager/dispatcher.d/60-nizho-home && \
    test -x /usr/lib/NetworkManager/dispatcher.d/60-nizho-home && \
    chmod 755 /usr/lib/NetworkManager/dispatcher.d/no-wait.d/70-nizho-recheck && \
    ln -s no-wait.d/70-nizho-recheck /usr/lib/NetworkManager/dispatcher.d/70-nizho-recheck && \
    test -x /usr/lib/NetworkManager/dispatcher.d/70-nizho-recheck && test -x /usr/bin/busctl
RUN fc-cache -s /usr/share/fonts/nizho-doto /usr/share/fonts/nizho-departure-mono && fc-list : family | grep -qx 'Departure Mono'
# The calendar reminders, the battery's tuned profiles and the programs that save power (system/build/fedora-changes).
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part try calendar-memory /etc/xdg/autostart/org.kde.kalendarac.desktop -- bash /tmp/part/fedora-changes calendar-memory
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part try battery-profiles /etc/tuned/ppd.conf -- bash /tmp/part/fedora-changes battery-profiles
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part try power-programs -- bash /tmp/part/fedora-changes power-programs
# No pop-up about SELinux at sign-in; the journal keeps each refusal (selinux-popup in system/build/fedora-changes).
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part try selinux-popup /etc/xdg/autostart/sealertauto.desktop -- bash /tmp/part/fedora-changes selinux-popup
# Memory: rsyslog duplicates journald, atd is unused, and ModemManager starts from a udev rule when a
# modem appears (the rule file is copied above). Fedora already starts CUPS only on demand
# (cups.socket and cups.path, not cups.service). A service that this Fedora does not have needs no switching off.
# cups-browsed stays off: it would add every printer that a device on a home network announces, without a question.
RUN for u in rsyslog.service atd.service ModemManager.service cups-browsed.service; do \
      [ ! -e /usr/lib/systemd/system/$u ] || { systemctl disable $u && ! systemctl is-enabled -q $u; } || exit 1; \
    done && \
    systemctl is-enabled -q NetworkManager.service && \
    { ! systemctl is-enabled -q cups.service || echo '::warning::Fedora starts CUPS at every start now'; } && \
    { systemctl is-enabled -q cups.socket cups.path || systemctl is-enabled -q cups.service || echo '::warning::CUPS does not start on demand'; }
# Windows programs open with Nizho's handler (Bottles if installed, else a short explanation), and .deb and
# AppImage files with a short explanation. Users can
# override it in Dolphin (Open with... > Remember) or System Settings > Default Applications; their
# ~/.config/mimeapps.list wins. Should Fedora ship this file one day, its default apps stay, except for these types.
RUN f=/etc/xdg/mimeapps.list; [ ! -e $f ] || mv $f /tmp/mimeapps.fedora; printf '%s\n' '[Default Applications]' 'application/vnd.microsoft.portable-executable=org.nizho.windows-app.desktop' 'application/x-msdownload=org.nizho.windows-app.desktop' 'application/x-ms-dos-executable=org.nizho.windows-app.desktop' 'application/x-msi=org.nizho.windows-app.desktop' 'application/x-rpm=org.nizho.rpm.desktop' 'application/vnd.debian.binary-package=org.nizho.other-package.desktop' 'application/vnd.appimage=org.nizho.other-package.desktop' 'application/x-iso9660-appimage=org.nizho.other-package.desktop' > $f && \
    if [ -e /tmp/mimeapps.fedora ]; then \
      awk -F= 'NR==FNR{ours[$1]=1; next} /^\[/{on=($0=="[Default Applications]"); next} on&&NF>1&&!($1 in ours)' $f /tmp/mimeapps.fedora > /tmp/mimeapps.more && \
      cat /tmp/mimeapps.more >> $f && rm /tmp/mimeapps.more /tmp/mimeapps.fedora; \
    fi
# Links the browser may not hand to an app: terminal connections and LibreOffice commands and server links (system/nizho-link-types).
COPY system/nizho-link-types /tmp/nizho-link-types
RUN python3 -I /tmp/nizho-link-types /usr/share/applications/mimeinfo.cache /etc/xdg/mimeapps.list && rm /tmp/nizho-link-types
# Session lock screen (Meta+L): the Nizho clock placement, and the wait after five wrong passwords. The wait is in the PAM
# service "kde", which only this lock screen asks; sign-in, sudo and the disk password do not. If Plasma's or Fedora's
# files changed, or the wait could not be built, it is KDE's own lock screen, as a whole.
RUN --mount=type=bind,source=desktop/lockscreen,target=/tmp/lockscreen --mount=type=bind,source=system/build,target=/tmp/part \
    --mount=type=bind,from=wheel-builder,source=/out/lock-wait,target=/tmp/lock-wait \
    d=/usr/share/plasma/shells/org.kde.plasma.desktop/contents/lockscreen so=/usr/lib64/security/pam_nizho_lock_wait.so && \
    sh /tmp/part/nizho-part take /tmp/lock-wait && \
    { sh /tmp/part/nizho-part is-out lockscreen || \
      sh /tmp/part/nizho-part try lockscreen $d /etc/pam.d/kde $so -- sh -ec "install -m 755 /tmp/lock-wait/usr/lib64/security/pam_nizho_lock_wait.so $so; \
        python3 -I /tmp/lockscreen/nizho-lockscreen-patch.py $d /etc/pam.d/kde /usr/libexec $so"; }
# No music title, artist or buttons on the lock screen: anyone passing by could read them. A default for every account;
# System Settings > Screen Locking > Configure Appearance turns them on. Appended, so a file from Fedora is kept.
RUN printf '\n[Greeter][LnF][General]\nshowMediaControls=false\n' >> /etc/xdg/kscreenlockerrc
# Stop the build if Plasma renames that setting.
RUN d=/usr/share/plasma/shells/org.kde.plasma.desktop/contents/lockscreen && \
    grep -q '<entry name="showMediaControls" type="Bool">' $d/config.xml && grep -q 'active: config.showMediaControls$' $d/LockScreenUi.qml
# Nizho's greenboot checks sit next to the ones the greenboot package installed
# above. Fail the build if the package's own checks are missing.
# Its DNS check is switched off: it is required, and fails when a server named in /etc/ostree/remotes.d has no
# address. A start without internet would then count as a broken version. Nizho updates from no such server.
RUN chmod 755 /usr/libexec/nizho-greenboot-unit-check /usr/lib/greenboot/check/required.d/2?_nizho_*.sh /usr/lib/greenboot/check/wanted.d/2?_nizho_*.sh /usr/lib/greenboot/green.d/2?_nizho_*.sh /usr/lib/greenboot/red.d/2?_nizho_*.sh && \
    test -f /usr/lib/greenboot/check/required.d/01_repository_dns_check.sh && \
    sed -i 's/^DISABLED_HEALTHCHECKS=.*/DISABLED_HEALTHCHECKS=("01_repository_dns_check.sh")/' /etc/greenboot/greenboot.conf && \
    grep -qx 'DISABLED_HEALTHCHECKS=("01_repository_dns_check.sh")' /etc/greenboot/greenboot.conf
RUN chmod 755 /usr/bin/nizho-backup /usr/bin/nizho-import /usr/bin/nizho-hwreport /usr/libexec/nizho-update-gate /usr/libexec/nizho-app-update /usr/libexec/nizho-app-update-perms && \
    systemctl --global enable nizho-speakers-hp-8dcd.service nizho-backup.timer nizho-priority.service nizho-app-update.timer nizho-crest.service
# avahi finds printers and other devices on home networks but does not announce this computer: no name, no
# address, no services, on any network. Browsing does not need publishing. The zone nizho turns away mDNS from
# outside, so nothing is found on other networks; nizho-home lets it in, and there this setting is what keeps
# avahi from answering. Someone who wants to announce the computer sets disable-publishing=no in /etc.
# Fail the build if the file is there and the setting did not land.
# Crash dumps: does systemd read our limits?
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part try crash-limits -- bash /tmp/part/fedora-changes crash-limits
# distrobox downloads host-spawn from GitHub, with no checksum, when it asks for a newer one than nizho-dev's wrapper says it is.
# If this warns: look at what the newer one is needed for, then raise the version in HOST_SPAWN (system/nizho-dev) and BASE.
RUN asked=$(sed -n 's/^host_spawn_version="\(.*\)"$/\1/p' /usr/bin/distrobox-host-exec) && \
    says=$(sed -n 's/.* = --version \] && exec echo //p' /usr/bin/nizho-dev) && \
    echo "host-spawn: distrobox asks for $asked, nizho-dev says $says" && \
    { { [ -n "$asked" ] && [ -n "$says" ] && [ "$(printf '%s\n%s\n' "$asked" "$says" | sort -V | head -n 1)" = "$asked" ]; } || \
      echo "::warning::distrobox may download its own host-spawn from GitHub: see HOST_SPAWN in system/nizho-dev"; }
# DHCP without the computer's name: NetworkManager reads both values, and no file in /etc turns them back on.
RUN NetworkManager --print-config > /tmp/nm.conf && \
    grep -qx 'ipv4.dhcp-send-hostname=0' /tmp/nm.conf && grep -qx 'ipv6.dhcp-send-hostname=0' /tmp/nm.conf && \
    ! grep -qE '^ipv[46]\.dhcp-send-hostname=(1|true|yes)' /tmp/nm.conf && rm /tmp/nm.conf
# DHCPv6 identifier from the card's address: NetworkManager reads both values, and each is set only once.
RUN NetworkManager --print-config > /tmp/nm6.conf && \
    grep -qx 'ipv6.dhcp-duid=ll' /tmp/nm6.conf && grep -qx 'ipv6.dhcp-iaid=mac' /tmp/nm6.conf && \
    test "$(grep -cE '^ipv6\.dhcp-(duid|iaid)=' /tmp/nm6.conf)" = 2 && rm /tmp/nm6.conf
RUN if [ -f /etc/avahi/avahi-daemon.conf ]; then \
      sed -i -e '/^disable-publishing=/d' -e '/^\[publish\]$/a disable-publishing=yes' /etc/avahi/avahi-daemon.conf && \
      grep -qx 'disable-publishing=yes' /etc/avahi/avahi-daemon.conf; \
    else echo 'avahi is not in this image; nothing to set'; fi
RUN sed -i 's/^DefaultZone=.*/DefaultZone=nizho/' /etc/firewalld/firewalld.conf && \
    rpm -q bubblewrap iproute firewalld >/dev/null && \
    grep -q '^DefaultZone=nizho' /etc/firewalld/firewalld.conf && \
    chmod 755 /usr/libexec/nizho-logo-end /usr/libexec/nizho-apply-look /usr/libexec/nizho-look-button /usr/libexec/nizho-wallpaper /usr/libexec/nizho-arm-boot-counter /usr/libexec/nizho-phone-link /usr/libexec/nizho-home-network /usr/libexec/nizho-send-port /usr/libexec/nizho-remote-login /usr/libexec/nizho-sign-in /usr/libexec/nizho-stale-trigger-check /usr/libexec/nizho-kalendarac-if-used /usr/libexec/nizho-shell-run /usr/libexec/nizho-rtc-mode /usr/libexec/nizho-hide-system-image /usr/libexec/nizho-dns-after-clock /usr/libexec/nizho-meeting-wait /usr/libexec/nizho-image-ref-check /usr/libexec/nizho-display-scale /usr/libexec/nizho-flatpak-defaults /usr/bin/firefox-sandbox /usr/bin/nizho-convert /usr/bin/nizho /usr/bin/nizho-dev /usr/libexec/nizho-system-add /usr/libexec/nizho-open-rpm /usr/libexec/nizho-upgrade /usr/libexec/nizho-crest-switch /usr/libexec/nizho-crest-timer && \
    mkdir -p /usr/lib/systemd/system/bootc-fetch-apply-updates.service.d && \
    printf '[Service]\nExecStart=\nExecStart=/usr/libexec/nizho-upgrade upgrade --quiet\n' \
      > /usr/lib/systemd/system/bootc-fetch-apply-updates.service.d/10-nizho-no-auto-reboot.conf && \
    cp -a /usr/share/sddm/themes/nizho /usr/share/sddm/themes/nizho-light && \
    sed -i -e 's/^look=.*/look=light/' \
           -e 's|^background=.*|background=/usr/share/nizho/wallpapers/login-light.png|' \
           /usr/share/sddm/themes/nizho-light/theme.conf && \
    sed -i -e 's/^Name=.*/Name=Nizho Light/' -e 's/^Theme-Id=.*/Theme-Id=nizho-light/' \
           /usr/share/sddm/themes/nizho-light/metadata.desktop && \
    for t in nizho:dark nizho-light:light; do \
      base=${t%%:*}; look=${t##*:}; blue=$base-blue; \
      if [ $base = nizho-light ]; then blue=nizho-light-blue; fi; \
      cp -a /usr/share/sddm/themes/$base /usr/share/sddm/themes/$blue && \
      sed -i -e 's/^accent=.*/accent=#4f86ff/' \
             -e "s|^background=.*|background=/usr/share/nizho/wallpapers/default-$look-blue.png|" \
             /usr/share/sddm/themes/$blue/theme.conf && \
      grep -q '^accent=#4f86ff' /usr/share/sddm/themes/$blue/theme.conf && \
      sed -i -e "s/^Name=.*/Name=Nizho $look blue/" -e "s/^Theme-Id=.*/Theme-Id=$blue/" \
             /usr/share/sddm/themes/$blue/metadata.desktop || exit 1; \
    done && \
    mv /usr/bin/firefox /usr/bin/firefox-unwrapped && \
    ln -sf firefox-sandbox /usr/bin/firefox && \
    for v in dark light; do \
      d=/usr/share/plasma/desktoptheme/nizho-$v && \
      if [ $v = dark ]; then n=Dark; else n=Light; fi && \
      cp /usr/share/plasma/desktoptheme/breeze-$v/plasmarc $d/ && \
      printf '{"KPlugin": {"Id": "nizho-%s", "Name": "Nizho %s", "Description": "Breeze %s with Nizho panels and popups", "License": "LGPL-2.1-or-later"}, "X-Plasma-API": "5.0"}\n' \
        $v $n $n > $d/metadata.json && \
      # The text colours that can be read on Breeze's panels stay, the others come from our scheme (desktop/plasma-style/text-colours.py). \
      if [ $v = dark ]; then scheme=Nizho; else scheme=NizhoLight; fi && \
      python3 -I /tmp/text-colours.py /usr/share/plasma/desktoptheme/breeze-$v/colors /usr/share/color-schemes/$scheme.colors > $d/colors || exit 1; \
    done && rm /tmp/text-colours.py && \
    printf '\n# Nizho: also ask these time servers by address. With a dead clock battery the date\n# starts wrong, DNS then rejects every answer, and a time service that needs DNS\n# can never fix the date. Cloudflare and Google answer on fixed addresses.\nserver 162.159.200.1 iburst\nserver 162.159.200.123 iburst\nserver 216.239.35.0 iburst\nserver 216.239.35.4 iburst\n' >> /etc/chrony.conf && \
    mkdir -p /usr/share/nizho/nizhosetup && \
    cp -a /var/home/nizhosetup/.bash_profile /var/home/nizhosetup/.hushlogin /usr/share/nizho/nizhosetup/ && \
    systemctl enable nizho-logo-ahead.service nizhod.service nizho-home-watch.service nizho-pulsed.service nizho-rtc-mode.service nizho-hide-system-image.service nizho-dns-after-clock.service nizho-image-ref-check.service nizho-update-trust.service nizho-remote-login-resume.service nizho-disk-unlock.service nizho-from-arkaos.service nizho-from-arkaos-users.service

# The sound system does not ask networks for AirPlay speakers. Our file says so (system/pipewire-no-airplay.conf);
# the build stops when Fedora's file no longer looks at that setting, or when another file starts the search.
RUN test -s /usr/share/pipewire/pipewire.conf.d/60-nizho-no-airplay.conf && \
    for f in $(grep -RlF raop-discover /usr/share/pipewire/pipewire.conf /usr/share/pipewire/pipewire.conf.d); do \
        test "${f##*/}" = 50-raop.conf && grep -qF 'condition = [ { module.raop = !false } ]' "$f" || exit 1; \
    done

# The brlapi package made a braille key while it was installed, the same for everyone who gets this image. Each computer
# makes its own at its first start (system/nizho-braille-key). Keep this after the last package; the last step checks.
RUN rm -f /etc/brlapi.key && systemctl enable nizho-braille-key.service

# Keep tools for developers and theme authors out of the launcher, search and
# "Open with". They stay installed and run from a terminal. The same goes for Crystal Dock, which nizho-dock-start
# starts, and for the PIM Data Exporter, which saves and restores mail, contacts and calendars.
RUN for f in gcdmaster org.kde.contactprintthemeeditor org.kde.contactthemeeditor \
      org.kde.drkonqi.coredump.gui org.kde.headerthemeeditor org.kde.kdebugsettings \
      crystal-dock org.kde.akonadi.pimdataexporter org.kde.pimdataexporter pimdataexporter; do \
      d=/usr/share/applications/$f.desktop; [ -f "$d" ] || continue; \
      grep -q '^NoDisplay=true' "$d" || sed -i '0,/^\[Desktop Entry\]/s//[Desktop Entry]\nNoDisplay=true/' "$d"; \
    done

# KDE's apps under the names people look for ("Files", with "Dolphin" under it).
COPY desktop/app-names/plain-names.py /tmp/plain-names.py
RUN python3 -I /tmp/plain-names.py && rm /tmp/plain-names.py

# Built binaries go in LAST: they change on every Rust edit, and anything after
# a changed layer rebuilds. Units and configs that reference them are installed
# (and enabled) above; nothing in between executes them. nizho-bar / nizho-dock /
# nizho-launcher are not shipped: Plasma's panel, Crystal Dock and the
# org.nizho.launcher widget replace them (the old ones are in git history,
# before 0d707ca).
COPY --from=bins / /
# The privacy dashboard, App permissions, Sound, Wi-Fi and Bluetooth are pages of Settings now. Their names stay, so dock
# pins, launchers and menu entries keep working; Settings opens the page the name stands for.
RUN ln -s nizho-settings-gtk /usr/bin/nizho-dashboard && \
    ln -s nizho-settings-gtk /usr/bin/nizho-perms && \
    ln -s nizho-settings-gtk /usr/bin/nizho-sound && \
    ln -s nizho-settings-gtk /usr/bin/nizho-wifi && \
    ln -s nizho-settings-gtk /usr/bin/nizho-bluetooth
RUN chmod 755 /usr/bin/nizhod /usr/bin/nizho-pulsed /usr/bin/nizho-oobe \
      /usr/bin/nizho-dashboard /usr/bin/nizho-wifi /usr/bin/nizho-update \
      /usr/bin/nizho-hotkeys /usr/bin/nizho-capsule /usr/bin/nizho-perms \
      /usr/bin/nizho-settings-gtk /usr/bin/nizho-welcome /usr/bin/nizho-sound \
      /usr/bin/nizho-bluetooth /usr/bin/nizho-privacy-tray /usr/bin/nizho-privacy-dots /usr/bin/nizho-priority /usr/bin/nizho-meeting /usr/bin/nizho-hotspot \
      /usr/libexec/nizho-install /usr/bin/nizho-install-ui \
      /usr/bin/nizho-send /usr/libexec/nizho-send-page \
      /usr/libexec/nizho-screen-saver /usr/libexec/nizho-screen-saver-view
# The screen saver's picture was linked against another stage's Qt and libkscreen: everything it needs must be here.
# It also asks PipeWire what is being recorded.
RUN ! ldd /usr/libexec/nizho-screen-saver-view | grep 'not found' && \
    test -x /usr/bin/pw-dump && test -f /usr/lib64/qt6/qml/QtQuick/qmldir

# The gestures plugin and Crest's at the top edge (desktop/kwin-gestures/, desktop/kwin-crest-edge/). KWin
# ignores or crashes on a plugin built for another release, so both are left out if this image's kwin is not
# the one they were built for.
RUN --mount=type=bind,from=gestures-builder,source=/,target=/tmp/kwin --mount=type=bind,source=system/build,target=/tmp/part \
    here=$(rpm -q kwin --qf '%{VERSION}-%{RELEASE}') && there=$(cat /tmp/kwin/kwin-version) && \
    for id in swipes crest-edge; do \
      if [ "$here" = "$there" ]; then cp -r /tmp/kwin/out/$id/. /; \
      else sh /tmp/part/nizho-part out $id "built for KWin $there, but the image has $here"; fi || exit 1; \
    done

# Can the desktop's QML be compiled for this image (below)? The tool has to be of the same Qt; it is in a -devel package,
# which the image does not carry. Without it Qt compiles at the first use, as in any Fedora.
RUN --mount=type=bind,from=gestures-builder,source=/,target=/tmp/kwin --mount=type=bind,source=system/build,target=/tmp/part \
    sh /tmp/part/nizho-part try compiled-desktop -- sh -ec '\
      gen=/tmp/kwin/usr/lib64/qt6/libexec/qmlcachegen; here="qmlcachegen $(rpm -q qt6-qtdeclarative --qf "%{VERSION}")"; there=$($gen --version); \
      [ "$there" = "$here" ] || { echo "error: the tool is $there, the image has $here"; exit 1; }; \
      t=$(mktemp -d); echo "import QtQml; QtObject {}" > $t/One.qml; $gen --only-bytecode -o $t/One.qmlc $t/One.qml; test -s $t/One.qmlc; rm -r $t'

# The apps of Fedora that App Library shows, without those the image has. After every step that adds or removes an app.
RUN --mount=type=bind,from=fedora-apps-builder,source=/out,target=/tmp/apps --mount=type=bind,source=system/build,target=/tmp/part \
    --mount=type=bind,source=scripts/make-fedora-apps.py,target=/tmp/make-fedora-apps.py \
    sh /tmp/part/nizho-part take /tmp/apps && \
    { sh /tmp/part/nizho-part is-out fedora-apps || sh /tmp/part/nizho-part try fedora-apps /usr/share/nizho/fedora-apps -- \
        sh -c 'rpm -qa --qf "%{NAME}\n" | python3 -I /tmp/make-fedora-apps.py install /tmp/apps /usr/share/nizho/fedora-apps /usr/share/applications'; }

# Takes away what belongs to the parts that were left out, and writes the list that Settings and nizho-upgrade show.
# After every step that puts files in the image.
RUN --mount=type=bind,source=system/build,target=/tmp/part sh /tmp/part/nizho-part finish

# Compile the desktop's QML now. Files in an image have no time, and Qt keeps the compiled form only of files that have
# one, so Plasma and our bar, dock and Crest were compiled again at every sign-in. Must come after every step that adds
# or changes QML, so after "nizho-part finish" too: Qt takes the compiled file without comparing it with the source.
RUN --mount=type=bind,from=gestures-builder,source=/,target=/tmp/kwin --mount=type=bind,source=system/build,target=/tmp/part \
    --mount=type=bind,source=scripts/make-qml-cache.sh,target=/tmp/make-qml-cache.sh \
    sh /tmp/part/nizho-part is-out compiled-desktop || \
    bash /tmp/make-qml-cache.sh /tmp/kwin/usr/lib64/qt6/libexec/qmlcachegen $(ls -d /usr/share/plasma /usr/share/nizho-crest /usr/share/nizho-ribbon-dock /usr/lib64/qt6/qml/org/nizho 2>/dev/null)

# Keep updates small: leave out the package manager's logs, which differ on every build, and give the
# files that no Fedora package owns a piece of their own (the script says why). Must stay last.
RUN --mount=type=bind,source=scripts/mark-own-files.py,target=/tmp/mark-own-files.py \
    rm -f /var/log/dnf5.log* && \
    if [ -e /etc/brlapi.key ] || [ -L /etc/brlapi.key ]; then echo 'the image has a braille key: remove it after the last package' >&2; exit 1; fi && \
    python3 -I /tmp/mark-own-files.py && \
    bootc container lint
