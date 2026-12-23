# Nizho: keep python, python3 and pip together in a terminal (see system/nizho-dev).
#
# `nizho-dev lang python` puts Python and pip into the developer container. Nizho's own tools run on the
# system's Python, so nothing there is replaced. In an interactive bash this file defines the shell functions
# python, python3, pip and pip3: once the python language is installed, all four run the container's
# python3 (pip as `python3 -m pip`). Until then they run what they ran before.
#
# The system's programs run instead when:
#   a virtual environment is active (VIRTUAL_ENV or CONDA_PREFIX),
#   your own python or pip comes first on PATH (pyenv, conda, uv and the like),
#   the developer container is gone.
#
# Not touched: scripts, bash -c, other shells, root, and a shell inside a container. A script started as
# ./script.py with "#!/usr/bin/env python3" uses the system's Python; `python script.py` uses the container's.
#
# To reach the system's programs: command python3 ..., /usr/bin/python3 ..., or NIZHO_PYTHON=host.
#
# Test hook: NIZHO_PYTHON_MARKS is a ":" separated list of files whose presence means "inside a container".

[ -n "${BASH_VERSION:-}" ] || return 0
case $- in *i*) ;; *) return 0 ;; esac
[ "${NIZHO_PYTHON:-}" = host ] && return 0
[ "$EUID" -ne 0 ] || return 0
command -v nizho-dev >/dev/null 2>&1 || return 0

nizho_python_marks=${NIZHO_PYTHON_MARKS:-/run/.containerenv:/run/.toolboxenv}
nizho_python_old_ifs=$IFS
IFS=:
for nizho_python_mark in $nizho_python_marks; do
    if [ -e "$nizho_python_mark" ]; then
        IFS=$nizho_python_old_ifs
        unset nizho_python_marks nizho_python_old_ifs nizho_python_mark
        return 0
    fi
done
IFS=$nizho_python_old_ifs
unset nizho_python_marks nizho_python_old_ifs nizho_python_mark

# $1 is the name that was typed; the rest are its arguments.
nizho_python() {
    local name=$1 found
    shift
    found=$(type -P "$name")
    case $name:$found in
        *: | *:/usr/* | *:/bin/*) ;;
        # pip's own installs land here; a python here is one you put there.
        pip:"$HOME"/.local/bin/* | pip3:"$HOME"/.local/bin/*) ;;
        *)
            command "$name" "$@"
            return
            ;;
    esac
    if [ -n "${VIRTUAL_ENV:-}${CONDA_PREFIX:-}" ] ||
        [ ! -e "$HOME/.local/state/nizho-dev/python-in-container" ] ||
        ! podman container exists nizho-dev 2>/dev/null; then
        command "$name" "$@"
        return
    fi
    case $name in
        pip | pip3) distrobox enter nizho-dev -- python3 -m pip "$@" ;;
        *) distrobox enter nizho-dev -- python3 "$@" ;;
    esac
}

python() { nizho_python python "$@"; }
python3() { nizho_python python3 "$@"; }
pip() { nizho_python pip "$@"; }
pip3() { nizho_python pip3 "$@"; }
