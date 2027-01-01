# What this computer contacts

Which addresses Nizho asks by itself, and which it asks when you use a feature. For each one: who is
asked, when, what is sent and how to turn it off.

Written on 27 December 2026. **This list is not complete.** It holds what we saw in our tests and what we
found in the code. What we did not look at is under [What we have not measured](#what-we-have-not-measured).

Every line says how we know:

- **Seen in a test on (date), in a virtual machine.** We recorded the network traffic of a Nizho image and
  the address was in it. A real laptop can behave in another way.
- **Read in the code, not measured.** The code or a settings file says so. We have not seen it on the network.

Whoever is asked sees your internet address (IP), the time and how much is sent. Below, "sent" means what
comes on top of that. Your internet provider, or the owner of the network you are on, can see which addresses
this computer talks to, also when the content is encrypted.

The commands that turn things off come from the documentation of the programs. We have not tried each one on Nizho.

## By itself

### Looking up names (DNS)

- **Who:** Quad9, `9.9.9.9` on port 853, encrypted (DNS over TLS). On a network that has only IPv6: `2620:fe::fe`, the same service.
- **When:** each time a program needs the address of a name.
- **Sent:** the name, for example of a website you open.
- **Turn off:** you can type your own DNS server into the settings of a network. If a network blocks Quad9, Settings,
  Privacy offers to use that network's own server there. A VPN with its own DNS server is used while it is on:
  for all names, or only for names under the domains it claims.
- **How we know:** seen in tests on 19, 22, 23 and 24 December 2026, in a virtual machine. In the captures of 22
  and 23 December no name was looked up unencrypted.

Four smaller things belong here:

- **The DNS server of your network, port 853.** The check for the internet (the next section) tests one network card at a
  time. For each card it first looks up one name, `fedoraproject.org`, at the DNS server that card's network announced, and not
  at Quad9. It does so at every check: every 5 minutes, and more often until the internet is found. It asks encrypted or not at all.
  That server gets the name only if it takes encrypted questions on port 853 and its certificate is valid for its address.
  Otherwise no name is sent, and Quad9 is asked. In our tests there were usually 24 short tries each time. NetworkManager
  [does this on purpose](https://gitlab.freedesktop.org/NetworkManager/NetworkManager/-/merge_requests/2313),
  and we found no setting that changes only this. Turning off the check for the internet ends it too.
  Seen in tests on 22, 23 and 24 December 2026, in a virtual machine, with a server that takes none. The reason was read in the
  code, and it fits two captures of 22 December: each of the 19 groups of tries came less than a second before one of these
  checks. With a server that takes them: not measured.
- **Names of the network itself.** If your network announces a name of its own, for example the domain of an office, names
  under it are asked at the DNS server of that network for about a second, or up to 4 where the network gives IPv6 before
  IPv4, and up to 60 when the message about it does not arrive, encrypted or not at all. Then Nizho
  takes the announced name off, and they are asked at Quad9 like all others. Private endings such as `lan` and `home` stay
  with the network, and so does a name you typed into the network's own settings. Seen on 29 December 2026 in a closed
  test network, not on a real one.
- **When the internet does not seem to work,** Nizho looks up one name (`fedoraproject.org`) and can open one empty
  connection to `9.9.9.9` (with IPv6 only, `2620:fe::fe`) on port 443, each at most 6 times an hour. This tells it whether only the lookups are
  blocked. Read in the code, not measured.
- **When you chose the network's own server,** Nizho looks up `example.org` there about once a minute, to notice when that
  server stops answering. Read in the code, not measured.

### Is there internet, or a sign-in page?

- **Who:** Fedora, `http://fedoraproject.org/static/hotspot.txt`, **not encrypted**.
- **When:** when a network connects, and then every 5 minutes. Until the internet is found it asks more often: the wait starts
  at one second and doubles up to 5 minutes. IPv4 and IPv6 are checked separately. Nizho's own Wi-Fi windows ask for a check too.
- **Sent:** a request for that small file. Anyone on the same network can read it.
- **The button "Open sign-in page"** opens `http://example.org` in your browser, also **not encrypted**, and only when you
  press it. The network answers with its sign-in page; without one the page comes from the servers of IANA, who run that
  address. It is not Fedora's address: while Firefox's built-in list of sites that are only opened encrypted is current, that
  address is on it, so a sign-in page may not appear there (read in Firefox's source, not tried in Nizho). If you set another check address in NetworkManager that starts with `http://`,
  the button opens that one.
- **Turn off:** make the file `/etc/NetworkManager/conf.d/90-no-check.conf` with the two lines `[connectivity]` and
  `enabled=false`, then run `sudo systemctl reload NetworkManager`. Nizho can then no longer tell you about the
  sign-in page of a hotel or a café.
- **How we know:** seen in tests on 19, 22, 23 and 24 December 2026, in a virtual machine.

### The time

- **Who:** two addresses of Cloudflare (`162.159.200.1`, `162.159.200.123`), two of Google (`216.239.35.0`,
  `216.239.35.4`), the servers behind `2.fedora.pool.ntp.org`, and a time server your network announces, if it does.
- **When:** after the start, and then again and again while the computer runs.
- **Sent:** a question for the time, **not encrypted** (NTP).
- **Turn off:** remove the `server` and `pool` lines you do not want from `/etc/chrony.conf`, then run
  `sudo systemctl restart chronyd`. With no time server the clock drifts, and a wrong clock can break lookups and websites.
- **How we know:** seen in tests on 19, 22, 23 and 24 December 2026, in a virtual machine. The server your network announces:
  read in the code, not measured.

### Updates of the system

- **Who:** GitHub, `ghcr.io`. The files come from `pkg-containers.githubusercontent.com`.
- **When:** about an hour after the start, then every 8 hours, each up to 2 hours later. On battery it is
  skipped below 40 % charge and while the last download is under 3 days old, on a metered network while that is under 14 days old, and on a new install for 14 days after the setup. Meeting mode makes it wait, for 6 hours at most. The Updates app also asks
  when you press its buttons.
- **Sent:** which image and which version is wanted. No account and no name.
- **Turn off:** `sudo systemctl mask --now bootc-fetch-apply-updates.timer`. New versions, with their security fixes, then
  come only when you ask in the Updates app. To turn it on again: `unmask`, then `start` or a restart.
- **How we know:** both addresses were seen in a test on 23 December 2026, in a virtual machine, when we started the check
  ourselves. The times are read in the code, not measured.

### Updates of your apps

- **Who:** Flathub, `dl.flathub.org`. A company named Fastly delivers its files, so Fastly gets the requests too.
- **When:** once a day, and up to six times a day after a failed or skipped try. Skipped on battery, on a metered network and without internet.
- **Sent:** which files are wanted. From that, the server can tell which apps are updated.
- **Turn off:** Settings, Updates, "Update apps automatically".
- **How we know:** `dl.flathub.org` was seen once in a test on 19 December 2026, in a virtual machine. We did not find out
  which part asked. The rest is read in the code, not measured.

### On your own network only

These do not go to the internet, but others on the same network can see them.

- **An address for this computer (DHCP).** Asked when a network connects. The question carries the network card's address,
  which on Nizho is a made-up one unless you chose the real one. The computer's name is not sent. Seen in a test
  on 24 December 2026, in a virtual machine.
- **Printers.** When you add a printer, the computer asks the network which ones are there (mDNS), on every network. The answers
  get through only on a network you marked as home, so printers are found only there. Seen in a test on 27 December 2026, in a virtual
  machine with a pretend printer; printing was not tried. No question for printers was in the quiet captures of 22 and 24 December 2026.

## Firefox

Firefox contacts Mozilla and Google by itself, also before you open a page. Among them:

- **Mozilla:** settings and block lists, the country that belongs to your IP address, messages from websites (push), updates
  of parts of Firefox, and an unencrypted check for sign-in pages.
- **Google:** the lists of dangerous websites, and the version check and download of the Widevine plugin for paid video.

The whole list, with every host name, is in the threat model under
[What Firefox contacts before you do anything](THREAT-MODEL.md#what-firefox-contacts-before-you-do-anything).

- **What Nizho turns off:** telemetry, studies, sponsored tiles, stories, suggestions from Mozilla in the address bar and the
  weather card. You can turn on all but the first two again.
- **Turn off more:** Mozilla explains each request and its setting in
  [How to stop Firefox from making automatic connections](https://support.mozilla.org/en-US/kb/how-stop-firefox-making-automatic-connections).
  Without the block lists Firefox warns you about fewer dangerous sites and add-ons.
- **DNS:** Firefox uses the system's lookups. If you turn on DNS over HTTPS inside Firefox, its lookups go where you
  choose there, and Nizho's DNS setting does not cover them.
- **How we know:** the list was measured on 23 December 2026 on a development computer, with Mozilla's own build and Nizho's
  policy file, not on Nizho. A shorter test on 22 and 23 December, in a virtual machine with Nizho, showed Mozilla
  and Google hosts from the same list. The weather setting has not been tried on Nizho yet.

## When you use a feature

| What you do | Who is asked | What is sent | How we know |
|---|---|---|---|
| Open App Library | `dl.flathub.org` (Flathub, through Fastly), for the list of apps at most once a day, for updates, and for up to four screenshots on the first page when they are not stored yet | Which files are wanted. Opening an app's page asks about that app. Screenshots are not fetched on a connection marked as metered | Read in the code, not measured |
| Install an app, also in the first-apps window | `dl.flathub.org` | Which app is downloaded | Read in the code, not measured |
| Open Discover | Flathub, KDE's store for add-ons, and the firmware list below. On a computer that was installed with it also `registry.fedoraproject.org`, Fedora's own app source (see [below](#what-is-turned-off)) | Which lists and files are wanted | Read in the code, not measured |
| Look for firmware updates (Discover, or `fwupdmgr`) | `cdn.fwupd.org` (the Linux Vendor Firmware Service) | A request for the list, and for a file if you install one. Reports about the result are off unless you turn them on | Read in the code, not measured |
| Look at a crash report and choose to send it | KDE. Preparing a report also asks `autoconfig.kde.org`. Finding readable function names can ask a Fedora server | The report. It can hold parts of what the app had in memory. Sending by itself is off | Read in KDE's code, not measured |
| Turn on the automatic time zone of KDE | `geoip.kde.org` | A question for the time zone of your IP address. As we read it, it is off until you turn it on | Read in KDE's code, not measured |
| Add KDE's weather widget | The weather service you pick there | The place you pick | Not looked at in detail |
| Set up mail, a calendar or an online account | The provider you enter | Your sign-in and what you sync | Not looked at in detail |
| Turn on phone linking | Only devices on your network. Its ports open on home networks, but it announces its name on every network | The device name you see in KDE Connect | Read in the code, not measured. See [PHONE-LINK.md](PHONE-LINK.md) |
| Send a file with Phone Transfer | No internet address. The phone gets the file from this computer, over your network | The file, its name and its preview, encrypted. Others on the network can see that a transfer takes place and about how big the file is. See [the threat model](THREAT-MODEL.md#phone-transfer) for what it does not stop | Read in the code, not measured |
| Choose Quick Share there (only in the images of test branches) | Your network, for the phone that scanned the code (mDNS), on networks you marked as home | Whatever answers the code learns the file's name, type and size before a number is chosen | Read in the code, not measured |
| Turn on Bluetooth | Devices near you, by radio. No internet address | This computer's name, to a device you connect and to any device that looks while this computer can be found. Settings, Bluetooth shows the name | Read in BlueZ's code, not measured |
| Open a folder that another computer shares (Windows sharing, SMB) | That computer | The user name you type and this computer's name. That computer can write both down | Seen on 29 December 2026 on a development computer, with Samba's own program and a test server. Not seen on Nizho or with Dolphin |
| Print on a network printer | The printer | The document, its title and the name of your account here | Read in the code of CUPS, not measured |
| Press Help or "Report a problem" in Settings | `github.com`, in your browser | For a report, the text the window shows you first, as part of the address | Read in the code, not measured |
| Use the developer container (`nizho-dev`, `toolbox`, `distrobox`) | `registry.fedoraproject.org` and Fedora's package servers. A database comes from `docker.io`, Visual Studio Code from `packages.microsoft.com` | Which files are wanted | Read in the code, not measured |

Apps you install contact their own makers. Nizho does not change that. Settings, Privacy shows what an app may do; an app that
may use the network can ask any address.

## What is turned off

Read in the code, not measured, unless a line says more.

- The weekly count of Fedora installs (`rpm-ostree-countme.timer`). It was not among the running timers in a test on 22 December
  2026, in a virtual machine.
- The notifier of Discover, which looks for updates in the background.
- Fetching the list of firmware updates by itself (`fwupd-refresh.timer`). Fedora ships this timer turned off. It was not turned on
  in a Nizho image whose files we listed on 26 December 2026, and not among the running timers in a test on 22 December 2026,
  in a virtual machine.
- The daily fetch of the public key that signs the root of the name system (`unbound-anchor.timer`). Fedora turns it on, and it
  can ask the root servers of the internet directly, not the DNS server you use. We turned it off on 27 December 2026. The
  key now comes only with system updates.
- Fedora's own app source (`registry.fedoraproject.org`), on new installations. We turned it off on 27 December 2026. A computer that
  already has it keeps it, because you may have installed an app from it. `flatpak remotes` shows whether it is there, and
  `sudo flatpak remote-delete fedora` takes it out. If apps came from it, Flatpak lists them and asks before it removes them too.
- The search for AirPlay speakers. Fedora's sound system asks every network for them (mDNS, `_raop._tcp.local`), also one you did not
  mark as home. That was seen in tests on 22, 23 and 24 December 2026, in a virtual machine. We turned it off on 27 December 2026.
  AirPlay speakers are not found on Nizho. As we read the firewall's rules, they turned the answers away before too.
- Sharing of firmware lists with other computers on the network.
- Automatic sending of crash reports.
- Announcing this computer's name on the network, by mDNS, LLMNR and DHCP.

Nizho has no server of its own that this computer reports to. We found none in the code, and saw none in the captures.

## What we have not measured

- **A real laptop.** Every capture of Nizho was made in a virtual machine.
- **A longer time.** The longest quiet capture was 10 minutes. What runs once a day can be missing from it.
- **IPv6 on the internet.** The virtual machine had none.
- **System Settings, Discover, App Library, Dolphin and the other apps** while somebody uses them.
- **What we turned off on 27 December 2026** (the DNS root key, Fedora's app source and the search for AirPlay speakers). Tests of the
  build steps passed, but no image with these changes has been started yet.
- **The crash report and Bluetooth.**
- **Every KDE part.** We read the ones named here. The desktop has many more.

## See it yourself

These commands are part of Nizho.

```
sudo tcpdump -n -i any not port 22      # every packet, until you press Ctrl+C
ss -tunp                                # connections that are open now, and your programs that hold them
systemctl list-timers                   # what the system does at set times
systemctl --user list-timers            # the same for your account
```

`scripts/test-firefox-contacts.py` in this repository repeats the Firefox measurement.

If you see an address that is missing here, please [tell us](https://github.com/nizho-os/nizho/issues/new). Leave out your own
addresses and network names when you paste output.
