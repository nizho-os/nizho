#!/usr/bin/env python3
"""Record which hosts a brand-new, untouched Firefox profile contacts with Nizho's policy file.

A manual test, not part of CI: it needs the internet, a Firefox folder and the programs
pasta (passt), bwrap, Xvfb and dbus-daemon. It skips when one of them is missing.

    NIZHO_FIREFOX_DIR=/usr/lib64/firefox python3 -I scripts/test-firefox-contacts.py

NIZHO_FIREFOX_DIR is a folder with the `firefox` program (Fedora's /usr/lib64/firefox, or an
unpacked build from Mozilla). NIZHO_FIREFOX_SECONDS is how long each start is watched (90).
NIZHO_FIREFOX_OUT keeps the results (host names and counts) in that folder.
NIZHO_FIREFOX_LOG=1 also turns on Firefox's own log there. The test does not need it and it
is off by default: it holds the full addresses Firefox asked for, and for the weather
requests the city of your IP address. Do not share it.

Firefox is started twice, each time with a new empty home on a tmpfs, on its own hidden X
display, with its own D-Bus and inside its own network namespace (pasta), so it cannot see
or change your profile, session bus or network settings. Inside the namespace a small
resolver logs every name Firefox asks for, and a packet listener logs connection starts,
TLS server names and QUIC destinations. What is sent inside TLS is not read. The resolver
passes the questions on to 9.9.9.9 on port 53 without encryption, also on a Nizho computer
that otherwise uses DNS over TLS: a network between you and Quad9 sees these names.

  1. control: the policy file without the weather setting. It must reach
     merino.services.mozilla.com, otherwise the second start proves nothing (Mozilla
     switches the weather card on per region from its side) and the test is skipped.
  2. the policy file as shipped. It must not reach Merino, and every name it does ask
     for must be in KNOWN below, the list docs/THREAT-MODEL.md gives.

The copies of the policy file get "DisableAppUpdate": true, because Fedora's Firefox has no
updater and a build from Mozilla would fetch its own update during the test.
"""
import json
import os
from pathlib import Path
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import unittest

REPO = Path(__file__).resolve().parents[1]
POLICY = REPO / 'system' / 'firefox-policies.json'
WEATHER_PREF = 'browser.newtabpage.activity-stream.feeds.weatherfeed'
MERINO = 'merino.services.mozilla.com'
RESOLVER = '9.9.9.9'

# Every name a new profile asked for in the measured runs, and what it is for.
KNOWN = {
    'firefox.settings.services.mozilla.com': 'Remote Settings: block lists, tracking lists, search settings, rollouts',
    'firefox-settings-attachments.cdn.mozilla.net': 'files that belong to Remote Settings',
    'content-signature-2.cdn.mozilla.net': 'certificates that sign Remote Settings data',
    'location.services.mozilla.com': 'one country lookup from the IP address',
    'push.services.mozilla.com': 'web push connection',
    'accounts.firefox.com': 'sign-in offer of the welcome page',
    'archive.mozilla.org': 'newer New Tab page code',
    'aus5.mozilla.org': 'update check for media plugins and system add-ons',
    'update.googleapis.com': 'Widevine media plugin, version check',
    'dl.google.com': 'Widevine media plugin, download',
    'www.google.com': 'Widevine media plugin, download',
    'edgedl.me.gvt1.com': 'Widevine media plugin, download',
    'ciscobinary.openh264.org': 'OpenH264 media plugin (builds from Mozilla; Fedora turns it off)',
    'safebrowsing.googleapis.com': 'Safe Browsing lists',
    'services.addons.mozilla.org': 'details of the built-in themes',
    # Seen in some starts only. The request is wrapped (OHTTP), the test cannot read it.
    'mozilla-ohttp.fastly-edge.com': "relay to Mozilla's New Tab ad service; not in every start",
    'prod.ohttp-gateway.prod.webservices.mozgcp.net': 'key for that relay; not in every start',
    'firefox-portal-detection.com': 'check for a Wi-Fi sign-in page, plain HTTP',
    'example.org': 'name lookup only: does DNS work',
    'ipv4only.arpa': 'name lookup only: IPv6-only network check',
    'cloudflare-dns.com': 'name lookup only: DNS check for HTTPS records',
    'support.mozilla.org': 'name lookup only: link on the page',
}
# Only the control start, which has the weather card, asks for these.
WEATHER = {
    MERINO: 'the place from the IP address, then its weather, for the New Tab weather card',
    'www.accuweather.com': 'name lookup only: link on the weather card',
}
# The shortcut tiles differ by country; their names are looked up, nothing is connected.
TILE_NOTE = 'name lookup only: a shortcut tile of the New Tab page'

INNER = r'''
export HOME=/home/tester XDG_RUNTIME_DIR=/run/user/1000 TMPDIR=/tmp
mkdir -p "$HOME" /tmp/.X11-unix; chmod 700 "$XDG_RUNTIME_DIR"; chmod 1777 /tmp/.X11-unix
export __EGL_VENDOR_LIBRARY_FILENAMES=/usr/share/glvnd/egl_vendor.d/50_mesa.json __GLX_VENDOR_LIBRARY_NAME=mesa LIBGL_ALWAYS_SOFTWARE=1
Xvfb :77 -screen 0 1280x800x24 -nolisten tcp -extension GLX >/out/xvfb.log 2>&1 &
for _ in $(seq 50); do [ -S /tmp/.X11-unix/X77 ] && break; sleep 0.1; done
export DISPLAY=:77
address=$(dbus-daemon --session --address=unix:tmpdir=/tmp --print-address=1 --fork 2>/out/dbus.log)
export DBUS_SESSION_BUS_ADDRESS="$address"
/opt/firefox/firefox --version >/out/version.txt 2>&1
if [ "${NIZHO_FIREFOX_LOG:-}" = 1 ]; then export MOZ_LOG=nsHttp:1 MOZ_LOG_FILE=/out/http; fi
exec /opt/firefox/firefox >/out/firefox.log 2>&1
'''


def read_name(data, pos, depth=0):
    parts, after = [], None
    while True:
        length = data[pos]
        if length == 0:
            pos += 1
            break
        if length & 0xC0 == 0xC0:
            if depth > 10:
                raise ValueError('pointer loop')
            if after is None:
                after = pos + 2
            parts.append(read_name(data, ((length & 0x3F) << 8) | data[pos + 1], depth + 1)[0])
            break
        parts.append(data[pos + 1:pos + 1 + length].decode('ascii', 'replace'))
        pos += 1 + length
    return '.'.join(p for p in parts if p).lower(), (after if after is not None else pos)


def tls_server_name(payload):
    try:
        if len(payload) < 45 or payload[0] != 0x16 or payload[5] != 0x01:
            return None
        pos = 43
        pos += 1 + payload[pos]
        pos += 2 + struct.unpack_from('>H', payload, pos)[0]
        pos += 1 + payload[pos]
        end = pos + 2 + struct.unpack_from('>H', payload, pos)[0]
        pos += 2
        while pos + 4 <= min(end, len(payload)):
            kind, length = struct.unpack_from('>HH', payload, pos)
            pos += 4
            if kind == 0:
                size = struct.unpack_from('>H', payload, pos + 3)[0]
                return payload[pos + 5:pos + 5 + size].decode('ascii', 'replace').lower()
            pos += length
    except (IndexError, struct.error):
        pass
    return None


class Recorder:
    """Runs inside the network namespace."""

    def __init__(self):
        self.lock = threading.Lock()
        self.questions, self.tls, self.starts, self.quic = {}, {}, {}, {}
        self.names_of, self.other_dns = {}, set()

    def count(self, table, key):
        with self.lock:
            table[key] = table.get(key, 0) + 1

    def question(self, query):
        try:
            name, pos = read_name(query, 12)
            if struct.unpack_from('>H', query, pos)[0] in (1, 28, 65):
                self.count(self.questions, name)
        except (IndexError, struct.error, ValueError):
            pass

    def answer(self, reply):
        try:
            questions, answers = struct.unpack_from('>HH', reply, 4)
            pos, asked = 12, None
            for _ in range(questions):
                asked, pos = read_name(reply, pos)
                pos += 4
            for _ in range(answers):
                pos = read_name(reply, pos)[1]
                kind, _, _, size = struct.unpack_from('>HHIH', reply, pos)
                pos += 10
                family = {(1, 4): socket.AF_INET, (28, 16): socket.AF_INET6}.get((kind, size))
                if family and asked:
                    with self.lock:
                        self.names_of.setdefault(socket.inet_ntop(family, reply[pos:pos + size]), set()).add(asked)
                pos += size
        except (IndexError, struct.error, ValueError):
            pass

    def forward(self, query):
        self.question(query)
        with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as up:
            up.settimeout(4)
            try:
                up.sendto(query, (RESOLVER, 53))
                reply = up.recvfrom(65535)[0]
            except OSError:
                return None
        self.answer(reply)
        return reply

    def udp_resolver(self):
        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        sock.bind(('127.0.0.1', 53))

        def one(query, sender):
            reply = self.forward(query)
            if reply:
                sock.sendto(reply, sender)
        while True:
            query, sender = sock.recvfrom(65535)
            threading.Thread(target=one, args=(query, sender), daemon=True).start()

    def tcp_resolver(self):
        sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        sock.bind(('127.0.0.1', 53))
        sock.listen(16)
        while True:
            conn = sock.accept()[0]
            try:
                size = struct.unpack('>H', conn.recv(2))[0]
                query = b''
                while len(query) < size:
                    query += conn.recv(size - len(query))
                reply = self.forward(query)
                if reply:
                    conn.sendall(struct.pack('>H', len(reply)) + reply)
            except (OSError, struct.error):
                pass
            finally:
                conn.close()

    def listen(self):
        sock = socket.socket(socket.AF_PACKET, socket.SOCK_DGRAM, socket.htons(0x0003))
        while True:
            packet, sender = sock.recvfrom(65535)
            if sender[0] == 'lo' or sender[2] != 4:   # only what leaves through the tap
                continue
            try:
                version = packet[0] >> 4
                if version == 4:
                    protocol, body = packet[9], packet[(packet[0] & 15) * 4:]
                    to = socket.inet_ntop(socket.AF_INET, packet[16:20])
                elif version == 6:
                    protocol, body = packet[6], packet[40:]
                    to = socket.inet_ntop(socket.AF_INET6, packet[24:40])
                else:
                    continue
                port = struct.unpack_from('>H', body, 2)[0]
                if protocol == 6:
                    if body[13] & 0x12 == 0x02:
                        self.count(self.starts, f'{to} port {port}')
                    name = tls_server_name(body[(body[12] >> 4) * 4:])
                    if name:
                        self.count(self.tls, name)
                        with self.lock:
                            self.names_of.setdefault(to, set()).add(name)
                    if port == 53:
                        self.other_dns.add(to)
                elif protocol == 17:
                    if port == 443:
                        self.count(self.quic, to)
                    elif port == 53 and to != RESOLVER:
                        self.other_dns.add(to)
            except (IndexError, struct.error):
                continue

    def run(self, out, seconds, command):
        subprocess.run(['ip', 'link', 'set', 'lo', 'up'], check=False)
        for job in (self.udp_resolver, self.tcp_resolver, self.listen):
            threading.Thread(target=job, daemon=True).start()
        time.sleep(0.5)
        browser = subprocess.Popen(command, start_new_session=True)
        try:
            browser.wait(timeout=seconds)
        except subprocess.TimeoutExpired:
            pass
        with self.lock:
            result = {
                'seconds': seconds,
                'names_asked': dict(sorted(self.questions.items())),
                'tls_server_names': dict(sorted(self.tls.items())),
                'connection_starts': {k: {'count': n, 'names': sorted(self.names_of.get(k.split(' ')[0], []))}
                                      for k, n in sorted(self.starts.items())},
                'quic': {k: sorted(self.names_of.get(k, [])) for k in sorted(self.quic)},
                'dns_past_the_logging_resolver': sorted(self.other_dns),
            }
        (Path(out) / 'summary.json').write_text(json.dumps(result, indent=1))
        try:
            os.killpg(browser.pid, signal.SIGTERM)
            time.sleep(2)
            os.killpg(browser.pid, signal.SIGKILL)
        except OSError:
            pass


def start_firefox(firefox, policies, out, seconds):
    """One start of Firefox with a new home; returns the recorder's summary."""
    out.mkdir(parents=True)
    ours = out / 'ours'  # laid over Firefox's folder, as the Containerfile does
    (ours / 'distribution').mkdir(parents=True)
    (ours / 'distribution' / 'policies.json').write_text(json.dumps({'policies': policies}, indent=2))
    (ours / 'defaults' / 'pref').mkdir(parents=True)
    shutil.copy(REPO / 'system' / 'firefox-autoconfig.js', ours / 'defaults' / 'pref' / 'nizho-autoconfig.js')
    shutil.copy(REPO / 'system' / 'firefox-nizho.cfg', ours / 'nizho.cfg')
    (out / 'resolv.conf').write_text('nameserver 127.0.0.1\n')
    (out / 'inner.sh').write_text(INNER)
    etc = [arg for name in ('hosts', 'nsswitch.conf', 'ssl', 'pki', 'crypto-policies', 'ca-certificates', 'fonts',
                            'localtime', 'ld.so.cache', 'ld.so.conf.d', 'alternatives', 'passwd', 'group')
           for arg in ('--ro-bind-try', f'/etc/{name}', f'/etc/{name}')]
    command = ['pasta', '--config-net', '--quiet', '-t', 'none', '-u', 'none', '-T', 'none', '-U', 'none', '--',
               sys.executable, '-I', str(Path(__file__).resolve()), '--record', str(out), str(seconds),
               'bwrap', '--unshare-user', '--uid', '1000', '--gid', '1000', '--unshare-pid', '--unshare-ipc',
               '--unshare-uts', '--die-with-parent', '--ro-bind', '/usr', '/usr',
               '--symlink', 'usr/bin', '/bin', '--symlink', 'usr/bin', '/sbin', '--symlink', 'usr/lib', '/lib',
               '--symlink', 'usr/lib64' if os.path.isdir('/usr/lib64') and not os.path.islink('/usr/lib64') else 'usr/lib',
               '/lib64',
               '--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp', '--tmpfs', '/run', '--dir', '/run/user/1000',
               '--tmpfs', '/home', '--tmpfs', '/var', '--dir', '/etc', *etc,
               '--ro-bind', str(out / 'resolv.conf'), '/etc/resolv.conf',
               '--overlay-src', str(firefox), '--overlay-src', str(ours), '--ro-overlay', '/opt/firefox',
               '--bind', str(out), '/out', '--clearenv', '--setenv', 'PATH', '/usr/bin',
               '--setenv', 'LANG', 'C.UTF-8',
               '--setenv', 'NIZHO_FIREFOX_LOG', os.environ.get('NIZHO_FIREFOX_LOG', ''),
               '/usr/bin/bash', '/out/inner.sh']
    subprocess.run(command, check=False, timeout=seconds + 120)
    return json.loads((out / 'summary.json').read_text())


def contacted(summary):
    return set(summary['names_asked']) | set(summary['tls_server_names'])


FIREFOX = os.environ.get('NIZHO_FIREFOX_DIR', '')
MISSING = [tool for tool in ('pasta', 'bwrap', 'Xvfb', 'dbus-daemon') if not shutil.which(tool)]


@unittest.skipUnless(FIREFOX and os.access(os.path.join(FIREFOX, 'firefox'), os.X_OK),
                     'set NIZHO_FIREFOX_DIR to a folder with the firefox program')
@unittest.skipIf(MISSING, 'not installed: ' + ', '.join(MISSING))
class NewProfileContacts(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        seconds = int(os.environ.get('NIZHO_FIREFOX_SECONDS', '90'))
        keep = os.environ.get('NIZHO_FIREFOX_OUT')
        cls.temp = None if keep else tempfile.TemporaryDirectory(prefix='nizho-firefox-contacts-')
        out = Path(keep or cls.temp.name)
        bus = f'/run/user/{os.getuid()}/bus'
        cls.bus_before = os.path.exists(bus)
        shipped = json.loads(POLICY.read_text())['policies']
        shipped['DisableAppUpdate'] = True
        control = json.loads(json.dumps(shipped))
        del control['Preferences'][WEATHER_PREF]
        stamp = time.strftime('%Y%m%d-%H%M%S')
        cls.control = start_firefox(Path(FIREFOX), control, out / f'{stamp}-control', seconds)
        cls.shipped = start_firefox(Path(FIREFOX), shipped, out / f'{stamp}-shipped', seconds)
        cls.bus_after = os.path.exists(bus)
        cls.version = (out / f'{stamp}-shipped' / 'version.txt').read_text().strip()
        print(f'\n{cls.version}, {seconds} s per start, {time.strftime("%Y-%m-%d %H:%M %Z")}')
        for title, summary in (('control (no weather setting)', cls.control), ('shipped policy', cls.shipped)):
            print(f'-- {title}')
            for name in sorted(contacted(summary)):
                tls = summary['tls_server_names'].get(name, 0)
                how = f'{tls} TLS connection(s)' if tls else 'no TLS connection'
                print(f'   {name}: {how}; {KNOWN.get(name) or WEATHER.get(name) or (TILE_NOTE if not tls else "NOT IN THE LIST")}')
            print(f'   QUIC to: {sorted({n for names in summary["quic"].values() for n in names})}')

    @classmethod
    def tearDownClass(cls):
        if cls.temp:
            cls.temp.cleanup()

    def need_control(self):
        if MERINO not in contacted(self.control):
            self.skipTest('the control start did not reach Merino (Mozilla decides per region and version '
                          'whether the weather card is on), so this run proves nothing about the setting')

    def test_the_browser_started_and_reached_the_internet(self):
        for summary in (self.control, self.shipped):
            self.assertIn('firefox.settings.services.mozilla.com', summary['tls_server_names'])

    def test_no_name_lookup_went_past_the_logging_resolver(self):
        for summary in (self.control, self.shipped):
            self.assertEqual(summary['dns_past_the_logging_resolver'], [])

    def test_the_shipped_policy_does_not_reach_merino(self):
        self.need_control()
        self.assertNotIn(MERINO, contacted(self.shipped))
        self.assertFalse([n for n in contacted(self.shipped) if 'merino' in n or 'accuweather' in n])

    def test_every_connection_goes_to_a_listed_host(self):
        # Names that are only looked up may be shortcut tiles, which differ by country.
        self.assertEqual(sorted(set(self.shipped['tls_server_names']) - set(KNOWN)), [])
        # Plain HTTP and QUIC carry no readable name: the address must belong to a listed name.
        starts = {where: start['names'] for where, start in self.shipped['connection_starts'].items()}
        for where, names in {**starts, **self.shipped['quic']}.items():
            self.assertTrue(set(names) & set(KNOWN), f'{where} belongs to no listed host: {names}')

    def test_the_real_session_bus_was_left_alone(self):
        self.assertEqual(self.bus_before, self.bus_after)


if __name__ == '__main__':
    if len(sys.argv) > 3 and sys.argv[1] == '--record':
        Recorder().run(sys.argv[2], int(sys.argv[3]), sys.argv[4:])
    else:
        unittest.main()
