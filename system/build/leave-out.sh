#!/bin/sh
# leave-out.sh ID: takes away everything of ours that would point to a part that is not in the image. nizho-part runs
# it as the last step of the build, when all files are in place. What stood in KDE's or Fedora's files is already back
# (nizho-part try). A widget somebody may have on the desktop or in the top bar is replaced by a stand-in, so its
# place and its settings are still there when the part comes back.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
r=${NIZHO_ROOT:-}
applets=$r/usr/share/plasma/plasmoids

gone() { for path in "$@"; do rm -rf "$r$path"; done; }
# A unit goes with the links that turn it on.
unit() { find "$r/etc/systemd" "$r/usr/lib/systemd" -name "$1" \( -type f -o -type l \) -exec rm -f {} +; }
# Settings of the widget stay (contents/config); the picker does not offer it (NoDisplay); nizho-layout.js looks for
# the file "left-out".
stand_in() {  # PACKAGE FILE
    [ -d "$applets/$1" ] || return 0
    find "$applets/$1/contents" -mindepth 1 -maxdepth 1 ! -name config -exec rm -rf {} +
    mkdir -p "$applets/$1/contents/ui"
    cp "$here/$2" "$applets/$1/contents/ui/main.qml"
    chmod 644 "$applets/$1/contents/ui/main.qml"
    : > "$applets/$1/contents/left-out"
    grep -q '"NoDisplay"' "$applets/$1/metadata.json" ||
        sed -i 's/^\( *\)"KPackageStructure"/\1"NoDisplay": true,\n&/' "$applets/$1/metadata.json"
    grep -q '"NoDisplay": true' "$applets/$1/metadata.json"
}

case ${1:-} in
lockscreen | clipboard-paste | dock | hotspot-refuse | battery-profiles | power-programs | calendar-memory | crash-limits | compiled-desktop | selinux-popup | fedora-apps)
    # KDE's or Fedora's own files are in place, and nothing of ours names what is missing.
    ;;
paste-program)
    gone /usr/libexec/nizho-paste /usr/libexec/nizho-copied /usr/share/applications/org.nizho.paste.desktop
    ;;
wallpaper-opening)
    # The first picture shows the Ribbon folded when it is about to open; now it shows it as it stays.
    for path in "$r"/usr/share/nizho/first/*/*-rest.jpg; do [ ! -f "$path" ] || cp "${path%-rest.jpg}.jpg" "$path"; done
    ;;
moving-wallpaper)
    # Never the plugin as it comes: it asks the location service at every start.
    # The first picture shows the still one by itself; its ready-made pictures are of the moving one.
    gone /usr/share/plasma/wallpapers/com.github.zzag.dynamic /usr/share/wallpapers/Nizho-Ribbon /usr/share/nizho/first
    ;;
first-picture)
    gone /usr/libexec/nizho-first-picture /usr/share/nizho/first
    unit nizho-first-picture.service
    ;;
swipes) gone /usr/lib64/qt6/plugins/kwin/plugins/nizho-gestures.so ;;
crest-edge) gone /usr/lib64/qt6/plugins/kwin/plugins/nizho-crest-edge.so ;;
ribbon-dock)
    # Its service stays: an account that chose the Ribbon has Classic's masked, and nizho-dock-switch, which this service
    # asks first, brings Classic in.
    gone /usr/bin/nizho-ribbon-dock /usr/share/nizho-ribbon-dock /usr/share/applications/org.nizho.ribbon-dock.desktop
    ;;
wheel)
    gone /usr/bin/nizho-wheel /etc/xdg/autostart/nizho-wheel.desktop /usr/share/applications/org.nizho.wheel.desktop \
         /usr/share/kio/servicemenus/nizho-wheel.desktop /usr/share/kio/servicemenus/nizho-wheel-edit.desktop
    ;;
edit-window)
    gone /usr/bin/nizho-edit /usr/share/applications/org.nizho.edit.desktop
    # Entries that open the window go; "Rotate left" and "Rotate right" need none. The edit wheel leaves the
    # edits that need it out by itself.
    for name in image media video; do
        python3 -I "$here/menu-without.py" nizho-edit "$r/usr/share/kio/servicemenus/nizho-edit-$name.desktop"
    done
    ;;
crest)
    # The KWin script nizho-crest-cover stays: the camera and microphone dots need it too.
    gone /usr/bin/nizho-crest /usr/share/nizho-crest /usr/share/applications/org.nizho.crest.desktop \
         /usr/libexec/nizho-crest-switch /usr/lib64/qt6/plugins/kwin/plugins/nizho-crest-edge.so
    unit nizho-crest.service
    ;;
dot-widgets)
    for path in "$applets"/org.nizho.dotclock "$applets"/org.nizho.dot.*; do [ ! -d "$path" ] || stand_in "${path##*/}" stand-in.qml; done
    # The module org.nizho.dot stays: the camera and microphone dots in the top bar import it too, and it needs nothing
    # of Plasma's private modules.
    ;;
desktop-widgets)
    for path in "$applets"/org.nizho.widget.*; do [ ! -d "$path" ] || stand_in "${path##*/}" stand-in.qml; done
    # "Edit widgets" draws them. Without this folder the link in a new account leads to nothing, and Plasma's own
    # desktop is used.
    gone /usr/share/nizho/plasma-desktop
    ;;
top-bar-menu) stand_in org.nizho.quicksettings stand-in-bar.qml ;;
typing)
    gone /usr/bin/nizho-typing /etc/xdg/plasma-workspace/env/nizho-typing.sh /usr/share/m17n/ta-nizho.mim
    # The typing program itself goes too. KWin starts it for every account that chose typing earlier, whether
    # nizho-typing is there or not. If something else in the image needs it, rpm refuses and the build stops.
    programs=$(rpm -qa --qf '%{NAME}\n' 'fcitx*')
    # shellcheck disable=SC2086  # one word for each package
    [ -z "$programs" ] || rpm -e $programs
    for path in "$r"/usr/bin/fcitx* "$r"/usr/libexec/fcitx* "$r"/usr/share/applications/*fcitx* "$r"/etc/xdg/autostart/*fcitx* \
                "$r"/usr/share/dbus-1/services/*fcitx* "$r"/usr/lib/systemd/user/*fcitx*; do
        if [ -e "$path" ] || [ -L "$path" ]; then echo "leave-out.sh: the typing program is still there: $path" >&2; exit 1; fi
    done
    ;;
typing-password)
    gone /usr/lib/systemd/user/plasma-polkit-agent.service.d/50-nizho-typing.conf /usr/libexec/nizho-polkit-agent-env
    # Without it an administrator's password would go through the typing program, so typing is left out as well.
    sh "$NIZHO_PART" is-out typing ||
        sh "$NIZHO_PART" out typing "typing-password is left out, and without it the administrator's password would go through the typing program"
    ;;
*) echo "leave-out.sh: no steps for ${1:-nothing}" >&2; exit 1 ;;
esac
