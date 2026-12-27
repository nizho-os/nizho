#!/bin/bash
# Runs inside the test machine (piped in over SSH by start_test.py) and prints what is running, one name=value
# a line. It changes nothing.
#   bash -s USER < guest-facts.sh
user=${1:?user}
echo "boot_id=$(cat /proc/sys/kernel/random/boot_id)"
for unit in sddm nizhod firewalld greenboot-healthcheck; do
    systemctl show "$unit.service" -p LoadState -p ActiveState -p Result -p NRestarts -p ExecMainStatus \
        -p ExecMainStartTimestampMonotonic | sed "s/^/$unit./"
done
systemctl show bootc-fetch-apply-updates.timer -p ActiveState -p SubState | sed 's/^/timer./'
# What nizhod itself says about each of its settings. `b true` and `s "Encrypted"` become true and Encrypted.
for name in DnsStatus Firewall MacRandomization HostnamePrivacy Ipv6Privacy SandboxStatus; do
    echo "nizhod.$name=$(busctl --system --timeout=5 get-property org.nizho.nizhod /org/nizho/nizhod org.nizho.nizhod "$name" 2>/dev/null \
        | sed 's/^[a-z] //; s/"//g')"
done
# Not the test's own SSH connections: one that is cut off counts as failed.
systemctl list-units --state=failed --plain --no-legend | awk '$1 !~ /^sshd-vsock@/ {print "failed=" $1}'
echo "greeter=$(pgrep -u sddm -f sddm-greeter | tr '\n' ' ')"
for name in kwin_wayland plasmashell crystal-dock; do
    echo "pid.$name=$(pgrep -u "$user" -x "$name" | sort -n | tr '\n' ' ')"
done
grub2-editenv list 2>/dev/null | sed -n 's/^\(boot_success\|greenboot_next_deployment_id\)=/grub.\1=/p'
# The rule a computer uses to accept or refuse an update.
python3 -I - <<'P'
import json
try:
    rule = json.load(open("/etc/containers/policy.json"))["transports"]["docker"]["ghcr.io/nizho-os/nizho"]
    print("signature_rule=" + ("yes" if rule and all(r.get("type") == "sigstoreSigned" for r in rule) else "no"))
except (OSError, ValueError, KeyError, TypeError, AttributeError):
    print("signature_rule=no")
P
exit 0
