# Plan: phone link and remote login only on home networks

Status: built on 2026-11-13; see "Answers" at the end for what was decided. Decided by the owner on 2026-11-13 (the "mixed model"): a feature
that needs an open port opens it only on networks the user marks as *home*, never on café Wi-Fi.

## What exists today

- Firewall zone `nizho` (`system/firewalld/nizho.xml`): target REJECT, only `dhcpv6-client`.
- Phone link: `nizho-phone-link on|off` (root, via pkexec) adds firewalld's `kdeconnect`
  service to zone `nizho`, on every network. nizhod (`nizhod/src/enforcers/firewall.rs`)
  re-checks every minute: `only_zone_active(…, "nizho")` and `restrictive_zone(text, phone_on)`.
- SSH server: off since 2026-11-13 (`10-nizho-no-sshd.preset`). No switch to turn it on yet.

## Design

1. **A second zone, `nizho-home`** (`/usr/lib/firewalld/zones/nizho-home.xml`): the same as `nizho`
   (REJECT, `dhcpv6-client`), plus `mdns` since 27 December 2026, so that printers are found. Phone link and
   remote login add their service to this zone only.
2. **Marking a network as home.** Each saved connection on Settings › Wi-Fi has a
   "Home network" switch. Wi-Fi without a password (or with WEP) can't be marked: anyone nearby
   could copy it. One that is marked already, or loses its password later, is unmarked when a connection
   comes up (`nizho-home-network check`), and Settings says why. Office and college Wi-Fi can be marked, with
   a warning when no certificate is set for it. A root helper `nizho-home-network set <uuid> on|off` runs
   `nmcli connection modify <uuid> connection.zone nizho-home` (or `""` to go back to the default
   zone). pkexec with a new action, `auth_admin_keep`. Only NetworkManager connection UUIDs are accepted.
3. **Phone link.** Turning it on with no home network asks: "Phones can only connect to this computer on a
   network marked as home. Mark <current Wi-Fi name> as home?" The `kdeconnect` service moves from `nizho`
   to `nizho-home`. Existing users with phone link on: nizhod moves the rule to `nizho-home` on
   its first check and marks no network home, so the link stays off on every network until they mark
   one. Settings › Devices then says so under the phone link switch. (Built this way instead of the
   confirm-and-notify step first planned.)
4. **Remote login** (Settings › Advanced, new): off by default. On = admin password, then
   `sshd` enabled with a drop-in `PasswordAuthentication no`, `KbdInteractiveAuthentication no`,
   `PermitRootLogin no`; the `ssh` service in zone `nizho-home` only. "Also allow passwords" is a
   second switch with its own warning. Optional "Turn off after 1 hour" (a transient timer).
   Keys: Settings shows `~/.ssh/authorized_keys` count and a "Add a key…" field.
5. **nizhod.** `only_zone_active` accepts `nizho` and `nizho-home`. `restrictive_zone` gets the
   allowed set per zone: `nizho` = {dhcpv6-client}; `nizho-home` = {dhcpv6-client}, mdns (may be
   missing) + kdeconnect iff phone on + ssh iff remote login on (flag file `/etc/nizho/remote-login`). Anything else in
   either zone is drift and is removed, as today.
6. **Honest status.** The pill and dashboard count a scoped exception separately:
   "6 of 6 settings in place · phone link on at home". Never "6 of 6" with a protection off.

## Warnings (one sentence each, shown before turning on)

- Phone link: "Devices on your home network can see this computer and ask to pair. Pair only phones you own. A paired phone also sees what is playing, for a web page also its address, and can pause or skip it."
- Remote login: "Anyone on your home network can try to sign in to this computer with a key you added."
- Passwords for remote login: "Passwords can be guessed by anyone on your home network; keys can't."

## Tests to write before building

- nizhod unit tests for both zones, every allowed/forbidden combination, and an interface left in a
  third zone (must stay reported, as today).
- VM: two NetworkManager connections (one home, one not), check `ss`/`firewall-cmd --get-active-zones`
  and a real KDE Connect pairing attempt from another VM on each.
- Rollback: a deployment rollback keeps `/etc/NetworkManager` zone choices (they live in /etc).

## Answers (owner, 2026-11-13)

- Outgoing discovery away from home: blocked. The firewalld policy `nizho-away-quiet` drops UDP 1716
  from this computer to networks in the zone `nizho`.
- Ethernet: asked like Wi-Fi; no connection is home until you mark it.
  Since 28 December 2026 a cable marked as home is remembered with the router it is on (the hardware address of
  the IPv4 default gateway, nothing else; only the administrator account can read it), because a saved cable
  connection is used on whatever the cable is plugged into. Unlike Wi-Fi it is not saved with the zone `nizho-home`: each cable starts in `nizho`, and the
  card is moved to `nizho-home` only once the remembered router is there. On another router, with no router, or
  when the address cannot be read, it stays in `nizho`. Nothing is asked. A mark from before does not count
  until it is set again. Limits: someone who knows your router's hardware address can give it to another
  router; a network without an IPv4 router cannot be home; with several gateways the first counts; VLANs and
  bridges cannot be marked, and a phone on USB can be, but does not count again if it changes its address;
  after firewalld is started again the cable does not count as home until its address is renewed or it
  connects again, except that nizhod runs the check itself when it loaded the firewall's missing rules again.
