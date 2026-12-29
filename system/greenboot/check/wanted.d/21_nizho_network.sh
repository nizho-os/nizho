#!/bin/bash
# Wanted greenboot check (a failure is logged, never rolls back): NetworkManager.service,
# which manages network connections, is running.
set -u
# Without a limit a systemctl that does not answer would hold up greenboot, and with it every later check.
systemctl() { timeout -k 2 "${NIZHO_GREENBOOT_ANSWER:-10}" systemctl "$@"; }
state=$(systemctl is-active NetworkManager.service 2>/dev/null)
if [ "$state" = active ]; then echo "NetworkManager.service is active"; exit 0; fi
echo "NetworkManager.service is '${state:-unknown}'" >&2
exit 1
