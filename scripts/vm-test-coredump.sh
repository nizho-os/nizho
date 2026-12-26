#!/usr/bin/env bash
# Run INSIDE a booted Nizho test VM, as root:   sudo bash vm-test-coredump.sh
#
# NEVER run this on a computer in use: it crashes a process with a 12 GiB address space on purpose. With
# systemd's default limits that fills the disk (the fault this check is for).
#
# What it shows: with /usr/lib/systemd/coredump.conf.d/50-nizho-limits.conf a huge crash is cut off at
# 2 GiB, the dump is kept and marked as truncated, and an ordinary crash is still recorded whole. While the
# dump is written the disk loses about twice the limit (4095 to 4104 MiB in a VM on 24 December 2026; why is
# not known yet), so more than 4.25 GiB is a failure. It deletes the dumps it made.

set -u
DIR=/var/lib/systemd/coredump
CAP=$((2 * 1024 * 1024 * 1024))
PASSN=0; FAILN=0
pass() { PASSN=$((PASSN+1)); printf 'PASS  %s\n' "$1"; shift; for l in "$@"; do printf '        %s\n' "$l"; done; }
fail() { FAILN=$((FAILN+1)); printf 'FAIL  %s\n' "$1"; shift; for l in "$@"; do printf '        %s\n' "$l"; done; }
info() { printf 'INFO  %s\n' "$1"; shift; for l in "$@"; do printf '        %s\n' "$l"; done; }
free_kb() { df -k --output=avail "$DIR" | tail -1 | tr -d ' '; }
# The journal entry of one crash. When systemd 259 compresses a dump it logs no "truncated to" line
# (coredump-submit.c); the field COREDUMP_TRUNCATED=1 in the entry is what says it was cut off.
dump_entry() { journalctl -q --no-pager -o export --output-fields=COREDUMP_PID,COREDUMP_TRUNCATED COREDUMP_PID="$1"; }
has_entry()  { dump_entry "$1" | grep -qx "COREDUMP_PID=$1"; }
cut_off()    { dump_entry "$1" | grep -qx 'COREDUMP_TRUNCATED=1'; }

[ "$(id -u)" = 0 ] || { echo "run as root inside the test VM"; exit 2; }
systemd-detect-virt -q || { echo "this is not a virtual machine; refusing to run"; exit 2; }
[ "$(free_kb)" -ge $((6 * 1024 * 1024)) ] || { echo "less than 6 GiB free on /var: not enough to tell a capped dump from a full disk"; exit 2; }

CONF=$(systemd-analyze cat-config systemd/coredump.conf)
for want in ProcessSizeMax=2G ExternalSizeMax=2G MaxUse=1G KeepFree=4G; do
    printf '%s\n' "$CONF" | grep -qx "$want" && pass "systemd reads $want" || fail "systemd does not read $want"
done
info "core pattern" "$(cat /proc/sys/kernel/core_pattern)"

# 1. An ordinary crash is recorded whole.
START=$(date '+%Y-%m-%d %H:%M:%S')
( ulimit -c unlimited; exec -a nzh-small-crash sleep 300 ) & SMALL=$!
sleep 1; kill -SEGV $SMALL; wait $SMALL 2>/dev/null
sleep 5
if coredumpctl --since "$START" --no-pager list 2>/dev/null | grep -q " $SMALL .*present"; then pass "an ordinary crash is recorded (coredumpctl says present)"; else fail "the ordinary crash was not recorded" "$(coredumpctl --since "$START" --no-pager list 2>&1 | tail -3)"; fi
if ! has_entry "$SMALL"; then fail "no journal entry for the ordinary crash: cannot tell whether it was cut off"
elif cut_off "$SMALL"; then fail "the ordinary dump was cut off"
else pass "and it was not cut off"; fi

# 2. A crash with a 12 GiB address space, one byte of it used. The kernel dumps a private mapping that
#    was touched at all in full, and to a pipe it writes the unused pages out as zeros, so
#    systemd-coredump receives all 12 GiB. MAP_NORESERVE: without it the kernel refuses a mapping larger
#    than memory plus swap, nothing would crash, and the checks below would fail for the wrong reason.
START=$(date '+%Y-%m-%d %H:%M:%S'); BEFORE=$(free_kb); echo "$BEFORE" > /run/nzh-core-min
( while :; do now=$(free_kb); [ "$now" -lt "$(cat /run/nzh-core-min)" ] && echo "$now" > /run/nzh-core-min; sleep 0.2; done ) & WATCH=$!
T0=$(date +%s)
python3 -c 'import mmap; mmap.mmap(-1, 12 << 30, flags=mmap.MAP_PRIVATE | mmap.MAP_ANONYMOUS | mmap.MAP_NORESERVE)' 2>/dev/null \
    || { fail "this VM refuses a 12 GiB mapping even with MAP_NORESERVE: the large crash cannot be made here"; exit 1; }
( ulimit -c unlimited; exec python3 -c 'import mmap, os; m = mmap.mmap(-1, 12 << 30, flags=mmap.MAP_PRIVATE | mmap.MAP_ANONYMOUS | mmap.MAP_NORESERVE); m[0] = 1; os.abort()' ) & BIG=$!
wait $BIG 2>/dev/null
for _ in $(seq 1 180); do pgrep -f 'systemd-coredump' >/dev/null || break; sleep 1; done
T1=$(date +%s); sleep 2; kill $WATCH 2>/dev/null
LOST=$(( (BEFORE - $(cat /run/nzh-core-min)) * 1024 ))
LOG=$(journalctl --since "$START" -t systemd-coredump --no-pager)
[ "$LOST" -le $((2 * CAP + CAP / 8)) ] && pass "while it was written the disk lost at most $((LOST / 1048576)) MiB (a dump is cut off at 2048 MiB)" || fail "the disk lost $((LOST / 1048576)) MiB while the dump was written"
SIZE=$(zstd -dcq "$DIR"/core.*."$BIG".*.zst 2>/dev/null | wc -c)     # the kept file, unpacked
cut_off "$BIG" && [ "$SIZE" = "$CAP" ] && pass "the dump was cut off at 2 GiB and marked so" || fail "the large dump is not marked as cut off at $CAP bytes (kept: $SIZE bytes)" "$(dump_entry "$BIG" | grep '^COREDUMP_')"
printf '%s' "$LOG" | grep -qi "No space left" && fail "the disk ran full" || pass "no 'No space left on device'"
# coredumpctl lists a dump that was cut off as "truncated" (a whole one as "present").
coredumpctl --since "$START" --no-pager list 2>/dev/null | grep -qE " $BIG .* truncated " && pass "the cut-off dump is kept and listed as truncated" || fail "the cut-off dump is not listed as truncated" "$(coredumpctl --since "$START" --no-pager list 2>&1 | tail -2)"
ls "$DIR"/core.*."$BIG".* >/dev/null 2>&1 && pass "its file is in $DIR" || fail "no file for the cut-off dump in $DIR"
ls "$DIR"/core.*."$SMALL".* >/dev/null 2>&1 && pass "the ordinary dump from before is still there" || fail "the ordinary dump was deleted by the large one"

# 3. A second ordinary crash: the first ordinary dump stays.
( ulimit -c unlimited; exec sleep 300 ) & SMALL2=$!
sleep 1; kill -SEGV $SMALL2; wait $SMALL2 2>/dev/null; sleep 5
ls "$DIR"/core.*."$SMALL2".* >/dev/null 2>&1 && ls "$DIR"/core.*."$SMALL".* >/dev/null 2>&1 && pass "after a second ordinary crash both ordinary dumps are there" || fail "an ordinary dump is missing after the second crash" "$(ls "$DIR" | tail -4)"
info "time from the crash until systemd-coredump had finished" "$((T1 - T0)) s"
info "memory peak of the coredump unit" "$(printf '%s' "$LOG" | grep -o 'memory peak[^,.]*' | tail -1)"
info "size of $DIR afterwards (MaxUse is 1G for older dumps; the newest one is not counted)" "$(du -sh "$DIR" | cut -f1)"

# The dumps this script made, by process number (the small ones are recorded under the name "sleep").
rm -f "$DIR"/core.*."$SMALL".* "$DIR"/core.*."$SMALL2".* "$DIR"/core.*."$BIG".* /run/nzh-core-min 2>/dev/null
printf 'passed %s, failed %s\n' "$PASSN" "$FAILN"
[ "$FAILN" = 0 ]
