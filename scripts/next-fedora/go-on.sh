#!/bin/sh
# go-on.sh COMMAND: the shell of every step in the trial build for the next Fedora (next_fedora.py makes that build's
# Containerfile). A step that fails is noted in the log and the build goes on, so one run shows everything that has to be
# repaired. Never used for an image that somebody gets.
#
# The note is one line: "next-fedora", the line in the Containerfile, the exit code, what went wrong (tabs between them).
set -u
log=/dev/shm/nizho-go-on.log
[ -w /dev/shm ] || log=/tmp/nizho-go-on.log
skip=${NIZHO_GO_ON_DNF:-/etc/dnf/libdnf5.conf.d}/90-next-fedora.conf
line=$(printf '%s\n' "$1" | sed -n '1s/^: line \([0-9]*\);.*/\1/p')

# Into a file, not a pipe: a program that a step leaves running would keep a pipe open and the build would wait for it.
run() {
    code=0
    timeout -k 30 "${NIZHO_GO_ON_LIMIT:-5400}" /bin/sh -c "$1" > "$log" 2>&1 < /dev/null || code=$?
    cat "$log"
}

note() { printf '\nnext-fedora\t%s\t%s\t%s\n' "${line:-0}" "$code" "$(printf '%s' "$1" | tr '\000-\037\177' ' ' | cut -c1-500)"; }

why() {
    [ "$code" -ne 124 ] || { echo "not done in the time a step has"; return; }
    first=$(grep -E '(^|[^A-Za-z])([Ee]rror|ERROR)(:|\[)|^FAIL ' "$log" | head -n 1)
    last=$(grep . "$log" | tail -n 1)
    if [ -z "$last" ]; then echo "the step failed without a message"
    elif [ -z "$first" ] || [ "$first" = "$last" ]; then echo "$last"
    else echo "$first ... $last"; fi
}

run "$1"
if [ "$code" -ne 0 ]; then
    if grep -qE 'No match for argument|--skip-(unavailable|broken)' "$log"; then
        # One package that is gone must not take the whole list with it: note it, then install the rest.
        gone=$(sed -n 's/.*No match for argument: *//p' "$log" | sort -u | tr '\n' ' ')
        if [ -n "$gone" ]; then note "this Fedora has no package: $gone"; else note "$(why)"; fi
        mkdir -p "${skip%/*}"
        printf '[main]\nskip_unavailable=True\nskip_broken=True\n' > "$skip"
        run "$1"
        rm -f "$skip"
        [ "$code" -eq 0 ] || note "and without what is missing: $(why)"
    else
        note "$(why)"
    fi
fi
rm -f "$log"
exit 0
