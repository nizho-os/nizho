# Nizho: send "dnf install" typed in a terminal to the developer container (see system/nizho-dev).
#
# Nizho's system is read-only, so dnf cannot install into it. In an interactive bash this file defines
# shell functions, so that dnf, dnf5 and yum, and sudo followed by one of them, run `nizho-dev dnf ...`
# instead. Nothing is asked: nizho-dev prints one line saying where the package went. The exit status of
# nizho-dev is the exit status of the command.
#
# apt, apt-get, pacman and yay are not on Nizho. Typed there, alone or after sudo, each prints one line that names dnf and
# ends with 127, as a command that is not found does. Nothing is run or translated. A real command, function or alias of
# that name is used instead. A package can have another name in Fedora, so the line says "Try".
#
# `sudo rpm --import KEY` prints one line and does nothing: see below.
#
# Not touched: scripts, bash -c, non-interactive shells, other shells, programs that call /usr/bin/dnf
# themselves, and root. sudo options are not parsed: `sudo -E dnf install x` goes to the real sudo.
#
# To reach the real dnf anyway, use any of:
#   command dnf ...        env dnf ...        /usr/bin/dnf ...
#   (a backslash, \dnf, does not work: it only skips aliases, not functions)
#   NIZHO_DNF=host         (set before the shell starts: no functions are defined)
#   unset -f dnf dnf5 yum sudo
# unset -f apt apt-get pacman yay takes the hints away.
#
# Test hook: NIZHO_DNF_MARKS is a ":" separated list of files whose presence means "inside a container".

[ -n "${BASH_VERSION:-}" ] || return 0
case $- in *i*) ;; *) return 0 ;; esac
[ "${NIZHO_DNF:-}" = host ] && return 0
[ "$EUID" -ne 0 ] || return 0
command -v nizho-dev >/dev/null 2>&1 || return 0

nizho_dnf_marks=${NIZHO_DNF_MARKS:-/run/.containerenv:/run/.toolboxenv}
nizho_dnf_old_ifs=$IFS
IFS=:
for nizho_dnf_mark in $nizho_dnf_marks; do
    if [ -e "$nizho_dnf_mark" ]; then
        IFS=$nizho_dnf_old_ifs
        unset nizho_dnf_marks nizho_dnf_old_ifs nizho_dnf_mark
        return 0
    fi
done
IFS=$nizho_dnf_old_ifs
unset nizho_dnf_marks nizho_dnf_old_ifs nizho_dnf_mark

# With the word "function", because bash replaces the first word of a line by the person's alias of that name, for example
# when ~/.bashrc is read a second time.
function dnf { nizho-dev dnf "$@"; }
function dnf5 { nizho-dev dnf "$@"; }
function yum { nizho-dev dnf "$@"; }

# $1 is the command that was typed; the rest are its arguments.
nizho_use_dnf() {
    local LC_ALL=C name=$1 try="Use dnf."
    shift
    if type -P "$name" >/dev/null; then
        command "$name" "$@"
        return
    fi
    case $name:${1:-} in
        apt:install | apt-get:install | pacman:-S | yay:-S)
            # Not a file, a version or an option: only a name that dnf takes too.
            case ${2:-} in
                '' | [!A-Za-z0-9]* | *[!A-Za-z0-9._+-]* | *.deb | *.pkg.tar*) ;;
                *) [ "${#2}" -gt 80 ] || try="Try: dnf install $2" ;;
            esac
            ;;
    esac
    printf "%s isn't used on Nizho. %s\n" "$name" "$try" >&2
    return 127
}

for nizho_other in apt apt-get pacman yay; do
    # In its posix mode bash takes no function with a "-" in its name.
    case $nizho_other:$SHELLOPTS in apt-get:*posix*) continue ;; esac
    [ -n "$(type -t "$nizho_other")" ] || eval "$nizho_other() { nizho_use_dnf $nizho_other \"\$@\"; }"
done
unset nizho_other

function sudo {
    case ${1:-} in
        dnf | dnf5 | yum)
            shift
            nizho-dev dnf "$@"
            ;;
        rpm)
            # rpm can't keep a key in the read-only system, and its error would end a line of commands joined with &&.
            # Only a plain "--import KEY...": with another option, such as --root, it is meant for something else.
            if [ "${2:-}" = --import ] && [ $# -gt 2 ] && [[ " ${*:3}" != *" -"* ]]; then
                echo "Nothing was imported: dnf gets the key that the package source names." >&2
            else
                command sudo "$@"
            fi
            ;;
        apt | apt-get | pacman | yay)
            # Only while the function above is the one in use, and there is no real command for sudo to run.
            if [ "$(type -t "$1")" = function ] && [[ $(declare -f "$1") == *nizho_use_dnf* ]] && ! type -P "$1" >/dev/null; then
                nizho_use_dnf "$@"
            else
                command sudo "$@"
            fi
            ;;
        *)
            command sudo "$@"
            ;;
    esac
}
