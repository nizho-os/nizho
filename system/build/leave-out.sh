#!/bin/sh
# leave-out.sh ID: takes away everything of ours that would point to a part that is not in the image. nizho-part runs
# it as the last step of the build, when all files are in place. What stood in KDE's or Fedora's files is already back
# (nizho-part try).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
r=${NIZHO_ROOT:-}

gone() { for path in "$@"; do rm -rf "$r$path"; done; }

case ${1:-} in
lockscreen | dock | calendar-memory)
    # KDE's or Fedora's own files are in place, and nothing of ours names what is missing.
    ;;
clipboard-paste | paste-program)
    # Without the popup's change nothing starts the program, and it has a right to press keys.
    gone /usr/libexec/nizho-paste /usr/share/applications/org.nizho.paste.desktop
    ;;
moving-wallpaper)
    # Never the plugin as it comes: it asks the location service at every start.
    gone /usr/share/plasma/wallpapers/com.github.zzag.dynamic /usr/share/wallpapers/Nizho-Ribbon
    ;;
swipes) gone /usr/lib64/qt6/plugins/kwin/plugins/nizho-gestures.so ;;
wheel)
    gone /usr/bin/nizho-wheel /etc/xdg/autostart/nizho-wheel.desktop /usr/share/applications/org.nizho.wheel.desktop \
         /usr/share/kio/servicemenus/nizho-wheel.desktop
    ;;
edit-window)
    gone /usr/bin/nizho-edit /usr/share/applications/org.nizho.edit.desktop
    # Entries that open the window go; "Rotate left" and "Rotate right" need none. The edit wheel leaves the
    # edits that need it out by itself.
    for name in image media video; do
        python3 -I "$here/menu-without.py" nizho-edit "$r/usr/share/kio/servicemenus/nizho-edit-$name.desktop"
    done
    ;;
typing)
    gone /usr/bin/nizho-typing /usr/share/m17n/ta-nizho.mim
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
*) echo "leave-out.sh: no steps for ${1:-nothing}" >&2; exit 1 ;;
esac
