# Nizho: send "dnf install" typed in a terminal to the developer container (see system/nizho-dev).
#
# Nizho's system is read-only, so dnf cannot install into it. In an interactive bash this file defines
# shell functions, so that dnf, dnf5 and yum, and sudo followed by one of them, run `nizho-dev dnf ...`
# instead. Nothing is asked: nizho-dev prints one line saying where the package went. The exit status of
# nizho-dev is the exit status of the command.
#
# Not touched: scripts, bash -c, non-interactive shells, other shells, programs that call /usr/bin/dnf
# themselves, and root. sudo options are not parsed: `sudo -E dnf install x` goes to the real sudo.
#
# To reach the real dnf anyway, use any of:
#   command dnf ...        env dnf ...        /usr/bin/dnf ...
#   (a backslash, \dnf, does not work: it only skips aliases, not functions)
#   NIZHO_DNF=host         (set before the shell starts: no functions are defined)
#   unset -f dnf dnf5 yum sudo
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

dnf() { nizho-dev dnf "$@"; }
dnf5() { nizho-dev dnf "$@"; }
yum() { nizho-dev dnf "$@"; }

sudo() {
    case ${1:-} in
        dnf | dnf5 | yum)
            shift
            nizho-dev dnf "$@"
            ;;
        *)
            command sudo "$@"
            ;;
    esac
}
