#!/usr/bin/env python3
"""Check sandbox launch arguments using a fake bwrap and temporary home."""
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import tempfile
import unittest

REPO = Path(__file__).resolve().parents[1]
PROFILE = '.local/share/nizho/firefox-profile'
CACHE = '.cache/nizho/firefox-cache'


APP_ID = 'org.nizho.SandboxedFirefox'
HOST_BUS = f'/run/user/{os.getuid()}/bus'


def host_has_portal_inputs():
    """The wrapper starts the portal proxy only where the proxy program and the session bus exist."""
    try:
        return os.access('/usr/bin/xdg-dbus-proxy', os.X_OK) and stat.S_ISSOCK(os.stat(HOST_BUS).st_mode)
    except OSError:
        return False


PORTAL = host_has_portal_inputs()
needs_portal = unittest.skipUnless(PORTAL, 'xdg-dbus-proxy or the session bus is not available here')


def same_launch(args):
    """The proxy socket name carries the wrapper's process id; drop it to compare two launches."""
    return [re.sub(r'proxy-\d+$', 'proxy-PID', a) for a in args]


class WrapperTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix='nizho-browser-test-')
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.home = self.root / 'home with spaces'
        self.home.mkdir()
        self.bin = self.root / 'bin'
        self.bin.mkdir()
        fake = self.bin / 'bwrap'
        # Stands in for bubblewrap: prints the arguments (the proxy's call goes to the pipe the
        # wrapper reads its ready byte from), logs every call, and saves /.flatpak-info.
        fake.write_text("""#!/usr/bin/python3
import json, os, sys
args = sys.argv[1:]
with open(os.environ['FAKE_LOG'], 'a') as log:
    log.write(json.dumps(args) + '\\n')
if '/.flatpak-info' in args:
    fd = int(args[args.index('/.flatpak-info') - 1])
    with open(os.environ['FAKE_INFO'], 'wb') as info:
        info.write(os.read(fd, 4096))
if 'xdg-dbus-proxy' in ' '.join(args) and os.environ.get('FAKE_PROXY_FAILS'):
    sys.exit(1)
print(json.dumps(args))
""")
        fake.chmod(0o755)
        self.wrapper = Path(os.environ.get('NIZHO_BROWSER_WRAPPER_SOURCE',
            Path(__file__).resolve().parents[1] / 'system' / 'nizho-firefox'))
        self.env = dict(os.environ, HOME=str(self.home), WAYLAND_DISPLAY='wayland-0',
                        PATH=str(self.bin) + ':/usr/bin:/bin', NIZHO_TEST_SECRET='synthetic-secret',
                        FAKE_LOG=str(self.root / 'calls.jsonl'), FAKE_INFO=str(self.root / 'flatpak-info'))

    def run_wrapper(self, *args):
        return subprocess.run(['bash', str(self.wrapper), *args], env=self.env,
                              capture_output=True, text=True, timeout=5)

    def plain_home(self):
        """A home path with no spaces, which is what turns the private bus on."""
        self.home = self.root / 'home'
        self.home.mkdir()
        self.env['HOME'] = str(self.home)
        return self.home

    @staticmethod
    def pairs(args, flag):
        return [(args[i + 1], args[i + 2]) for i, arg in enumerate(args) if arg == flag]

    def binds(self, args):
        """The writable binds other than the filtered portal socket and the document folder."""
        return [(src, dst) for src, dst in self.pairs(args, '--bind') if dst not in (HOST_BUS, f"/run/user/{os.getuid()}/doc")]

    def calls(self):
        """Every bubblewrap call the wrapper made: the proxy's first (if any), then the browser's."""
        return [json.loads(line) for line in (self.root / 'calls.jsonl').read_text().splitlines()]

    def test_environment_is_allowlisted_and_capabilities_are_dropped(self):
        result = self.run_wrapper('https://example.invalid/')
        self.assertEqual(result.returncode, 0, result.stderr)
        args = json.loads(result.stdout)
        self.assertIn('--clearenv', args)
        self.assertEqual(args[args.index('--cap-drop') + 1], 'ALL')
        names = {args[i + 1] for i, value in enumerate(args) if value == '--setenv'}
        expected = {'PATH', 'HOME', 'LANG', 'LC_ALL', 'XDG_RUNTIME_DIR',
                    'WAYLAND_DISPLAY', 'MOZ_ENABLE_WAYLAND', 'MOZ_LEGACY_HOME', 'PULSE_SERVER'}
        if PORTAL:
            expected.add('DBUS_SESSION_BUS_ADDRESS')
        self.assertEqual(names, expected)
        self.assertNotIn('synthetic-secret', args)
        self.assertIn('--new-session', args)

    def test_audio_sockets_and_server_are_explicit_without_exposing_runtime_directory(self):
        self.env['PULSE_SERVER'] = 'tcp:untrusted.invalid'
        args = json.loads(self.run_wrapper().stdout)
        runtime = f'/run/user/{os.getuid()}'
        binds = [(args[i + 1], args[i + 2]) for i, arg in enumerate(args) if arg == '--bind-try']
        for socket in [f'{runtime}/pulse/native', f'{runtime}/pipewire-0']:
            self.assertIn((socket, socket), binds)
        self.assertNotIn((runtime, runtime), binds)
        self.assertNotIn((f'{runtime}/pulse', f'{runtime}/pulse'), binds)
        pos = args.index('PULSE_SERVER')
        self.assertEqual(args[pos + 1], f'unix:{runtime}/pulse/native')
        self.assertNotIn('tcp:untrusted.invalid', args)

    def test_downloads_symlink_cannot_expose_the_whole_home(self):
        (self.home / 'Downloads').symlink_to(self.home, target_is_directory=True)
        result = self.run_wrapper()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('symlink', result.stderr)
        self.assertEqual(result.stdout, '')

    def test_downloads_symlink_to_another_directory_is_rejected(self):
        outside = self.root / 'outside'
        outside.mkdir()
        (self.home / 'Downloads').symlink_to(outside, target_is_directory=True)
        self.assertNotEqual(self.run_wrapper().returncode, 0)

    def test_socket_path_cannot_request_arbitrary_host_binds(self):
        for name in ['../../other', '/tmp/socket', '..', '']:
            if not name:
                continue  # An empty value intentionally selects wayland-0.
            self.env['WAYLAND_DISPLAY'] = name
            self.assertNotEqual(self.run_wrapper().returncode, 0, name)

    def test_shell_and_browser_use_the_same_boundary(self):
        normal = json.loads(self.run_wrapper().stdout)
        shell = json.loads(self.run_wrapper('--shell', '-c', 'true').stdout)
        self.assertEqual(same_launch(normal[:-1]), same_launch(shell[:-3]))
        self.assertEqual(shell[-3:], ['/bin/bash', '-c', 'true'])
        private = json.loads(self.run_wrapper('--private-session').stdout)
        shell = json.loads(self.run_wrapper('--private-session', '--shell', '-c', 'true').stdout)
        self.assertEqual(same_launch(private[:-1]), same_launch(shell[:-3]))

    def test_browser_arguments_are_preserved_without_shell_evaluation(self):
        url = 'https://example.invalid/;touch /tmp/never-run'
        args = json.loads(self.run_wrapper(url).stdout)
        self.assertEqual(args[-1], url)
        self.assertEqual(self.binds(args)[0], (str(self.home / 'Downloads'),) * 2)
        private = json.loads(self.run_wrapper('--private-session', url).stdout)
        self.assertEqual(private[-2:], ['/usr/bin/firefox-unwrapped', url])
        self.assertNotIn('--private-session', private)

    def test_saved_profile_is_bound_at_dot_mozilla_and_created_private(self):
        result = self.run_wrapper()
        self.assertEqual(result.returncode, 0, result.stderr)
        args = json.loads(result.stdout)
        profile = self.home / PROFILE
        self.assertEqual(self.binds(args),
                         [(str(self.home / 'Downloads'),) * 2, (str(profile), str(self.home / '.mozilla')),
                          (str(self.home / CACHE), str(self.home / '.cache/mozilla'))])
        self.assertEqual(stat.S_IMODE(profile.stat().st_mode), 0o700)
        self.assertEqual(stat.S_IMODE((self.home / CACHE).stat().st_mode), 0o700)
        self.assertEqual((self.home / CACHE).stat().st_uid, os.getuid())
        self.assertEqual(profile.stat().st_uid, os.getuid())
        # No tmpfs sits on the profile or on anything under the home folder.
        tmpfs = [args[i + 1] for i, arg in enumerate(args) if arg == '--tmpfs']
        self.assertEqual(tmpfs, ['/etc', '/tmp', '/run', '/home', '/root'])
        # The bind comes after the /home tmpfs, or the tmpfs would cover it.
        self.assertGreater(args.index(str(profile)), args.index('/home'))
        self.assertEqual(args[args.index('MOZ_LEGACY_HOME') + 1], '1')

    def test_home_reached_through_a_symlink_like_fedora_home_works(self):
        # Fedora bootc has /home -> /var/home. HOME may name either path.
        real = self.root / 'var' / 'home' / 'user'
        real.mkdir(parents=True)
        (self.root / 'home').symlink_to(self.root / 'var' / 'home', target_is_directory=True)
        for home in [self.root / 'home' / 'user', real]:
            self.env['HOME'] = str(home)
            result = self.run_wrapper('https://example.invalid/')
            self.assertEqual(result.returncode, 0, result.stderr)
            args = json.loads(result.stdout)
            self.assertIn((str(home / PROFILE), str(home / '.mozilla')), self.pairs(args, '--bind'))
            self.assertIn((str(home / 'Downloads'), str(home / 'Downloads')), self.pairs(args, '--bind'))
            self.assertIn(('--dir', str(home)), list(zip(args, args[1:])))
        self.assertEqual(stat.S_IMODE((real / PROFILE).stat().st_mode), 0o700)

    def test_an_existing_profile_folder_is_reused_and_its_contents_kept(self):
        profile = self.home / PROFILE
        profile.mkdir(parents=True)
        (profile / 'keep').write_text('bookmarks')
        self.assertEqual(self.run_wrapper().returncode, 0)
        self.assertEqual((profile / 'keep').read_text(), 'bookmarks')

    def test_private_session_binds_no_host_profile(self):
        self.plain_home()
        result = self.run_wrapper('--private-session')
        self.assertEqual(result.returncode, 0, result.stderr)
        args = json.loads(result.stdout)
        self.assertEqual(self.binds(args), [(str(self.home / 'Downloads'),) * 2])
        self.assertFalse((self.home / '.local').exists())
        self.assertNotIn('.mozilla', ' '.join(args))
        # A private session has no cache folder on disk: ~/.cache/mozilla stays on the tmpfs.
        self.assertNotIn('/.cache', ' '.join(args))
        self.assertFalse((self.home / '.cache').exists())
        self.assertNotIn('/etc/passwd', args)
        self.assertEqual(args[-1], '/usr/bin/firefox-unwrapped')

    def test_private_session_differs_from_the_saved_one_only_by_the_profile(self):
        self.plain_home()
        saved = same_launch(json.loads(self.run_wrapper('--shell', '-c', 'true').stdout))
        private = same_launch(json.loads(self.run_wrapper('--private-session', '--shell', '-c', 'true').stdout))
        # Only the app id differs, so the document folder is a different one.
        private = [a.replace('.SandboxedFirefox.Private', '.SandboxedFirefox') for a in private]
        extra = ['--bind', str(self.home / PROFILE), str(self.home / '.mozilla'),
                 '--bind', str(self.home / CACHE), str(self.home / '.cache/mozilla')]
        cut = saved.index('--chdir')
        self.assertEqual(saved[cut - len(extra):cut], extra)
        self.assertEqual(saved[:cut - len(extra)] + saved[cut:], private)

    def test_symlinked_profile_folder_is_refused(self):
        outside = self.root / 'outside'
        outside.mkdir()
        (self.home / '.local/share/nizho').mkdir(parents=True)
        (self.home / PROFILE).symlink_to(outside, target_is_directory=True)
        result = self.run_wrapper()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('not a link', result.stderr)
        self.assertEqual(result.stdout, '')
        self.assertEqual(list(outside.iterdir()), [])

    def test_profile_reached_through_a_symlinked_parent_is_refused(self):
        outside = self.root / 'outside'
        (outside / 'nizho/firefox-profile').mkdir(parents=True)
        (self.home / '.local').mkdir()
        (self.home / '.local/share').symlink_to(outside, target_is_directory=True)
        result = self.run_wrapper()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('outside its expected place', result.stderr)
        self.assertEqual(result.stdout, '')

    def test_profile_path_that_is_a_file_is_refused(self):
        (self.home / '.local/share/nizho').mkdir(parents=True)
        (self.home / PROFILE).write_text('')
        result = self.run_wrapper()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('not a folder', result.stderr)
        self.assertEqual(result.stdout, '')

    def test_profile_folder_owned_by_another_user_is_refused(self):
        # A real foreign-owned folder needs root, so a fake `stat` reports one.
        fake = self.bin / 'stat'
        fake.write_text('#!/bin/sh\necho 4294967294\n')
        fake.chmod(0o755)
        result = self.run_wrapper()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('another user', result.stderr)
        self.assertEqual(result.stdout, '')

    def test_private_session_ignores_a_bad_profile_folder(self):
        (self.home / '.local/share/nizho').mkdir(parents=True)
        (self.home / PROFILE).symlink_to(self.root, target_is_directory=True)
        self.assertEqual(self.run_wrapper('--private-session').returncode, 0)

    def test_cache_folder_unsafe_states_are_refused(self):
        outside = self.root / 'outside'
        outside.mkdir()
        (self.home / '.cache/nizho').mkdir(parents=True)
        (self.home / CACHE).symlink_to(outside, target_is_directory=True)
        result = self.run_wrapper()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('cache folder must be a real folder', result.stderr)
        self.assertEqual(result.stdout, '')
        self.assertEqual(list(outside.iterdir()), [])
        (self.home / CACHE).unlink()
        (self.home / CACHE).write_text('')
        result = self.run_wrapper()
        self.assertIn('cache path exists but is not a folder', result.stderr)
        self.assertEqual(result.stdout, '')
        (self.home / CACHE).unlink()
        # Reached through a link higher up.
        (outside / 'nizho/firefox-cache').mkdir(parents=True)
        shutil.rmtree(self.home / '.cache')
        (self.home / '.cache').symlink_to(outside, target_is_directory=True)
        result = self.run_wrapper()
        self.assertIn('cache folder resolves outside its expected place', result.stderr)
        self.assertEqual(result.stdout, '')

    def test_private_session_ignores_a_bad_cache_folder(self):
        (self.home / '.cache/nizho').mkdir(parents=True)
        (self.home / CACHE).symlink_to(self.root, target_is_directory=True)
        self.assertEqual(self.run_wrapper('--private-session').returncode, 0)

    def test_gpu_is_reachable_but_nvidia_nodes_and_most_of_sys_are_not(self):
        args = json.loads(self.run_wrapper().stdout)
        nodes = self.pairs(args, '--dev-bind-try')
        for src, dst in nodes:
            self.assertEqual(src, dst)
            self.assertRegex(src, r'^/dev/dri/(card|renderD)\d+$')
            # The device nodes come after --dev /dev, or the new /dev would cover them.
            self.assertGreater(args.index(src), args.index('--dev'))
            # Never the node of an NVIDIA GPU (PCI vendor 0x10de).
            sysnode = os.path.realpath('/sys/dev/char/%d:%d' % (os.major(os.stat(src).st_rdev), os.minor(os.stat(src).st_rdev)))
            vendor = Path(sysnode.split('/drm/')[0], 'vendor').read_text().strip()
            self.assertNotEqual(vendor, '0x10de')
        self.assertFalse([a for a in args if a.startswith('/dev/nvidia')])
        # Under /sys only PCI device folders (read-only) and the links that name them.
        for src, dst in self.pairs(args, '--ro-bind'):
            if dst.startswith('/sys'):
                self.assertRegex(src, r'^/sys/devices/.+')
                self.assertEqual(src, dst)
        links = self.pairs(args, '--symlink')
        for target, dst in links:
            self.assertRegex(dst, r'^/sys/dev/char/\d+:\d+$')
            self.assertTrue(target.startswith('../../devices/'))
        for flag in ['--bind', '--bind-try', '--dev-bind', '--ro-bind-try']:
            self.assertFalse([p for p in self.pairs(args, flag) if p[1].startswith('/sys')])
        # A private session gets the same graphics access.
        private = json.loads(self.run_wrapper('--private-session').stdout)
        self.assertEqual(self.pairs(private, '--dev-bind-try'), nodes)
        self.assertEqual(self.pairs(private, '--symlink'), links)

    def test_host_dbus_and_network_rules_are_unchanged(self):
        self.plain_home()
        runtime = f'/run/user/{os.getuid()}'
        for mode in [(), ('--private-session',)]:
            args = json.loads(self.run_wrapper(*mode).stdout)
            # No host bus socket is ever a bind source; the browser's bus is the proxy's socket.
            joined = '\n'.join(args)
            self.assertNotIn('/run/dbus', joined)
            self.assertNotIn('/var/run', joined)
            self.assertNotIn('/.flatpak-info', joined)
            for flag in ['--bind', '--bind-try', '--ro-bind', '--ro-bind-try']:
                self.assertNotIn(HOST_BUS, [src for src, _ in self.pairs(args, flag)])
            expected = [f'{runtime}/wayland-0', f'{runtime}/pipewire-0', f'{runtime}/pulse/native']
            self.assertEqual(sorted(dst for _, dst in self.pairs(args, '--bind-try')), sorted(expected))
            # The network namespace was shared before and still is; the other namespaces stay.
            unshare = sorted(a for a in args if a.startswith('--unshare') or a == '--share-net')
            self.assertEqual(unshare, ['--unshare-ipc', '--unshare-pid', '--unshare-uts'])
            self.assertIn('--die-with-parent', args)
            # /etc is still the same allowlist.
            etc = sorted(dst for _, dst in self.pairs(args, '--ro-bind-try'))
            self.assertEqual(etc, sorted('/etc/' + n for n in [
                'resolv.conf', 'hosts', 'nsswitch.conf', 'ssl', 'pki', 'fonts', 'localtime',
                'ld.so.cache', 'ld.so.conf.d', 'alternatives']))
            # The only other read-only binds are GPU folders under /sys/devices (see the GPU test).
            self.assertEqual([p for p in self.pairs(args, '--ro-bind') if not p[0].startswith('/sys/devices/')],
                             [(d, d) for d in ['/usr', '/lib', '/lib64', '/bin', '/sbin']])

    @needs_portal
    def test_the_browser_gets_only_the_filtered_socket_and_the_document_folder(self):
        self.plain_home()
        args = json.loads(self.run_wrapper().stdout)
        runtime = f'/run/user/{os.getuid()}'
        socks = [src for src, dst in self.pairs(args, '--bind') if dst == HOST_BUS]
        self.assertEqual(len(socks), 1)
        self.assertRegex(socks[0], rf'^{runtime}/nizho-firefox/proxy-\d+$')
        self.assertEqual(args[args.index('DBUS_SESSION_BUS_ADDRESS') + 1], f'unix:path={HOST_BUS}')
        self.assertIn((f'{runtime}/doc/by-app/{APP_ID}', f'{runtime}/doc'), self.pairs(args, '--bind'))
        # The identity file belongs to the proxy alone.
        self.assertNotIn('/.flatpak-info', args)
        self.assertNotIn('--ro-bind-data', args)

    @needs_portal
    def test_the_proxy_runs_in_its_own_bubblewrap_as_the_named_app_with_a_narrow_filter(self):
        self.plain_home()
        self.run_wrapper()
        proxy, browser = self.calls()
        self.assertEqual(browser[-1], '/usr/bin/firefox-unwrapped')
        self.assertEqual(self.pairs(proxy, '--ro-bind-data')[0][1], '/.flatpak-info')
        self.assertEqual((self.root / 'flatpak-info').read_text().splitlines()[:2],
                         ['[Application]', f'name={APP_ID}'])
        self.assertIn('--die-with-parent', proxy)
        self.assertEqual(proxy[proxy.index('--cap-drop') + 1], 'ALL')
        self.assertIn(('/usr', '/usr'), self.pairs(proxy, '--ro-bind'))
        # Nothing of the user's home, profile or Downloads is in the proxy's view.
        self.assertNotIn(str(self.home), ' '.join(proxy))
        rest = proxy[proxy.index('/usr/bin/xdg-dbus-proxy'):]
        self.assertEqual(rest[1], '--fd=1')
        self.assertEqual(rest[2], f'unix:path={HOST_BUS}')
        self.assertRegex(rest[3], r'/nizho-firefox/proxy-\d+$')
        rules = rest[4:]
        portal = 'org.freedesktop.portal.Desktop'
        path = '@/org/freedesktop/portal/desktop'
        self.assertEqual(sorted(rules), sorted([
            '--filter',
            f'--call={portal}=org.freedesktop.portal.FileChooser.*{path}',
            f'--call={portal}=org.freedesktop.DBus.Properties.Get{path}',
            f'--broadcast={portal}=org.freedesktop.portal.Request.*@/org/freedesktop/portal/desktop/request/*',
            '--own=org.mozilla.firefox.*']))

    @needs_portal
    def test_a_private_session_does_not_own_firefox_names(self):
        self.plain_home()
        self.run_wrapper('--private-session')
        proxy = self.calls()[0]
        rules = proxy[proxy.index('/usr/bin/xdg-dbus-proxy'):]
        self.assertFalse([r for r in rules if r.startswith(('--own', '--talk', '--see'))])
        self.assertIn('--filter', rules)
        # Its own app id, so picks made in the saved session are not shared with it.
        self.assertEqual((self.root / 'flatpak-info').read_text().splitlines()[1], f'name={APP_ID}.Private')
        args = self.calls()[1]
        runtime = f'/run/user/{os.getuid()}'
        self.assertIn((f'{runtime}/doc/by-app/{APP_ID}.Private', f'{runtime}/doc'), self.pairs(args, '--bind'))

    def test_the_proxy_rules_in_the_script_are_exactly_the_known_list(self):
        text = self.wrapper.read_text()
        block = text[text.index('local rules=(') + len('local rules=('):]
        block = block[:block.index('\n    )\n')]
        lines = [line.strip().strip("'") for line in block.splitlines() if line.strip()]
        portal = 'org.freedesktop.portal.Desktop'
        path = '@/org/freedesktop/portal/desktop'
        self.assertEqual(lines, [
            '--filter',
            f'--call={portal}=org.freedesktop.portal.FileChooser.*{path}',
            f'--call={portal}=org.freedesktop.DBus.Properties.Get{path}',
            f'--broadcast={portal}=org.freedesktop.portal.Request.*@/org/freedesktop/portal/desktop/request/*'])
        self.assertNotIn('--see', text)
        self.assertNotIn('--talk', text)
        self.assertEqual(re.findall(r"--own=\S+", text), ["--own=org.mozilla.firefox.*')"])

    @needs_portal
    def test_without_a_working_proxy_the_browser_starts_with_no_bus(self):
        self.plain_home()
        self.env['FAKE_PROXY_FAILS'] = '1'
        result = self.run_wrapper('https://example.invalid/')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('using the browser file dialog', result.stderr)
        args = json.loads(result.stdout)
        self.assertNotIn('DBUS_SESSION_BUS_ADDRESS', args)
        self.assertNotIn(HOST_BUS, args)
        self.assertEqual(args[-2:], ['/usr/bin/firefox-unwrapped', 'https://example.invalid/'])
        self.assertEqual([dst for _, dst in self.pairs(args, '--bind-try')],
                         [f'/run/user/{os.getuid()}/{n}' for n in ['wayland-0', 'pipewire-0', 'pulse/native']])
        self.assertEqual(list((Path(HOST_BUS).parent / 'nizho-firefox').glob('proxy-*')), [])

    @unittest.skipUnless(shutil.which('bwrap'), 'bubblewrap is not installed')
    def test_real_bubblewrap_shows_the_profile_and_downloads_and_nothing_else(self):
        # Skip where bubblewrap cannot build this kind of sandbox at all (no
        # unprivileged namespaces, or a system without these folders).
        probe = ['bwrap', '--unshare-pid', '--proc', '/proc', '--dev', '/dev']
        for folder in ['/usr', '/lib', '/lib64', '/bin', '/sbin']:
            probe += ['--ro-bind', folder, folder]
        if subprocess.run(probe + ['/bin/true'], capture_output=True).returncode:
            self.skipTest('bubblewrap cannot build a sandbox on this machine')
        self.plain_home()
        (self.home / 'secret.txt').write_text('secret')
        self.env['PATH'] = '/usr/bin:/bin'
        probe = 'cd "$HOME" && ls -A && echo kept > .mozilla/kept && test ! -e /.flatpak-info && test ! -e /etc/passwd'
        result = subprocess.run(['bash', str(self.wrapper), '--shell', '-c', probe], env=self.env,
                                capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(sorted(result.stdout.split()), ['.cache', '.mozilla', 'Downloads'])
        self.assertEqual((self.home / PROFILE / 'kept').read_text(), 'kept\n')
        self.assertTrue((self.home / CACHE).is_dir())
        result = subprocess.run(['bash', str(self.wrapper), '--private-session', '--shell', '-c',
                                 'cd "$HOME" && ls -A && mkdir .mozilla && echo gone > .mozilla/gone'],
                                env=self.env, capture_output=True, text=True, timeout=30)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.split(), ['Downloads'])
        self.assertFalse((self.home / PROFILE / 'gone').exists())
        self.assertFalse((self.home / '.mozilla').exists())


class PolicyTests(unittest.TestCase):
    def test_policies_turn_off_telemetry_studies_and_browser_doh(self):
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        self.assertIs(policies['DisableTelemetry'], True)
        self.assertIs(policies['DisableFirefoxStudies'], True)
        self.assertEqual(policies['DNSOverHTTPS'], {'Enabled': False, 'Locked': True})
        self.assertIs(policies['EnableTrackingProtection']['Value'], True)

    def test_policies_save_the_session_less_often_and_unload_tabs_under_memory_pressure(self):
        prefs = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']['Preferences']
        # Status "default": the user can still change them in about:config.
        self.assertEqual(prefs['browser.sessionstore.interval'], {'Value': 60000, 'Status': 'default'})
        self.assertEqual(prefs['browser.tabs.unloadOnLowMemory'], {'Value': True, 'Status': 'default'})
        for name, pref in prefs.items():
            self.assertEqual(sorted(pref), ['Status', 'Value'], name)
            self.assertEqual(pref['Status'], 'default', name)

    def test_policies_send_the_file_dialog_through_the_portal(self):
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        self.assertEqual(policies['Preferences']['widget.use-xdg-desktop-portal.file-picker'],
                         {'Value': 1, 'Status': 'default'})


class DesktopFileTests(unittest.TestCase):
    PATH = REPO / 'system' / 'org.mozilla.firefox.desktop'

    def sections(self):
        out, name = {}, None
        for line in self.PATH.read_text().splitlines():
            if line.startswith('[') and line.endswith(']'):
                name = line[1:-1]
                out[name] = {}
            elif '=' in line and name:
                key, value = line.split('=', 1)
                out[name][key] = value
        return out

    def test_private_session_action_is_listed_and_defined(self):
        sections = self.sections()
        entry = sections['Desktop Entry']
        self.assertEqual(entry['Exec'], 'firefox %u')
        actions = entry['Actions'].rstrip(';').split(';')
        self.assertEqual(actions, ['new-window', 'new-private-window', 'profile-manager-window',
                                   'nizho-private-session'])
        for action in actions:
            self.assertIn(f'Desktop Action {action}', sections)
        ours = sections['Desktop Action nizho-private-session']
        self.assertEqual(ours, {'Name': 'New private session, nothing saved',
                                'Exec': 'firefox --private-session %u'})

    def test_every_launch_goes_through_the_wrapper(self):
        for name, keys in self.sections().items():
            if 'Exec' in keys:
                self.assertTrue(keys['Exec'].startswith('firefox '), name)

    def test_the_image_installs_it_over_the_packaged_launcher(self):
        text = (REPO / 'Containerfile').read_text()
        line = 'COPY system/org.mozilla.firefox.desktop /usr/share/applications/org.mozilla.firefox.desktop'
        self.assertEqual(text.count(line), 1)
        # It must sit in the files stage, which is copied in after Firefox is installed.
        files = text.index('FROM scratch AS files')
        self.assertTrue(files < text.index(line) < text.index('FROM scratch AS bins'))
        self.assertLess(text.index('dnf install --setopt=keepcache=True -y firefox bubblewrap'),
                        text.index('COPY --from=files / /'))

    @unittest.skipUnless(shutil.which('desktop-file-validate'), 'desktop-file-validate is not installed')
    def test_it_is_a_valid_desktop_file(self):
        result = subprocess.run(['desktop-file-validate', str(self.PATH)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


if __name__ == '__main__':
    unittest.main()
