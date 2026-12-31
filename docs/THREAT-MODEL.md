# Nizho threat model

Reviewed 2026-10-04. These are implementation boundaries and limitations,
not a certification of the deployed image. See [release validation](RELEASE-VALIDATION.md).

## What Nizho does not protect against yet

- **Changed start files.** Someone who has the laptop in their hands can change the files that start Nizho. They
  are on partitions without encryption, and not all of them are checked. See [The start files](#the-start-files).
- **A computer that is on.** While it runs, sleeps or shows the lock screen, the disk is already open. Then the
  encryption does nothing, and only the screen lock is in the way. If the screen is unlocked too, whoever sits at
  the computer can read your files.
- **Programs with wide permissions.** A program can read and send whatever its permissions allow. A Flatpak app with
  access to your home folder can read your files. A program without a sandbox can do what you can do, except for what
  asks for an administrator's password.
- **No anonymity.** Nizho does not hide who you are. Websites and your internet provider see your IP address, and
  websites can recognise you by your accounts and your browser.
- **No Secure Boot keys of our own.** Nizho starts with Fedora's signed boot programs. Keys of our own are planned
  for after version 1.0.

**What disk encryption does do.** Nizho's installer encrypts the system partition (LUKS2) unless you turn that off.
Your files, apps, settings and saved passwords are on it. When the laptop is switched off, opening that partition takes
one of these: the disk PIN together with this laptop's TPM chip, the passphrase, or the recovery key. The image for USB
sticks is not encrypted.

## The start files

Written on 2026-12-23. Read in Nizho's source, in Fedora 44's GRUB source and on a VM installed with Nizho's installer.
The sources are at the end of this section. Nobody has tried an attack on the start files.

**What is not encrypted.**

| Partition | What is on it |
|---|---|
| EFI partition | Fedora's boot programs (shim and GRUB) and GRUB's small settings files. Next to Windows it can be the same partition Windows uses. |
| `/boot`, 2 GB | For each installed version of Nizho: the Linux kernel, the initramfs and the kernel options. Also the settings and pictures of the start menu. |

The initramfs is the small system that runs before the disk is open. It asks for your PIN or passphrase. None of your
files are on these two partitions.

**What Secure Boot checks, when it is on.**

1. The computer's firmware checks shim, which Microsoft signed.
2. shim checks GRUB, which Fedora signed.
3. GRUB has shim check the Linux kernel, which Fedora signed.
4. The kernel refuses kernel modules that are not signed with a key it trusts.

**What it does not check.**

- The initramfs. Nizho's image build makes it, and it has no signature of its own.
- The kernel options, Nizho's hardening options among them.
- GRUB's settings files. The start menu has no password, so anyone at the keyboard can change the options for one start.

With Secure Boot off, none of the checks above happen. Nizho also installs and starts that way.

The signature on a Nizho update is checked when the update is downloaded. It is not checked again at each start.

**What someone with the laptop in their hands could do.** They could take the disk out or start the laptop from their own
stick, change the initramfs or the options, and put everything back. The next time you type your PIN or passphrase, the
changed files could write it down, copy your files or add a program to the system. Nizho does not notice such a change
and shows no warning.

**What the disk PIN and the TPM chip change.**

- The PIN works only together with the chip in this laptop. With the disk in another computer, the PIN opens nothing.
  The recovery key does.
- The chip counts wrong PINs and can refuse more tries for a while. How many and how long depends on the chip.
- The chip gives its key only while its record of Secure Boot (called PCR 7) is the same as on the day of the install. If
  someone turns Secure Boot off, or starts Nizho through a boot program signed with other keys, the PIN is not enough and
  Nizho asks for the recovery key. A boot program signed with the same keys, such as another Fedora one, may not be
  noticed. We saw the recovery key asked for once on a laptop, when an old boot program had run before it.
- **PCR 7 does not cover the initramfs, the kernel options or GRUB's settings.** After a change to those, the PIN still
  opens the disk. GRUB records them in PCR 8 and PCR 9, which Nizho does not use, because each update changes them.
- With a passphrase the chip plays no part. Someone who has the disk can try passphrases on another computer as often as
  they like, so a long one matters.

So the PIN helps when a switched-off laptop is stolen. It does not help when someone changes the start files, gives the
laptop back, and you then use it.

**What would close this gap.** One signed file that holds the kernel, the initramfs and the options, so that Secure Boot
checks all three. The image already contains the tools to make such a file, but Nizho still starts with GRUB. This and
Secure Boot keys of our own are planned for after version 1.0. There is no date.

Sources: `nizho-install/src/plan.rs` (the partitions) and `nizho-install/src/apply.rs` (PIN, chip, recovery key),
`Containerfile` (initramfs, signature rule), `system/kernel/10-nizho-hardening.toml` (options),
[GRUB for Fedora 44, `sb.c`](https://github.com/rhboot/grub2/blob/fedora-44/grub-core/kern/efi/sb.c) (kernel checked,
initramfs and settings skipped), Fedora's pages on [Secure Boot](https://fedoraproject.org/wiki/Secureboot) and on
[unified kernels](https://fedoraproject.org/wiki/Changes/Unified_Kernel_Support_Phase_1) (an initramfs loaded as a separate
file is outside the signature), the
[list of TPM records](https://uapi-group.org/specifications/specs/linux_tpm_pcr_registry/), and
[systemd-cryptenroll](https://www.freedesktop.org/software/systemd/man/latest/systemd-cryptenroll.html) (PIN and wrong tries).

## Privileged changes and local applications

nizhod runs with system privileges to maintain privacy configuration. Status is
readable over D-Bus. Manual `EnforceAll` checks the authenticated bus sender with
polkit before invoking an enforcer. The shipped policy requires administrator
authentication for active local users, denies ordinary inactive/remote sessions,
and does not retain authorization. Denials, service errors, malformed replies
and timeouts fail closed. Periodic maintenance does not require a prompt.
Administrator-supplied polkit rules can change authorization decisions.

Desktop and assistant clients allow a prompt for user-triggered repair. The
assistant's own confirmation is an additional UI step, not a privilege boundary.
An application running as the user can still read that user's files and access
services that grant that user permission.

First-run setup rejects existing accounts and invalid inputs, serializes account
creation, receives passwords on stdin, and revokes setup sudo access on completion.
User-owned preferences must be written with the new account's permissions;
root must not follow paths inside a writable user home. A later failure can leave
a partial account requiring administrator recovery. Retrying cannot reset that
account's password. Physical access during initial provisioning is trusted.

The KWin bridge treats journal-derived window IDs as untrusted: only UUIDs are
accepted for JavaScript interpolation. Scripts use fresh private directories and
files rather than predictable shared paths. This prevents another ordinary
account from preplacing or rewriting the script. Applications sharing the same
user account are not isolated from each other by this mechanism.

## Browser boundary

The Firefox wrapper constructs a bubblewrap filesystem with read-only system
files, limited `/etc`, temporary home directories and writable Downloads.
Downloads symlinks are rejected. By default it also binds a saved profile folder,
`~/.local/share/nizho/firefox-profile`, read and write at `~/.mozilla`, so
bookmarks, logins, history and extensions persist, and its cache,
`~/.cache/nizho-firefox`. It refuses a path for either that
is a symlink, not a folder, or owned by another user. `firefox --private-session`
binds neither, and only what it downloads outlives it. The inherited environment is cleared; only
locale, home, path and Wayland runtime variables are explicitly restored. API
keys and arbitrary launcher environment variables are not passed to the browser.
Environment-based proxy settings must instead be configured in the browser.

The wrapper creates PID/IPC/UTS namespaces, drops capabilities, uses a separate
session and terminates with its parent. It starts in the sandbox home. The host
network is shared. Wayland, PipeWire and PulseAudio access is deliberately exposed.
Direct audio-server access can include microphone recording; this is not a
playback-only or portal-mediated grant. Downloads and the saved profile are
readable and writable. Loopback services, such as the VARA Hub on
127.0.0.1:8737, are reachable from the browser. The host session D-Bus is not
bound. The browser gets a socket from xdg-dbus-proxy that allows the file
chooser portal, a property read on the portal, and Firefox's own org.mozilla.firefox.*
names (how a second launch reaches the running Firefox); other bus calls are
refused. Because that proxy is the only thing between the browser and the host
session bus, a flaw in its filter would expose the bus. There is no seccomp filter and no
separate user namespace from the wrapper.

The browser can use one graphics card: its render node (`/dev/dri/renderD*`) and seven
small `/sys` files that identify it. A render node can draw and decode video; it can't
read the screen or change the display, and the display node beside it is visible but
can't be opened. It does let a compromised browser talk to the kernel's graphics
driver, so a flaw there is a way out that drawing with the processor didn't have.
We accept that because without it every page was drawn by the processor.

Two limits of the portal path. (a) `--own=org.mozilla.firefox.*` lets the browser
hand a URL to any other Firefox on the session bus, including a Flathub one; that
Firefox is not sandboxed by this wrapper. (b) The browser chooses the title and
button label of the file dialog, so a compromised browser can make the dialog look
like something else. Files you have picked in the dialog stay granted until revoked.

The sandbox only applies to launches through `/usr/bin/firefox`.
`/usr/bin/firefox-unwrapped` stays executable by every user, so a program
running as the user can start Firefox without it.

This does not provide VM isolation or a complete defense against kernel,
compositor or audio-server exploits, malicious programs already running as the
same user, or network-accessible local services. Real Firefox startup, downloads,
audio, video and denied access still need guest tests. A shell smoke test alone
does not prove every browser path works.

## Network privacy

- **DNS:** checks strict DNS-over-TLS policy for the system resolver and its DNS
  scopes. When NetworkManager reports limited connectivity, nizhod makes one lookup
  (the connectivity-check host, over DNS-over-TLS) and, if that fails, one TCP
  connection to the DNS server on port 443 with nothing sent, then shows the setting
  as Needs attention (lookups fail but the server answers on port 443) or Unavailable
  (neither works). At most 6 of
  each per hour. It does not inspect every packet, check reachability while
  connectivity looks full, or govern every application's resolver. Names under a
  domain a VPN claims still go to that VPN's DNS server, and the
  one name of the connectivity check (below) can go to the network's. A network can announce domains too
  (DHCP, router advertisement), also one as large as `com`, and NetworkManager hands them to the resolver, which
  then asks the network's own server for every name under them. nizhod takes them off again, except those saved
  in the connection's own settings and private endings that no public name has (`lan`, `home`, `corp`, `internal`,
  `intranet`, `private`, `home.arpa`). That takes about a second after the network connects or announces something
  new, and up to 60 seconds when the message about it does not arrive. Mobile broadband and PPPoE are meant to be
  handled the same way but were not tried. Until then, and for the private endings always,
  such a server gets these names if it takes DNS over TLS with a certificate valid for its address; otherwise they are
  not found. So names under a home's or an office's own domain, such as `fritz.box` or `server.lan`, are usually
  found only when that network is allowed to use its own DNS server, or the domain is not private and has a public
  address. A DNS server typed into a connection by hand, a filter at home for example, counts as that network's own:
  it is not asked for general names unless the network is allowed to use its own DNS server. Tried on
  29 December 2026 in a closed test network with NetworkManager 1.58 and systemd-resolved 261, not on a real one.
  Destination IPs,
  other hostname disclosures and traffic patterns can remain visible.
- **DNS in versions from before 31 December 2026:** until that update is installed, the network's own DNS server
  can be asked beside Quad9, also over TLS, and then it sees the names you look up.
- **DNS on a network with IPv6 only:** names are probably not found there. nizhod sets only Quad9's IPv4 address
  (read in the code, not tried).
- **DNS and IPv6 on the very first start:** the image itself does not turn on DNS over TLS or temporary IPv6
  addresses. nizhod writes both settings when it runs for the first time, so until then they are not active.
- **DNS on a network you allowed:** "Allow on this network only" saves two things in the
  network's connection: no DNS-over-TLS, and the catch-all domain `~.`. While such a network
  is in use, nizhod writes its resolver setting with an empty domain list, as with a VPN
  below, so names go to that network's DNS server and not to Quad9 beside it. Before, both
  were asked and the first answer was used, so a name that server blocks could still get its
  real address from Quad9. What the network's server sees and answers is not encrypted, and
  anybody on that network can read and change it. A network cannot get this by itself: nizhod
  reads the saved connection, not what the network announces by DHCP or router advertisement.
  A Wi-Fi network without a password can be copied: whoever sets up one with the same name gets
  what was allowed on it.
  A program running as the user can change the saved connection without a password. While a
  second network is in use that was not allowed, Quad9 is asked again beside the allowed
  network's server. When the allowed network goes, its server goes with it, and Quad9 over TLS
  is still the global server, so it is asked at once; the next check puts the catch-all domain
  back. The check does not wait for its turn (up to 60 seconds): when NetworkManager reports
  that a connection came up or went, its dispatcher runs `70-nizho-recheck`, which asks nizhod over
  D-Bus to check DNS now. Between the connection and that check, about a second, both servers
  are asked. After the allowed network has gone and until that check, a DNS server of the next
  network that speaks DNS-over-TLS with a certificate that fits can be asked beside Quad9. If the
  script cannot reach nizhod, both last until the next check of all settings. Only root may ask.
  Nothing is passed on from the network, and many requests in a row lead to at most three checks
  in 3.5 seconds.
- **Allowing it yourself:** the dashboard shows "Allow on this network only" only where names don't load. On a
  network where Quad9 answers, for a company's names or a home filter, it takes two commands in a terminal. They save
  what the button saves. `nmcli connection show` lists the names of the connections:

  ```
  nmcli connection modify "NAME" connection.dns-over-tls no +ipv4.dns-search "~." +ipv6.dns-search "~."
  nmcli connection up "NAME"
  ```

  Leave out the `ipv6` part if IPv6 is turned off for that connection. Lookups on that network are then not
  encrypted. The second command reconnects, so the network drops for a moment. This was tried in a virtual machine on a cable network, on 29 and 30 December 2026. To undo it, press
  "Require encryption here again" in the dashboard.
- **DNS with a VPN:** when a VPN's network device (WireGuard, or a TUN/TAP device as
  OpenVPN, OpenConnect and most VPN programs use) has its own DNS server and the
  catch-all domain `~.`, nizhod writes its own resolver setting with an empty domain
  list and has systemd-resolved reload it, so that names are looked up at the VPN's
  server and not at Quad9, except names under a domain the network itself announces,
  until nizhod has taken it off (see above). (An empty list, not a missing line: a reload of
  systemd-resolved keeps a domain whose line is only gone.) nizhod then reads the
  running resolver. Only when the catch-all domain is gone from its global scope does
  the dashboard show "Using the VPN's DNS" and the Activity page say that names are
  looked up there. If it is still there, nizhod restarts the resolver once, at most
  once in ten minutes; if that does not help, the dashboard shows "Needs attention"
  and the Activity page says that it could not be confirmed. While that setting is in
  place, global search domains from other files in `resolved.conf.d` are cleared too. It also
  turns DNS-over-TLS off on that device unless the VPN's saved connection asks for it,
  because most VPN servers do not speak it; the lookups then travel inside the VPN as
  plain DNS. When NetworkManager does not answer, the device is left as it is until the
  next check, and lookups can fail until then. The dashboard shows "Using the VPN's DNS", never "Configured", and the
  Activity page records the start and the end. nizhod does not check the VPN's server
  or whether the VPN carries all traffic. It notices a VPN that NetworkManager
  starts or stops within a few seconds, and any other at its next check (at most 60 seconds). Until the first check after a VPN starts, names go
  to both Quad9 and the VPN's server: a few seconds, or up to 60 when NetworkManager did not start
  the VPN or its script cannot reach nizhod. On a network where you allowed unencrypted
  DNS, that network's server can get these names too, in plain text. In a virtual machine on
  28 December 2026, names still went to the server used before for up to 2.8 seconds after a VPN
  started; up to 60 seconds are possible. After a VPN stops, names go to Quad9 at once; until
  the next check puts the catch-all domain back, a network DNS server that speaks
  DNS-over-TLS can be asked as well. A VPN without DNS servers, or one
  that claims only its own domains, changes nothing. Nor does a VPN device that is still
  there but that the resolver no longer uses (it lists it with `Current Scopes: none`: the
  device is down or has no link): the end is recorded and the usual setting comes back at
  the next check. If a VPN stops claiming all names
  while its device stays up, nizhod turns DNS-over-TLS on again on that device at the
  next check; it remembers the device only while it runs, so not if nizhod was restarted
  in between. If another network device claims all names as well, its server is asked
  too and the dashboard shows "Needs attention", not "Using the VPN's DNS". A network
  on which you allowed unencrypted DNS is such a device: its saved connection has the
  catch-all domain. While a VPN brings its own DNS server for all names, nizhod takes that domain
  off the running connection of the network and asks its server over TLS again, and it puts back
  what is saved when the VPN ends. The saved connection is not changed. If that does not work,
  nizhod tries again after ten minutes, and until then every name goes to the VPN's server and, in
  plain text, to that network's server too. The same happens for a short time when such a network
  connects again while the VPN is on, for example after sleep: it comes back with what is saved, so
  until nizhod's check names go to its server in plain text as well. That is meant to be about a
  second, and is up to 60 seconds when the script cannot reach nizhod. The dashboard then shows "Off on this network", and the Activity
  page says that another connection's DNS server, usually that of the network you are on,
  is asked as well. This was checked with a packet capture in one virtual machine on
  28 December 2026, with a cable network, a WireGuard connection without a real server, and a
  stand-in for the device of a VPN program. A real VPN service, Wi-Fi and sleep were not tried,
  so do not rely on it. A VPN device that the resolver lists but does not use is
  left out of these checks. A network device is never left out, used or not: a Wi-Fi
  network that drops for a moment is back before the next check. The setting
  without the catch-all domain is a file: if nizhod is stopped or the computer is
  switched off while the VPN is on, it stays until nizhod next starts and checks. Quad9
  over TLS is still the global server then, and a network's server is asked only if it
  speaks DNS-over-TLS. A Wi-Fi network, a cable network
  or a phone hotspot cannot cause this by announcing a domain: only the kernel's device
  type counts. A program running as the user can, without a password: it can create a
  VPN connection in NetworkManager with its own DNS server. That shows as "Using the
  VPN's DNS" and in the Activity page. Two kinds are not recognised
  as a VPN. PPP-based VPNs (PPTP, L2TP) are left as they are: names go to Quad9 and, if it speaks
  DNS over TLS, to the VPN's server as well. IPsec without a device of its own has its DNS server on
  the network's own link, so nizhod takes public domains of that VPN off there as if the network had
  announced them, and its claim on all names (`~.`) as well: names then go to Quad9 and not to the VPN's
  server. Neither kind was tried.
- **Connectivity check:** Fedora's `NetworkManager-config-connectivity-fedora` is
  installed. NetworkManager fetches `http://fedoraproject.org/static/hotspot.txt`
  over plain HTTP every few minutes to detect sign-in pages and missing internet.
  Fedora's servers and anyone on the network can see these requests and your IP
  address. Nizho uses the result to offer the sign-in page DNS pause.
  During the pause the network's server gets the names in the clear. The pause ends when NetworkManager reports full
  internet access there, when the connection ends, when a VPN with its own DNS server for all names is on, and after
  30 minutes at the latest (each seen at the next check, up to 60 seconds later; if turning encrypted DNS back on
  fails, it is tried again at every check). If NetworkManager reported a sign-in page during the pause and never full
  internet access, Nizho then offers the pause again; after a VPN, once it is off. If no offer comes, disconnect and
  connect, or allow that network to use its own DNS server.
  On a network that blocks Quad9 from the start, NetworkManager does not find the address of this check and does not
  report a sign-in page, so no offer comes, or only for some seconds (seen in a closed test network on 29 December
  2026). The dashboard then says that names don't load and lets you allow the network's own DNS server.
- **MAC:** checks the address settings (Wi-Fi: a per-network address, cable: a new
  address each connection) and changed locally administered
  addresses on active physical interfaces. Reconnection can be required.
  Accounts, cookies and other signals can still identify devices or users.
- **Hostname:** checks the configured static hostname, not every discovery
  protocol or application for personal information leaks. If you rename the computer after setup, nizhod sets
  the name from setup again at its next check, about once a minute (read in the code, not tried).
- **IPv6:** checks temporary-address preferences on enabled interfaces. Actual
  address generation and use depend on network configuration and traffic. If you turn temporary addresses
  off, nizhod turns them on again at its next check (read in the code, not tried).

- **Time:** chrony also asks four time servers by fixed address, over plain
  NTP, so a laptop with a dead clock battery can get the date right before DNS
  works. The addresses are 162.159.200.1 and 162.159.200.123 (Cloudflare) and
  216.239.35.0 and 216.239.35.4 (Google), set in the `Containerfile`. NTP is not
  encrypted or authenticated, so a hostile network can read these requests,
  answer them with a wrong time, or block them. A wrong clock can make
  certificate checks fail or pass when they should not. These servers also see
  your IP address. NTS (authenticated NTP) exists and Nizho does not use it.
  This setting is not one of the six that the dashboard checks.

Failed observations must not be shown as protection. Offline operation, captive
portals, VPNs, split DNS and reconnects need separate guest tests.

## Integrity, persistence and data at rest

The bootc design provides a read-only deployed image and staged updates.
Writable `/etc`, `/var` and user data remain possible persistence locations.
Rollback selects a previous system deployment; it does not restore personal
files or establish that either deployment is trustworthy. Repository object
checks do not establish release authenticity, Secure Boot or TPM coverage.

The installer encrypts the system partition unless you turn that off. The stick image is not
encrypted. Updates are signed and unsigned images are refused; the start-up chain
is not measured by us. Immutability alone does not defend against theft of an unencrypted
disk, firmware attacks or a privileged attacker.

Build inputs trust Fedora, upstream tools and container registries. Rust
lockfiles do not pin every package or image. Release work must include reviewed
image digests, provenance, dependency advisories and upgrade/recovery tests.

The daemon and desktop lockfiles were updated from `event-listener 5.4.1` to
`5.4.2` for [RUSTSEC-2026-0221](https://rustsec.org/advisories/RUSTSEC-2026-0221.html).
The assistant and reliability lockfiles already used the patched version.
This was a targeted advisory review, not a complete dependency vulnerability scan.

## Known limitations

- **The installer can follow an earlier choice.** After very quick changes of the choice, the installer could act
  on an earlier one instead of the one you confirmed. That could be another disk, or erasing the disk instead of
  installing next to Windows. This was found by reading the installer's code, and shown in a test with a
  slowed-down stand-in for the disk step. We do not know of a real install where it happened. A repair is written
  and not in the public image yet. Until then, do not use the installer on a computer that has files you want to keep.
- **Setup account.** Before setup finishes, the `nizhosetup` user logs in on
  tty1 by itself. Its password is locked. A sudo rule lets it run two helpers as
  root without a password (`/usr/libexec/nizho-oobe-apply` and
  `/usr/libexec/nizho-firstboot`, `Containerfile`). The graphical setup is
  that user's session, so anyone at the keyboard before setup ends can create an
  account in the `wheel` group. Nizho trusts physical access during that
  time. `system/nizho-oobe-apply` deletes the sudo rule when it finishes
  (line 294). We have not checked that in a Nizho image.
- **nizhod runs as root.** `nizhod/nizhod.service` limits it with systemd settings, such as `ProtectSystem=strict`
  and `ProtectHome=yes`, but sets neither `NoNewPrivileges=` nor `CapabilityBoundingSet=`.
- **Signed updates do not stop a downgrade.** The image policy checks that an
  image was signed with Nizho's key. That proves who made it. It does not prove
  that the image is the newest one, so a downgrade to an older signed image is
  not blocked.
- **Archon's polkit prompt.** The prompt for installing a package does not name
  the package. This is a known gap and is being fixed separately.

## Privacy records

Daemon events are local dashboard records, not a tamper-proof audit trail. The
assistant's hash chain detects inconsistent edits but can be recomputed by
someone controlling the log. Neither mechanism establishes the absence of
telemetry across installed software. Avoid secrets in logs and review actual
network behavior before making telemetry claims.

## Review references

- [polkit authorization API](https://polkit.pages.freedesktop.org/polkit/eggdbus-interface-org.freedesktop.PolicyKit1.Authority.html): authenticated bus-name subjects, explicit decisions and interactive authorization.
- [bubblewrap security model](https://github.com/containers/bubblewrap): the caller defines policy; exposed files and sockets determine the boundary.
- [KWin scripting API](https://develop.kde.org/docs/plasma/kwin/api/): window internal IDs are UUIDs and scripts execute through the compositor.
- [systemd execution restrictions](https://github.com/systemd/systemd/blob/main/man/systemd.exec.xml): further service restrictions need to preserve required interfaces and pass guest tests.
