#!/bin/bash
# check-image.sh runs this. About sleep on the NVIDIA image:
#   1. the copy of the video memory that the driver makes for sleep stays in memory;
#   2. programs are paused while the computer goes to sleep;
#   3. the default image this is built on switches the screens on after waking.
# To extend: a new need goes in as a numbered part here, with a case in
# scripts/test-nvidia-containerfile.py (SleepCheckTest).
set -euo pipefail
root=${NIZHO_CHECK_ROOT:-}   # scripts/test-nvidia-containerfile.py points this at a pretend image
fail() { echo "check-sleep: $1" >&2; exit 1; }

# 1. No options line for the module, in any file, names a place for the copy. Without one the
# open module uses a file inside the kernel's memory file system (os-interface.c,
# os_allocate_temporary_file). With one the copy goes to that disk and stays in its free space
# after waking, and SELinux stops systemd-sleep in the shared temporary folders (HP Victus,
# 27 December 2026: 0 of 9 tries slept with /var/tmp). An empty value also stops sleep.
paths=$(modprobe -c | awk '$1 == "options" && $2 == "nvidia"' | grep -o 'NVreg_TemporaryFilePath[^ ]*' |
        LC_ALL=C sort -u) || true
[ -z "$paths" ] || fail "the driver is told where to save the video memory ($paths); it must stay in memory"

# 2. Programs are paused while the computer goes to sleep: of all the drop-in files for
# systemd-suspend, the last one that sets this is ours. That is only right while the driver
# sleeps through its kernel notifiers (its default), so no file may turn those off.
dropins=$root/usr/lib/systemd/system/systemd-suspend.service.d
last=
while IFS= read -r file; do
    value=$(grep -o 'SYSTEMD_SLEEP_FREEZE_USER_SESSIONS=[A-Za-z0-9]*' "$file" | tail -n 1) || true
    [ -z "$value" ] || last="${file##*/} $value"
done < <(find "$dropins" "$root/etc/systemd/system/systemd-suspend.service.d" -maxdepth 1 -name '*.conf' 2>/dev/null |
         awk -F/ '{ print $NF "\t" $0 }' | LC_ALL=C sort | cut -f2-)
[ "$last" = "zz-nizho-freeze.conf SYSTEMD_SLEEP_FREEZE_USER_SESSIONS=true" ] ||
    fail "programs would not be paused while going to sleep (last setting: ${last:-none})"
! modprobe -c | awk '$1 == "options" && $2 == "nvidia"' | grep -q 'NVreg_UseKernelSuspendNotifiers=0' ||
    fail "the driver's kernel notifiers are turned off, and pausing programs is only right with them"

# 3. With this driver the screens can stay off after waking (HP Victus, 27 December 2026).
# nizho-priority, from the default image, switches them on again; these words are what it
# writes to the journal then (wake.rs). A default image from before that change has no such
# words and would leave the screens off.
net=$root/usr/bin/nizho-priority
grep -qaF 'every screen off: switched them on' "$net" 2>/dev/null ||
    fail "the default image under this one does not switch the screens on after waking ($net)"

echo "check-sleep: the copy of the video memory stays in memory, programs are paused for sleep, screens are switched on after waking"
