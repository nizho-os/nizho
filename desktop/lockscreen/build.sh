#!/bin/sh
# Build the lock screen's wait: build.sh OUTPUT [more options for gcc]. Needs gcc and pam-devel.
# nodelete: libpam keeps a function of this module (pam_nizho_lock_wait.c), so the module must never be unloaded.
set -eu
here=$(cd "$(dirname "$0")" && pwd); out=$1; shift
gcc -O2 -Wall -Wextra -Werror -fPIC -shared -Wl,-z,defs,-z,now,-z,nodelete -o "$out" "$@" "$here/pam_nizho_lock_wait.c" -lpam
