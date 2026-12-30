#!/usr/bin/env python3
"""Check sandbox launch arguments using a fake bwrap and temporary home."""
import configparser
import fcntl
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import socket
import stat
import subprocess
import sys
import tempfile
import time
import unittest

REPO = Path(__file__).resolve().parents[1]
PROFILE = '.local/share/nizho/firefox-profile'
CACHE = '.cache/nizho-firefox'


APP_ID = 'org.nizho.SandboxedFirefox'
# Everything the browser may ask of the desktop. A longer list opens the sandbox further.
_DESK = 'org.freedesktop.portal.Desktop'
_PATH = '@/org/freedesktop/portal/desktop'
PROXY_RULES = [
    '--filter',
    f'--call={_DESK}=org.freedesktop.portal.FileChooser.OpenFile{_PATH}',
    f'--call={_DESK}=org.freedesktop.portal.FileChooser.SaveFile{_PATH}',
    f'--call={_DESK}=org.freedesktop.portal.FileChooser.SaveFiles{_PATH}',
    f'--call={_DESK}=org.freedesktop.portal.Camera.AccessCamera{_PATH}',
    f'--call={_DESK}=org.freedesktop.portal.Camera.OpenPipeWireRemote{_PATH}',
    f'--call={_DESK}=org.freedesktop.portal.ScreenCast.CreateSession{_PATH}',
    f'--call={_DESK}=org.freedesktop.portal.ScreenCast.SelectSources{_PATH}',
    f'--call={_DESK}=org.freedesktop.portal.ScreenCast.Start{_PATH}',
    f'--call={_DESK}=org.freedesktop.portal.ScreenCast.OpenPipeWireRemote{_PATH}',
    f'--call={_DESK}=org.freedesktop.portal.OpenURI.SchemeSupported{_PATH}',
    f'--call={_DESK}=org.freedesktop.DBus.Properties.Get{_PATH}',
    f'--call={_DESK}=org.freedesktop.DBus.Properties.GetAll{_PATH}',
    f'--call={_DESK}=org.freedesktop.portal.Request.Close{_PATH}/request/*',
    f'--call={_DESK}=org.freedesktop.portal.Session.Close{_PATH}/session/*',
    f'--broadcast={_DESK}=org.freedesktop.portal.Request.*{_PATH}/request/*',
    f'--broadcast={_DESK}=org.freedesktop.portal.Session.*{_PATH}/session/*',
]

# Added only when the desktop was told to ask about terminal and LibreOffice links.
OPEN_LINKS = f'--call={_DESK}=org.freedesktop.portal.OpenURI.OpenURI{_PATH}'

# Names the browser may take on the desktop's bus. Never for a private session.
OWN_NAMES = ['--own=org.mozilla.firefox.*', '--own=org.mpris.MediaPlayer2.firefox.*']


def needs(ready, why):
    """Skip a test whose tool is missing. In CI that is a failure: a test nobody runs proves nothing."""
    if ready or not os.environ.get('CI'):
        return unittest.skipUnless(ready, why)

    def missing(self):
        self.fail(f'not run in CI: {why}')
    return lambda test: type(test.__name__, (unittest.TestCase,), {'test_its_tools_are_here': missing}) if isinstance(test, type) else missing


# The wrapper starts the portal proxy only where this program is; the bus and the document folder come from setUp.
PORTAL = os.access('/usr/bin/xdg-dbus-proxy', os.X_OK)
needs_portal = needs(PORTAL, 'xdg-dbus-proxy is not available here')


def same_launch(args):
    """The proxy socket name carries the wrapper's process id; drop it to compare two launches."""
    return [re.sub(r'proxy-\d+$', 'proxy-PID', a) for a in args]


class WrapperBase(unittest.TestCase):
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
import json, os, sys, time
args = sys.argv[1:]
with open(os.environ['FAKE_LOG'], 'a') as log:
    log.write(json.dumps(args) + '\\n')
if '/.flatpak-info' in args:
    fd = int(args[args.index('/.flatpak-info') - 1])
    with open(os.environ['FAKE_INFO'], 'wb') as info:
        info.write(os.read(fd, 4096))
if '--bind-fd' in args:
    with open(os.environ['FAKE_LOG'] + '.folder', 'w') as log:
        log.write(os.readlink('/proc/self/fd/' + args[args.index('--bind-fd') + 1]))
if '/.flatpak-info' in args:
    with open(os.environ['FAKE_LOG'] + '.proxy', 'w') as log:
        for fd in os.listdir('/proc/self/fd'):
            try:
                log.write(os.readlink('/proc/self/fd/' + fd) + '\\n')
            except OSError:
                pass
if '/etc/glib-2.0/settings/defaults' in args:
    with open(os.environ['FAKE_GTK'], 'wb') as gtk:
        gtk.write(os.read(int(args[args.index('/etc/glib-2.0/settings/defaults') - 1]), 4096))
if 'xdg-dbus-proxy' in ' '.join(args) and os.environ.get('FAKE_PROXY_FAILS'):
    sys.exit(1)
if '--info-fd' in args:
    # The proxy's sandbox reports its process number first: bubblewrap writes it before the program inside starts.
    os.write(int(args[args.index('--info-fd') + 1]), json.dumps({'child-pid': os.getpid()}).encode())
print(json.dumps(args), flush=True)
if '--info-fd' in args:
    time.sleep(10)  # It runs until the wrapper stops it.
""")
        fake.chmod(0o755)
        # Stands in for the desktop's answer about light or dark.
        busctl = self.bin / 'busctl'
        busctl.write_text('#!/bin/sh\ncase "$*" in *" SetPermission "*) exit "${FAKE_NO_STORE:-0}";;\n'
                          '*" Notify "*) [ -z "$FAKE_NO_NOTICE" ] || exit 1; for a in "$@"; do printf "%s\\0" "$a"; done >> "$FAKE_NOTICE"; exit 0;; esac\n'
                          '[ -n "$FAKE_SCHEME" ] || exit 1\necho "v u $FAKE_SCHEME"\n')
        busctl.chmod(0o755)
        # Stands in for the desktop's settings for GTK programs, which may be more than the browser should know.
        dconf = self.bin / 'dconf'
        dconf.write_text('#!/bin/sh\n[ "$*" = "dump /org/gnome/desktop/" ] && printf "%s" "$FAKE_DCONF"\n')
        dconf.chmod(0o755)
        # Stands in for the user's service manager: notes the unit and runs the command.
        scope = self.bin / 'systemd-run'
        # Like the real one, it fills in ${NAME} and $NAME in the command unless told not to.
        scope.write_text("""#!/usr/bin/python3
import os, sys
args = sys.argv[1:]
with open(os.environ['FAKE_SCOPES'], 'a') as log:
    log.write(' '.join(args) + '\\n')
if os.environ.get('FAKE_NO_MANAGER'):
    sys.exit(1)
expand = True
while args and args[0].startswith('-'):
    option = args.pop(0)
    if option == '--':
        break
    if option == '--expand-environment=no':
        expand = False
if expand:
    args = [os.path.expandvars(a) for a in args]
os.execvp(args[0], args)
""")
        scope.chmod(0o755)
        # Stands in for the desktop's message window, so that no test opens a real one.
        kdialog = self.bin / 'kdialog'
        kdialog.write_text('#!/bin/sh\nfor a in "$@"; do printf "%s\\0" "$a"; done >> "$FAKE_WINDOW"\n')
        kdialog.chmod(0o755)
        self.wrapper = Path(os.environ.get('NIZHO_BROWSER_WRAPPER_SOURCE',
            Path(__file__).resolve().parents[1] / 'system' / 'nizho-firefox'))
        # The one thing changed in it is where the folders of all users' sessions are: this test has one of its own
        # there, with a bus nobody listens on. So it reaches nothing of the person's desktop, and neither a real
        # Firefox nor a second copy of these tests is in the way.
        text = self.wrapper.read_text()
        self.runtime = self.root / 'run' / str(os.getuid())
        for app in (APP_ID, APP_ID + '.Private'):
            (self.runtime / 'doc' / 'by-app' / app).mkdir(parents=True)
        self.runtime.chmod(0o700)
        self.bus = self.runtime / 'bus'
        with socket.socket(socket.AF_UNIX) as bus:
            bus.bind(str(self.bus))
        self.wrapper = self.root / 'nizho-firefox'
        self.wrapper.write_text(text.replace('/run/user/', f'{self.root}/run/'))
        self.folder = self.runtime / 'nizho-firefox'
        # As if the person was told before that a part of the desktop does not answer: that is up to this computer.
        self.told = self.runtime / 'nizho-firefox.told'
        self.told.touch()
        self.env = dict(HOME=str(self.home), WAYLAND_DISPLAY='wayland-0', XDG_RUNTIME_DIR=str(self.runtime),
                        DBUS_SESSION_BUS_ADDRESS=f'unix:path={self.bus}',
                        PATH=str(self.bin) + ':/usr/bin:/bin', NIZHO_TEST_SECRET='synthetic-secret',
                        FAKE_LOG=str(self.root / 'calls.jsonl'), FAKE_SCOPES=str(self.root / 'scopes'), FAKE_INFO=str(self.root / 'flatpak-info'),
                        FAKE_WINDOW=str(self.root / 'window'), FAKE_GTK=str(self.root / 'gtk-settings'),
                        FAKE_NOTICE=str(self.root / 'notice'), LC_ALL='C.UTF-8')

    CANT = 'Firefox can’t open because '
    # Firefox's icon and entry in the dock, not those of the program that draws the window.
    LOOK = ['--desktopfile', 'org.mozilla.firefox', '--icon', 'firefox', '--title', 'Firefox', '--sorry']

    def window(self):
        path = self.root / 'window'
        return path.read_text().split('\0')[:-1] if path.exists() else []

    def run_wrapper(self, *args, stderr=subprocess.PIPE, timeout=60):
        return subprocess.run(['bash', str(self.wrapper), *args], env=self.env,
                              stdout=subprocess.PIPE, stderr=stderr, text=True, timeout=timeout)

    def cannot(self, why):
        """This machine can't run the test. In CI that is a failure."""
        (self.fail if os.environ.get('CI') else self.skipTest)(why)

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
        return [(src, dst) for src, dst in self.pairs(args, '--bind') if dst not in (str(self.bus), f'{self.runtime}/doc')]

    def calls(self):
        """Every bubblewrap call the wrapper made: the proxy's first (if any), then the browser's."""
        return [json.loads(line) for line in (self.root / 'calls.jsonl').read_text().splitlines()]


class WrapperTests(WrapperBase):
    def test_environment_is_allowlisted_and_capabilities_are_dropped(self):
        result = self.run_wrapper('https://example.invalid/')
        self.assertEqual(result.returncode, 0, result.stderr)
        args = json.loads(result.stdout)
        self.assertIn('--clearenv', args)
        self.assertEqual(args[args.index('--cap-drop') + 1], 'ALL')
        names = {args[i + 1] for i, value in enumerate(args) if value == '--setenv'}
        expected = {'PATH', 'HOME', 'LANG', 'LC_ALL', 'XDG_RUNTIME_DIR',
                    'WAYLAND_DISPLAY', 'MOZ_ENABLE_WAYLAND', 'MOZ_LEGACY_HOME', 'PULSE_SERVER', 'GSETTINGS_BACKEND'}
        if PORTAL:
            expected |= {'DBUS_SESSION_BUS_ADDRESS', 'GIO_USE_PORTALS'}
        self.assertEqual(names, expected)
        self.assertNotIn('synthetic-secret', args)
        self.assertIn('--new-session', args)

    def test_audio_sockets_and_server_are_explicit_without_exposing_runtime_directory(self):
        self.env['PULSE_SERVER'] = 'tcp:untrusted.invalid'
        args = json.loads(self.run_wrapper().stdout)
        runtime = self.runtime
        binds = [(args[i + 1], args[i + 2]) for i, arg in enumerate(args) if arg == '--bind-try']
        self.assertIn((f'{runtime}/pulse/native',) * 2, binds)
        # With PipeWire's own socket a program can open every camera without anyone being asked.
        self.assertNotIn('pipewire', '\n'.join(args))
        self.assertNotIn((str(runtime), str(runtime)), binds)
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

    def test_no_variable_can_point_it_at_another_folder_of_sockets(self):
        # The folder of the user's session is fixed in it. One named by a variable could hold a bus and documents
        # that somebody else chose, and the browser would get them.
        text = Path(os.environ.get('NIZHO_BROWSER_WRAPPER_SOURCE', REPO / 'system' / 'nizho-firefox')).read_text()
        for line in ('HOST_BUS="/run/user/${UID}/bus"', 'PROXY_DIR="/run/user/${UID}/nizho-firefox"',
                     'DOC_DIR="/run/user/${UID}/doc/by-app"', 'FLATPAK_DIR="/run/user/${UID}/.flatpak"'):
            self.assertEqual(text.count(f'\n{line}\n'), 1, line)
            self.assertEqual(len(re.findall(rf'(?m)^\s*(?:local |export )?{line.split("=")[0]}=', text)), 1, line)
        usual = self.run_wrapper()
        self.assertEqual(usual.returncode, 0, usual.stderr)
        other = self.root / 'other'
        shutil.copytree(self.runtime / 'doc', other / 'doc')
        with socket.socket(socket.AF_UNIX) as bus:
            bus.bind(str(other / 'bus'))
        self.env.update(XDG_RUNTIME_DIR=str(other), DBUS_SESSION_BUS_ADDRESS=f'unix:path={other}/bus',
                        HOST_BUS=f'{other}/bus', PROXY_DIR=str(other), DOC_DIR=f'{other}/doc/by-app', FLATPAK_DIR=str(other))
        result = self.run_wrapper()
        self.assertEqual(same_launch(json.loads(result.stdout)), same_launch(json.loads(usual.stdout)))
        self.assertNotIn(str(other), json.dumps(self.calls()))
        self.assertEqual(sorted(p.name for p in other.iterdir()), ['bus', 'doc'])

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

    def opened(self, *args, cwd=None):
        """What the browser is given for these arguments."""
        result = subprocess.run(['bash', str(self.wrapper), *args], env=self.env, capture_output=True, text=True, timeout=60, cwd=cwd)
        self.assertEqual((result.returncode, self.window()), (0, []), result.stderr)
        call = json.loads(result.stdout)
        return call[call.index('/usr/bin/firefox-unwrapped') + 1:]

    def test_a_file_the_browser_can_not_see_is_explained_and_not_called_missing(self):
        # A double click on a page in Documents: the sandbox has no Documents, and Firefox said "File not found".
        (self.home / 'Documents').mkdir()
        (self.home / 'Downloads').mkdir()
        page = self.home / 'Documents' / 'a <b>&\u202e #1%20.html'
        page.write_text('x')
        (self.home / 'Downloads' / 'link.html').symlink_to(page)
        reason = 'it isn’t in your Downloads folder.'
        name = 'a &lt;b&gt;&amp;? #1%20.html'
        for arg in (page.as_uri(), 'file://localhost' + page.as_uri()[7:], str(page), (self.home / 'Downloads/link.html').as_uri(),
                    str(self.home / 'Downloads/../Documents' / page.name)):
            for before in ([], ['--new-window'], ['--private-window'], ['--private-session'], ['-P', 'work']):
                for file in ('window', 'calls.jsonl'):
                    (self.root / file).unlink(missing_ok=True)
                result = self.run_wrapper(*before, arg)
                self.assertEqual((result.returncode, result.stdout), (1, ''), (before, arg))
                self.assertEqual(result.stderr, 'Firefox can’t open a file because ' + reason + '\n', 'the log names no file')
                *look, text = self.window()
                self.assertEqual(look, self.LOOK)
                shown = 'link.html' if 'link.html' in arg else name
                self.assertEqual(text, f'<b>Firefox can’t open “{shown}” because {reason}</b><br><br>Of your files, Firefox sees only that folder '
                                       'and the files you pick in its own file dialog.<br><br>To open this one: copy it to Downloads. '
                                       'Or open Firefox, press Ctrl+O and pick it.')
        self.assertFalse((self.root / 'calls.jsonl').exists())
        # The shell for tests, and a script, are not asked to click.
        (self.root / 'window').unlink()
        self.assertEqual(self.run_wrapper('--shell', '-c', str(page)).returncode, 0)
        self.assertEqual(self.run_wrapper('--headless', '--new-tab', str(page)).returncode, 1)
        self.assertEqual(self.window(), [])

    def test_a_file_in_downloads_is_opened_by_the_name_the_browser_knows(self):
        downloads = self.home / 'Downloads'
        (downloads / 'sub').mkdir(parents=True)
        page = downloads / 'sub' / 'a b%20#1.html'
        page.write_text('x')
        self.assertEqual(self.opened(page.as_uri() + '#part'), [page.as_uri() + '#part'])
        self.assertEqual(self.opened(str(page)), [str(page)])
        # From a terminal in that folder; the browser starts in the home folder.
        self.assertEqual(self.opened(page.name, cwd=page.parent), [str(page)])
        # The home folder by its other name, as in the image, where /home is a link.
        other = self.root / 'other'
        other.symlink_to(self.home)
        self.assertEqual(self.opened((other / 'Downloads/sub' / page.name).as_uri()), [str(page)])

    def test_a_file_in_the_folder_downloads_leads_to_is_opened_through_downloads(self):
        folder = self.home / 'Files' / 'dl'
        folder.mkdir(parents=True)
        (folder / 'x.html').write_text('x')
        (self.home / 'Downloads').symlink_to(folder)
        self.assertEqual(self.opened((folder / 'x.html').as_uri()), [str(self.home / 'Downloads/x.html')])

    def test_addresses_options_and_files_that_are_not_there_are_left_alone(self):
        (self.home / 'example.org').mkdir()
        (self.home / 'work').write_text('x')
        gone = (self.home / 'gone.html').as_uri()
        for args in (['https://example.org/a%20b?x=file:///etc/passwd#y'], ['example.org'], ['mailto:a@example.org'], [gone],
                     ['-P', 'work'], ['--headless', '--screenshot', str(self.home / 'work'), 'about:blank'], ['file:///usr/share/doc'],
                     ['file:///%00'], ['file:///'], ['file:///a\\x41%'], ['--ProfileManager'], []):
            self.assertEqual(self.opened(*args, cwd=self.home), args)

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
        self.assertNotIn('/etc/passwd', args)
        self.assertEqual(args[-1], '/usr/bin/firefox-unwrapped')

    def test_private_session_differs_from_the_saved_one_only_by_the_profile_and_cache(self):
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

    def test_a_cache_folder_that_is_a_link_is_refused(self):
        (self.home / '.cache').mkdir()
        (self.home / CACHE).symlink_to(self.home, target_is_directory=True)
        result = self.run_wrapper()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('not a link', result.stderr)
        self.assertEqual(result.stdout, '')

    def look(self, scheme=None, saved=None):
        self.env['FAKE_SCHEME'] = scheme or ''
        if saved:
            (self.home / '.config').mkdir(exist_ok=True)
            (self.home / '.config' / 'nizho-look').write_text(saved + '\n')
        args = json.loads(self.run_wrapper().stdout)
        return args[args.index('GTK_THEME') + 1] if 'GTK_THEME' in args else None

    def gtk_settings(self, dump, *args):
        """What the browser's GTK gets to read, by group, when the desktop's settings are `dump`."""
        self.env['FAKE_DCONF'] = dump
        launch = json.loads(self.run_wrapper(*args).stdout)
        self.assertEqual(launch[launch.index('GSETTINGS_BACKEND') + 1], 'keyfile')
        found = configparser.RawConfigParser()
        found.read(self.root / 'gtk-settings')
        self.assertEqual(found.sections(), ['org/gnome/desktop/wm/preferences', 'org/gnome/desktop/interface'])
        self.assertEqual(list(found[found.sections()[0]]), ['button-layout'])
        return found[found.sections()[0]]['button-layout'], dict(found[found.sections()[1]])

    def test_window_buttons_font_pointer_and_animations_follow_the_desktop(self):
        look = {'font-name': "'Inter  10'", 'cursor-theme': "'NizhoCursor'", 'cursor-size': '24', 'enable-animations': 'false'}
        dump = ("[input-sources]\nsources=[('xkb', 'us')]\nxkb-options=@as []\n\n[interface]\n" + '\n'.join('='.join(i) for i in look.items())
                + "\nxkb=@as []\ngtk-theme='Other'\n\n[wm/preferences]\nbutton-layout='%s'\ntheme='Other'\n\n[wm/other]\nbutton-layout='close:'\n")
        for layout in ('icon:minimize,maximize,close', 'close,minimize,maximize:icon', 'close:', ':'):
            for args in ((), ('--private-session',), ('--shell', '-c', 'true')):
                # Only the wanted values, whatever else the desktop keeps there.
                self.assertEqual(self.gtk_settings(dump % layout, *args), (f"'{layout}'", look))

    def test_a_strange_setting_does_not_reach_the_browser(self):
        usual = "':minimize,maximize,close'"
        self.assertEqual(self.gtk_settings(''), (usual, {}))  # nothing set, or no dconf
        for layout in ("'close'", "'close:evil'", "'minimize,,close:'", "'close:minimize:maximize'", "'close:' ", '"close:"', "'CLOSE:'", 'close:', "@s ''"):
            self.assertEqual(self.gtk_settings(f'[wm/preferences]\nbutton-layout={layout}\n')[0], usual, layout)
        for line in ("font-name='Inter'", "font-name='In\\'ter 10'", "font-name='Inter 1000'", "cursor-theme='../../x'", "cursor-theme=''",
                     'cursor-size=-1', 'cursor-size=9999', 'enable-animations=maybe'):
            self.assertEqual(self.gtk_settings(f'[interface]\n{line}\n'), (usual, {}), line)

    def test_dark_follows_the_desktop_and_then_the_saved_look(self):
        self.assertIsNone(self.look())
        self.assertEqual(self.look('1'), 'Adwaita:dark')
        self.assertIsNone(self.look('2'))
        self.assertEqual(self.look(saved='dark'), 'Adwaita:dark')
        self.assertIsNone(self.look('2', saved='dark'), "the desktop's answer wins")
        self.assertIsNone(self.look(saved='light'))

    def test_the_only_devices_are_one_render_node_and_the_unopenable_display_node(self):
        for mode in [(), ('--private-session',)]:
            args = json.loads(self.run_wrapper(*mode).stdout)
            devices = self.pairs(args, '--dev-bind')
            self.assertLessEqual(len(devices), 1)
            for src, dst in devices:
                self.assertEqual(src, dst)
                self.assertRegex(src, r'^/dev/dri/renderD\d+$')
            for src, dst in self.pairs(args, '--ro-bind-try'):
                self.assertFalse(src.startswith('/dev/') and not re.match(r'/dev/dri/card\d+$', src), src)
                if src.startswith('/sys/'):
                    self.assertIn(os.path.basename(src), ['uevent', 'vendor', 'device', 'subsystem_vendor',
                                                          'subsystem_device', 'revision', 'class'])
            self.assertNotIn('/sys', [src for flag in ['--bind', '--ro-bind'] for src, _ in self.pairs(args, flag)])

    def test_the_graphics_card_has_the_name_of_its_driver(self):
        # Intel's video driver crashes in Firefox when this link is missing. Needs a card, so CI skips it.
        args = json.loads(self.run_wrapper().stdout)
        devices = self.pairs(args, '--dev-bind')
        if not devices:
            self.skipTest('no graphics card to pass in')
        dev = os.path.realpath('/sys/class/drm/%s/device' % os.path.basename(devices[0][0]))
        self.assertIn((os.readlink(dev + '/driver'), dev + '/driver'), self.pairs(args, '--symlink'))

    def test_the_card_part_of_the_wrapper_adds_the_driver_link(self):
        # The same without a card: the line itself has to be there, after the bus link.
        text = (REPO / 'system/nizho-firefox').read_text()
        self.assertLess(text.index('"$dev/subsystem")'), text.index('--symlink "$f" "$dev/driver"'))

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

    def test_a_bad_profile_or_cache_folder_is_explained_in_a_window(self):
        def bad(path, kind):
            self.home = Path(tempfile.mkdtemp(prefix='home-', dir=self.root))
            self.env['HOME'] = str(self.home)
            path = self.home / path
            path.parent.mkdir(parents=True)
            if kind == 'link':
                path.symlink_to(self.root)
            elif kind == 'file':
                path.write_text('x')
            elif kind == 'way':
                path.parent.rmdir()
                (self.root / 'else').mkdir(exist_ok=True)
                path.parent.symlink_to(self.root / 'else')
            elif kind == 'made':
                path.parent.chmod(0o500)
            else:
                path.mkdir()
        fake = self.bin / 'stat'
        for path, name, loss in [(PROFILE, 'profile', 'bookmarks'), (CACHE, 'cache', 'copies of pages')]:
            for kind, why in [('link', f'its {name} folder must be a real folder, not a link.'), ('file', f'its {name} folder is a file, not a folder.'),
                              ('way', f'its {name} folder is outside its expected place.'), ('made', f'its {name} folder couldn’t be made.'),
                              ('user', f'its {name} folder belongs to another user.')]:
                if kind == 'user':
                    fake.write_text(f'#!/bin/sh\ncase "$*" in *{path}) echo 4294967294;; *) exec /usr/bin/stat "$@";; esac\n')
                    fake.chmod(0o755)
                bad(path, kind)
                (self.root / 'window').unlink(missing_ok=True)
                result = self.run_wrapper()
                self.assertEqual((result.returncode, result.stdout), (1, ''), result.stderr)
                self.assertRegex(result.stderr.splitlines()[0], rf'^nizho-firefox: the {name} folder was not used \([a-z ]+\)$')
                self.assertEqual(result.stderr.splitlines()[1:], [self.CANT + why])
                self.assertNotIn(str(self.home), result.stderr, 'the log names a folder')
                *look, text = self.window()
                self.assertEqual(look, self.LOOK)
                self.assertTrue(text.startswith(f'<b>{self.CANT}{why}</b><br><br>The folder is ~/{path}.'), text)
                if kind != 'made':
                    self.assertIn(loss, text)
                self.assertEqual('To keep what is in it: ' in text, name == 'profile' and kind in ('link', 'user'))
                (self.root / 'window').unlink()
                self.assertEqual(self.run_wrapper('--headless').returncode, 1)
                self.assertEqual(self.window(), [])
                if kind == 'made':
                    (self.home / path).parent.chmod(0o700)
            fake.unlink()

    def test_private_session_ignores_a_bad_profile_folder(self):
        (self.home / '.local/share/nizho').mkdir(parents=True)
        (self.home / PROFILE).symlink_to(self.root, target_is_directory=True)
        self.assertEqual(self.run_wrapper('--private-session').returncode, 0)

    def test_host_dbus_and_network_rules_are_unchanged(self):
        self.plain_home()
        runtime = self.runtime
        for mode in [(), ('--private-session',)]:
            args = json.loads(self.run_wrapper(*mode).stdout)
            # No host bus socket is ever a bind source; the browser's bus is the proxy's socket.
            joined = '\n'.join(args)
            self.assertNotIn('/run/dbus', joined)
            self.assertNotIn('/var/run', joined)
            self.assertNotIn('/.flatpak-info', joined)
            for flag in ['--bind', '--bind-try', '--ro-bind', '--ro-bind-try']:
                self.assertNotIn(str(self.bus), [src for src, _ in self.pairs(args, flag)])
            expected = [f'{runtime}/wayland-0', f'{runtime}/pulse/native']
            self.assertEqual(sorted(dst for _, dst in self.pairs(args, '--bind-try')), sorted(expected))
            # The network namespace was shared before and still is; the other namespaces stay.
            unshare = sorted(a for a in args if a.startswith('--unshare') or a == '--share-net')
            self.assertEqual(unshare, ['--unshare-ipc', '--unshare-pid', '--unshare-uts'])
            self.assertIn('--die-with-parent', args)
            # /etc is still the same allowlist.
            etc = sorted(dst for _, dst in self.pairs(args, '--ro-bind-try') if not dst.startswith(('/sys/', '/dev/dri/')))
            self.assertEqual(etc, sorted('/etc/' + n for n in [
                'resolv.conf', 'hosts', 'nsswitch.conf', 'ssl', 'pki', 'fonts', 'localtime',
                'ld.so.cache', 'ld.so.conf.d', 'alternatives']))
            self.assertEqual(self.pairs(args, '--ro-bind'),
                             [(d, d) for d in ['/usr', '/lib', '/lib64', '/bin', '/sbin']])

    @needs_portal
    def test_a_second_start_waits_for_the_first_to_be_reachable(self):
        lock = self.folder / 'start.lock'
        self.run_wrapper()  # makes the folder and the lock file
        self.assertTrue(lock.is_file())
        with open(lock, 'w') as held:
            fcntl.flock(held, fcntl.LOCK_EX)  # a Firefox that is still starting
            second = subprocess.Popen(['bash', str(self.wrapper)], env=self.env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            with self.assertRaises(subprocess.TimeoutExpired):
                second.wait(timeout=1.5)
            # A private session never joins another, so it has nothing to wait for.
            self.assertEqual(self.run_wrapper('--private-session').returncode, 0)
        out, _ = second.communicate(timeout=60)
        self.assertEqual(second.returncode, 0)
        self.assertIn('--clearenv', json.loads(out))

    @needs_portal
    def test_the_browser_gets_only_the_filtered_socket_and_the_document_folder(self):
        self.plain_home()
        args = json.loads(self.run_wrapper().stdout)
        runtime = self.runtime
        socks = [src for src, dst in self.pairs(args, '--bind') if dst == str(self.bus)]
        self.assertEqual(len(socks), 1)
        self.assertRegex(socks[0], rf'^{self.folder}/proxy-\d+$')
        self.assertEqual(args[args.index('DBUS_SESSION_BUS_ADDRESS') + 1], f'unix:path={self.bus}')
        self.assertIn((f'{runtime}/doc/by-app/{APP_ID}', f'{runtime}/doc'), self.pairs(args, '--bind'))
        # The identity file belongs to the proxy alone.
        self.assertNotIn('/.flatpak-info', args)
        # Links go to the desktop: the lists of apps lose their link types, and nothing else is handed over.
        lists = [dst for _, dst in self.pairs(args, '--ro-bind-data')]
        self.assertLessEqual(set(lists), {'/usr/share/applications/mimeinfo.cache', '/usr/share/applications/mimeapps.list',
                                          '/etc/glib-2.0/settings/defaults'})
        self.assertEqual(args[args.index('GIO_USE_PORTALS') + 1], '1')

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
        self.assertEqual(rest[2], f'unix:path={self.bus}')
        self.assertRegex(rest[3], rf'^{self.folder}/proxy-\d+$')
        rules = rest[4:]
        self.assertEqual(sorted(rules), sorted(PROXY_RULES + [OPEN_LINKS] + OWN_NAMES))

    @needs_portal
    def test_remembered_answers_are_forgotten_at_start_and_close_unless_another_firefox_runs(self):
        self.plain_home()
        log = self.root / 'busctl.log'
        (self.bin / 'busctl').write_text(f'#!/bin/sh\necho "$*" >> {log}\ncase "$*" in *" List s screencast") '
                                         'echo \'as 3 "share-1" "share_2" "../x y"\';; *) exit 1;; esac\n')
        for extra in ((), ('--private-session',)):
            log.write_text('')
            self.run_wrapper(*extra)
            told = log.read_text()
            for app in (APP_ID, APP_ID + '.Private'):
                self.assertEqual(told.count(f'DeletePermission sss devices camera {app}\n'), 2)
                self.assertEqual(told.count(f'DeletePermission sss screencast share-1 {app}\n'), 2)
                self.assertEqual(told.count(f'DeletePermission sss screencast share_2 {app}\n'), 2)
            self.assertNotIn('../x', told)
        log.write_text('')
        other = self.folder / f'proxy-{os.getpid()}'  # this test's own process stands in for a running Firefox
        with socket.socket(socket.AF_UNIX) as sock:
            sock.bind(str(other))
            self.addCleanup(other.unlink, missing_ok=True)
            self.run_wrapper()
            self.assertNotIn('DeletePermission', log.read_text())
            # A "no" cannot cut off a call: this browser's own is forgotten, and nothing else.
            (self.bin / 'busctl').write_text(f'#!/bin/sh\necho "$*" >> {log}\ncase "$*" in *" GetPermission "*) '
                                             'echo \'as 1 "no"\';; *) exit 1;; esac\n')
            log.write_text('')
            self.run_wrapper()
        told = [line.split('PermissionStore ')[-1] for line in log.read_text().splitlines() if 'DeletePermission' in line]
        self.assertEqual(told, [f'DeletePermission sss devices camera {APP_ID}'] * 2)

    @needs_portal
    def test_the_desktop_is_told_to_ask_about_terminal_links_or_no_link_leaves(self):
        self.plain_home()
        log = self.root / 'busctl.log'
        (self.bin / 'busctl').write_text(f'#!/bin/sh\necho "$*" >> {log}\ncase "$*" in *" SetPermission "*) exit "$FAKE_NO_STORE";; esac\nexit 1\n')
        types = runpy.run_path(str(REPO / 'system' / 'nizho-link-types'))['TYPES']
        for extra, app in (((), APP_ID), (('--private-session',), APP_ID + '.Private')):
            log.write_text('')
            self.env['FAKE_NO_STORE'] = '0'
            self.run_wrapper(*extra)
            told = [line.split('PermissionStore ')[-1] for line in log.read_text().splitlines() if 'SetPermission' in line]
            self.assertEqual(told, [f'SetPermission sbssas desktop-used-apps true x-scheme-handler/{name} {app} 3  0 2147483647' for name in types])
            self.assertIn(OPEN_LINKS, self.calls()[-2])
            self.env['FAKE_NO_STORE'] = '1'
            result = self.run_wrapper(*extra)
            self.assertIn('links to other apps are off', result.stderr)
            self.assertNotIn(OPEN_LINKS, self.calls()[-2])
            self.assertIn('--filter', self.calls()[-2])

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
        runtime = self.runtime
        self.assertIn((f'{runtime}/doc/by-app/{APP_ID}.Private', f'{runtime}/doc'), self.pairs(args, '--bind'))

    def test_the_proxy_rules_in_the_script_are_exactly_the_known_list(self):
        text = self.wrapper.read_text()
        block = text[text.index('local rules=(') + len('local rules=('):]
        block = block[:block.index('\n    )\n')]
        lines = [line.strip().strip("'") for line in block.splitlines() if line.strip() and not line.strip().startswith('#')]
        self.assertEqual(lines, PROXY_RULES)
        self.assertEqual(re.findall(r"rules\+=\('(--call=\S+)'\)", text), [OPEN_LINKS])
        self.assertNotIn('--see', text)
        self.assertNotIn('--talk', text)
        self.assertEqual(re.findall(r"'(--own=[^']+)'", text), OWN_NAMES)
        self.assertEqual(text.count('--own='), len(OWN_NAMES))
        # As a media player its titles would be on the lock screen, before the password, so that stays off by default.
        self.assertRegex((REPO / 'Containerfile').read_text(),
                         r"(?m)^RUN printf '\\n\[Greeter\]\[LnF\]\[General\]\\nshowMediaControls=false\\n' >> /etc/xdg/kscreenlockerrc$")

    @needs_portal
    def test_without_a_working_proxy_the_browser_starts_with_no_bus(self):
        self.plain_home()
        self.env['FAKE_PROXY_FAILS'] = '1'
        result = self.run_wrapper('https://example.invalid/')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('using the browser file dialog', result.stderr)
        args = json.loads(result.stdout)
        self.assertNotIn('DBUS_SESSION_BUS_ADDRESS', args)
        self.assertNotIn(str(self.bus), args)
        self.assertEqual(args[-2:], ['/usr/bin/firefox-unwrapped', 'https://example.invalid/'])
        self.assertEqual([dst for _, dst in self.pairs(args, '--bind-try')],
                         [f'{self.runtime}/{n}' for n in ['wayland-0', 'pulse/native']])
        self.assertEqual(list(self.folder.glob('proxy-*')), [])

    def slow_desktop(self, documents=0, store=0, proxy=0, limit=None):
        """A desktop whose services need these seconds for their first answer. The document folder is there only after it."""
        text = self.wrapper.read_text()
        if limit:
            self.assertEqual(text.count('PATIENCE=20\n'), 1)
            self.wrapper.write_text(text.replace('PATIENCE=20\n', f'PATIENCE={limit}\n'))
        shutil.rmtree(self.runtime / 'doc')
        first = f'if mkdir "{self.root}/up-$1" 2>/dev/null; then sleep "$2"; fi'
        (self.bin / 'busctl').write_text(f'''#!/bin/sh
first() {{ {first}; }}
case "$*" in
    *GetMountPoint*) first documents {documents}; mkdir -p "{self.runtime}/doc/by-app/{APP_ID}";;
    *PermissionStore*) first store {store};;
    *) exit 1;;
esac
''')
        bwrap = self.bin / 'bwrap'
        bwrap.write_text(bwrap.read_text().replace("print(json.dumps(args), flush=True)\n",
            f"if '--info-fd' in args: time.sleep({proxy})\nprint(json.dumps(args), flush=True)\n"))
        self.told.unlink(missing_ok=True)

    NO_DESKTOP = 'Some parts of the desktop didn’t answer, so Firefox opens without them.'
    NO_LINKS = 'A part of the desktop didn’t answer, so Firefox opens without links to other apps.'

    @needs_portal
    def test_a_desktop_that_is_still_starting_is_waited_for(self):
        for slow in ['documents', 'store', 'proxy']:
            with self.subTest(slow=slow):
                self.setUp()
                self.slow_desktop(**{slow: 6})
                (self.root / 'calls.jsonl').unlink(missing_ok=True)
                began = time.monotonic()
                result = self.run_wrapper(timeout=60)
                self.assertEqual((result.returncode, result.stderr), (0, ''))
                self.assertLess(time.monotonic() - began, 16, 'it waited longer than the service needed')
                self.assertIn(OPEN_LINKS, self.calls()[0])
                self.assertIn('GIO_USE_PORTALS', self.calls()[-1])
                self.assertEqual((self.window(), self.told.exists()), ([], False))

    @needs_portal
    def test_a_desktop_that_does_not_answer_is_named_once_and_firefox_opens(self):
        for slow, head, loss, log in [('documents', self.NO_DESKTOP, 'camera, screen sharing and links', 'the document portal folder is missing'),
                                      ('proxy', self.NO_DESKTOP, 'camera, screen sharing and links', 'the portal proxy did not start'),
                                      ('store', self.NO_LINKS, 'email link', 'links to other apps are off')]:
            with self.subTest(slow=slow):
                self.setUp()
                self.slow_desktop(**{slow: 60}, limit=6)
                began = time.monotonic()
                result = self.run_wrapper('https://example.invalid/', timeout=60)
                self.assertLess(time.monotonic() - began, 16)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(log, result.stderr)
                self.assertEqual(self.calls()[-1][-2:], ['/usr/bin/firefox-unwrapped', 'https://example.invalid/'])
                *look, text = self.window()
                self.assertEqual(look, self.LOOK)
                self.assertTrue(text.startswith(f'<b>{head}</b><br><br>'), text)
                self.assertIn(loss, text)
                self.assertTrue(text.endswith('<br><br>Firefox opens when you press OK.'), text)

    @needs_portal
    def test_the_window_about_the_desktop_comes_once_and_never_for_a_script(self):
        self.slow_desktop()
        self.env['FAKE_PROXY_FAILS'] = '1'
        for args in [('--headless',), ('--version',), ('--shell', '-c', 'true')]:
            self.assertEqual(self.run_wrapper(*args).returncode, 0)
            self.assertEqual((self.window(), self.told.exists()), ([], False), args)
        for _ in range(2):
            result = self.run_wrapper()
            self.assertEqual(result.returncode, 0)
            self.assertIn('the portal proxy did not start', result.stderr)
        self.assertEqual(len(self.window()), len(self.LOOK) + 1)
        # A script gets no longer waiting time either.
        del self.env['FAKE_PROXY_FAILS']
        shutil.rmtree(self.root / 'up-documents')
        shutil.rmtree(self.runtime / 'doc')
        busctl = self.bin / 'busctl'
        busctl.write_text(busctl.read_text().replace('first documents 0', 'first documents 60'))
        began = time.monotonic()
        self.assertEqual(self.run_wrapper('--headless', timeout=60).returncode, 0)
        self.assertLess(time.monotonic() - began, 16)

    def test_the_browser_runs_in_a_scope_that_kwin_takes_for_a_sandbox(self):
        # KWin looks for a unit named app-flatpak-* directly in app.slice.
        for extra, app in (((), APP_ID), (('--private-session',), APP_ID + '.Private')):
            (self.root / 'scopes').write_text('')
            self.assertEqual(self.run_wrapper(*extra).returncode, 0)
            check, browser = (self.root / 'scopes').read_text().splitlines()
            for line in (check, browser):
                self.assertTrue(line.startswith('--user --scope --quiet --collect --slice=app.slice '), line)
            self.assertRegex(check, rf' --unit=app-flatpak-{re.escape(app)}\.Check-\d+ true$')
            self.assertRegex(browser, rf' --unit=app-flatpak-{re.escape(app)}-\d+ -- bwrap ')

    def test_a_link_with_environment_names_reaches_the_browser_unchanged(self):
        # systemd-run would put this environment's values into the link, and the website would get them.
        url = 'https://example.invalid/?q=${HOME}&r=$HOME&s=${NIZHO_TEST_SECRET}'
        for extra in ((), ('--private-session',)):
            args = json.loads(self.run_wrapper(*extra, url).stdout)
            self.assertEqual(args[-1], url)
            self.assertNotIn('synthetic-secret', ' '.join(args))
        for line in (self.root / 'scopes').read_text().splitlines():
            self.assertIn(' --expand-environment=no ', line)

    def test_without_a_user_manager_the_browser_still_starts_and_says_so(self):
        self.env['FAKE_NO_MANAGER'] = '1'
        result = self.run_wrapper()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('no systemd user scope', result.stderr)
        self.assertEqual(len((self.root / 'scopes').read_text().splitlines()), 1, 'only the check was tried')
        self.assertIn('/usr/bin/firefox-unwrapped', self.calls()[-1])

    @needs(shutil.which('bwrap'), 'bubblewrap is not installed')
    def test_real_bubblewrap_shows_the_profile_and_downloads_and_nothing_else(self):
        # Skip where bubblewrap cannot build this kind of sandbox at all (no
        # unprivileged namespaces, or a system without these folders).
        probe = ['bwrap', '--unshare-pid', '--proc', '/proc', '--dev', '/dev']
        for folder in ['/usr', '/lib', '/lib64', '/bin', '/sbin']:
            probe += ['--ro-bind', folder, folder]
        if subprocess.run(probe + ['/bin/true'], capture_output=True).returncode:
            self.cannot('bubblewrap cannot build a sandbox on this machine')
        self.plain_home()
        (self.home / 'secret.txt').write_text('secret')
        (self.bin / 'bwrap').unlink()  # the real one; the desktop's tools stay stand-ins
        probe = 'cd "$HOME" && ls -A && echo kept > .mozilla/kept && test ! -e /.flatpak-info && test ! -e /etc/passwd'
        result = subprocess.run(['bash', str(self.wrapper), '--shell', '-c', probe], env=self.env,
                                capture_output=True, text=True, timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(sorted(result.stdout.split()), ['.cache', '.mozilla', 'Downloads'])
        self.assertEqual((self.home / PROFILE / 'kept').read_text(), 'kept\n')
        if PORTAL and os.path.isfile('/usr/share/applications/mimeinfo.cache'):
            lists = ('cd /usr/share/applications; cat mimeinfo.cache | grep -c "^x-scheme-handler/"; '
                     'grep -c "^text/plain=" mimeinfo.cache; true')
            result = subprocess.run(['bash', str(self.wrapper), '--shell', '-c', lists], env=self.env,
                                    capture_output=True, text=True, timeout=60)
            self.assertEqual(result.stdout.split(), ['0', '1'], result.stderr)
        display = 'for n in /dev/dri/card*; do [ -e "$n" ] || continue; (exec 3<"$n") 2>/dev/null && echo "opened $n"; done; true'
        result = subprocess.run(['bash', str(self.wrapper), '--shell', '-c', display], env=self.env,
                                capture_output=True, text=True, timeout=60)
        self.assertEqual((result.returncode, result.stdout), (0, ''), result.stderr)
        result = subprocess.run(['bash', str(self.wrapper), '--private-session', '--shell', '-c',
                                 'cd "$HOME" && ls -A && mkdir .mozilla && echo gone > .mozilla/gone'],
                                env=self.env, capture_output=True, text=True, timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.split(), ['Downloads'])
        self.assertFalse((self.home / PROFILE / 'gone').exists())
        self.assertFalse((self.home / '.mozilla').exists())


FAKE_PORTAL = """
import sys
from gi.repository import Gio, GLib
X = '<node><interface name="%s">%s</interface></node>'
CALLS = {'org.freedesktop.portal.FileChooser': ['OpenFile'], 'org.freedesktop.portal.Camera': ['AccessCamera', 'OpenPipeWireRemote'],
         'org.freedesktop.portal.ScreenCast': ['CreateSession', 'SelectSources', 'Start'], 'org.freedesktop.portal.Settings': ['ReadOne'],
         'org.freedesktop.portal.OpenURI': ['OpenURI', 'SchemeSupported', 'OpenFile', 'OpenDirectory'], 'org.freedesktop.portal.RemoteDesktop': ['CreateSession'],
         'org.freedesktop.portal.Screenshot': ['Screenshot'], 'org.freedesktop.portal.Notification': ['AddNotification']}
def answer(conn, sender, path, iface, method, args, call): call.return_value(GLib.Variant('(s)', ('reached',)))
def value(conn, sender, path, iface, name): return GLib.Variant('u', 5)
def add(conn, path, iface, methods):
    body = ''.join('<method name="%s"><arg type="s" direction="out"/></method>' % m for m in methods) + '<property name="version" type="u" access="read"/>'
    conn.register_object(path, Gio.DBusNodeInfo.new_for_xml(X % (iface, body)).interfaces[0], answer, value, None)
def got(conn, name):
    desk = '/org/freedesktop/portal/desktop'
    for iface, methods in CALLS.items(): add(conn, desk, iface, methods)
    add(conn, desk + '/session/a/b', 'org.freedesktop.portal.Session', ['Close']); add(conn, desk + '/request/a/b', 'org.freedesktop.portal.Request', ['Close'])
Gio.bus_own_name(Gio.BusType.SESSION, sys.argv[1], 0, got, lambda c, n: print('ready', flush=True), None)
GLib.MainLoop().run()
"""


FAKE_PLAYER = """
import sys
from gi.repository import Gio, GLib
X = '<node><interface name="org.mpris.MediaPlayer2.Player"><method name="Next"/></interface></node>'
def answer(conn, sender, path, iface, method, args, call): call.return_value(None)
def got(conn, name): conn.register_object('/org/mpris/MediaPlayer2', Gio.DBusNodeInfo.new_for_xml(X).interfaces[0], answer, None, None)
Gio.bus_own_name(Gio.BusType.SESSION, sys.argv[1], 0, got, lambda c, n: print('ready', flush=True), None)
GLib.MainLoop().run()
"""


class DownloadsLinkTests(WrapperBase):
    """~/Downloads as a link the user made: it works when it leads to a folder that may be shown, and says why when not."""

    def link(self, target):
        link = self.home / 'Downloads'
        if link.is_symlink():
            link.unlink()
        link.symlink_to(target)

    def folder_at(self, *parts):
        path = self.home.joinpath(*parts)
        path.mkdir(parents=True, exist_ok=True)
        return path

    def shown(self):
        """The folder the browser was given, from the descriptor bubblewrap got."""
        return (self.root / 'calls.jsonl.folder').read_text()

    def opens(self, folder, *args):
        (self.root / 'window').unlink(missing_ok=True)
        result = self.run_wrapper(*args)
        self.assertEqual(result.returncode, 0, result.stderr)
        call = json.loads(result.stdout)
        self.assertEqual([dst for _, dst in self.pairs(call, '--bind-fd')], [str(self.home / 'Downloads')])
        self.assertNotIn(str(self.home / 'Downloads'), [dst for _, dst in self.pairs(call, '--bind')])
        self.assertEqual(self.shown(), str(folder))
        self.assertEqual(self.window(), [])
        return call

    def in_terminal(self, *args, run=None):
        """The same start with a terminal as its error output. Returns the exit code and what the terminal shows."""
        ours, theirs = os.openpty()
        try:
            result = (run or self.run_wrapper)(*args, stderr=theirs)
        finally:
            os.close(theirs)
        seen = b''
        while True:
            try:
                more = os.read(ours, 65536)
            except OSError:  # Linux says so when the other end is closed and empty.
                more = b''
            if not more:
                break
            seen += more
        os.close(ours)
        return result.returncode, seen.decode().replace('\r\n', '\n')

    def refused(self, why, *args, run=None, terminal=True):
        """Firefox does not start. The desktop gets a window and a log line without names, a terminal the same text and no window."""
        for name in ['window', 'calls.jsonl', 'notice']:
            (self.root / name).unlink(missing_ok=True)
        result = (run or self.run_wrapper)(*args)
        self.assertEqual((result.returncode, result.stdout), (1, ''), result.stderr)
        self.assertFalse((self.root / 'calls.jsonl').exists(), 'a sandbox was started')
        lines = result.stderr.splitlines()
        self.assertEqual(lines[-1], self.CANT + why)
        self.assertEqual(len(lines), 2 if (self.home / 'Downloads').is_symlink() else 1, 'the log says more than the reason')
        *look, text = self.window()
        self.assertEqual(look, self.LOOK)
        self.assertTrue(text.startswith(f'<b>{self.CANT}{why}</b><br><br>'), text)
        words = text.replace('<b>', '').replace('</b>', '').replace('<br><br>', '\n')
        for a, b in [('&lt;', '<'), ('&gt;', '>'), ('&amp;', '&')]:
            words = words.replace(a, b)
        if not terminal:
            return words
        (self.root / 'window').unlink()
        code, seen = self.in_terminal(*args, run=run)
        self.assertEqual((code, self.window()), (1, []))
        self.assertIn(words + '\n', seen)
        self.assertFalse((self.root / 'notice').exists())
        (self.root / 'window').write_text('\0'.join([*look, text, '']))
        return words

    def test_a_link_inside_the_home_opens_and_shows_that_folder(self):
        folder = self.folder_at('Files', 'My downloads & more')
        for target in [folder, 'Files/My downloads & more', self.home / 'Files' / '..' / 'Files' / '.' / folder.name]:
            self.link(target)
            for args in [(), ('--private-session',), ('--shell', '-c', 'true'), ('--private-session', '--shell', '-c', 'true')]:
                self.opens(folder, *args)

    def test_a_link_through_another_link_in_the_home_folder_opens(self):
        folder = self.folder_at('Files', 'dl')
        (self.home / 'disk').symlink_to('Files')
        self.link('disk/dl')
        self.opens(folder)

    def test_home_reached_through_a_link_like_fedora_home_works(self):
        real = self.root / 'var' / 'home' / 'user'
        (real / 'Files').mkdir(parents=True)
        (self.root / 'home').symlink_to(self.root / 'var' / 'home')
        self.home = self.root / 'home' / 'user'
        self.env['HOME'] = str(self.home)
        for target in [self.home / 'Files', 'Files']:
            self.link(target)
            self.opens(real / 'Files')

    def test_the_home_folder_and_the_folders_above_it_are_refused(self):
        (self.home / 'Files').mkdir()
        for target in [self.home, '.', '..', self.root, '/', 'Files/..']:
            self.link(target)
            text = self.refused('your Downloads link would show it your whole home folder.')
        self.assertIn('Downloads is a link to Files/...', text)

    def test_hidden_and_key_folders_are_refused(self):
        for name in ['.ssh', '.gnupg', '.config', '.local/share', PROFILE, CACHE, 'Files/.hidden/dl', '.config/a']:
            self.folder_at(name)
            self.link(name)
            self.refused('your Downloads link leads to a hidden folder.')

    def test_a_folder_that_a_hidden_item_leads_to_is_refused(self):
        self.folder_at('dotfiles', 'app')
        self.folder_at('.config')
        for link, target in [('.ssh', 'dotfiles'), ('.bashrc', 'dotfiles/rc'), ('.config/app', '../dotfiles/app')]:
            (self.home / link).symlink_to(target)
            self.link('dotfiles')
            text = self.refused('a hidden item in your home folder uses the folder your Downloads link leads to.')
            self.assertIn(f'“{link}”', text)
            (self.home / link).unlink()
        # A hidden link to everything says nothing about this folder.
        (self.home / '.all').symlink_to('/')
        self.opens(self.home / 'dotfiles')

    def test_a_folder_with_keys_in_it_is_refused(self):
        self.folder_at('old-home', '.ssh')
        self.link('old-home')
        self.assertIn('“.ssh”', self.refused('the folder your Downloads link leads to has a folder for keys in it.'))

    def test_folders_outside_the_home_and_the_drives_are_refused(self):
        (self.root / 'outside').mkdir()
        for target in [self.root / 'outside', '/etc', '/usr/share', '/var/tmp', '/tmp', '/proc/self/cwd', '/run/media', '/mnt']:
            self.link(target)
            result = self.run_wrapper()
            self.assertEqual((result.returncode, result.stdout), (1, ''), target)
            self.assertIn('symlink', result.stderr)
        self.link(self.root / 'outside')
        self.refused('your Downloads link leads outside your home folder and your drives.')

    def test_a_link_to_nothing_a_file_or_itself_is_explained_and_nothing_is_made(self):
        (self.home / 'file').write_text('x')
        closed = self.folder_at('closed', 'dl').parent
        closed.chmod(0)
        self.addCleanup(closed.chmod, 0o700)
        for target, why in [('gone', 'the folder your Downloads link leads to isn’t there or can’t be reached.'),
                            ('closed/dl', 'the folder your Downloads link leads to isn’t there or can’t be reached.'),
                            ('file', 'your Downloads link leads to something that isn’t a folder.'),
                            ('Downloads', 'your Downloads link goes through too many links.')]:
            self.link(target)
            self.refused(why)
        self.assertFalse((self.home / 'gone').exists())

    def test_a_folder_this_account_may_not_open_is_explained(self):
        folder = self.folder_at('closed')
        self.link('closed')
        folder.chmod(0o300)
        self.addCleanup(folder.chmod, 0o700)
        self.refused('this account can’t read the folder your Downloads link leads to.')

    def test_downloads_that_is_a_file_or_can_not_be_made_is_explained(self):
        (self.home / 'Downloads').write_text('x')
        self.refused('“Downloads” in your home folder isn’t a folder.')
        (self.home / 'Downloads').unlink()
        self.home.chmod(0o500)
        self.addCleanup(self.home.chmod, 0o700)
        self.refused('the Downloads folder couldn’t be made in your home folder.')

    def test_the_text_of_a_link_can_not_change_the_window(self):
        self.link('a <img src="x">&amp;\n\x1b[31m b')
        text = self.refused('the folder your Downloads link leads to isn’t there or can’t be reached.')
        self.assertIn('Downloads is a link to a <img src="x">&amp;??[31m b.', text)
        self.assertNotIn('<img', self.window()[-1])

    def test_a_script_never_gets_a_window_or_waits(self):
        self.link('gone')
        for args in [('--shell', '-c', 'true'), ('--private-session', '--shell'), ('--portal-check',)]:
            result = self.run_wrapper(*args)
            self.assertEqual((result.returncode, self.window()), (1, []))
            self.assertIn('Downloads is a link to gone.', result.stderr)
        quiet = [('--version',), ('-v',), ('--help',), ('--headless', '--screenshot', 'a.png', 'about:blank'), ('--private-session', '-headless'),
                 ('--screenshot=a.png', 'about:blank'), ('-screenshot=a.png', 'about:blank')]
        for args in quiet:
            result = self.run_wrapper(*args)
            self.assertEqual((result.returncode, self.window()), (1, []), args)
            self.assertIn(self.CANT, result.stderr)
            self.assertNotIn('gone', result.stderr)
        self.folder_at('gone')
        for args in quiet + [('--shell', '-c', 'true')]:
            self.opens(self.home / 'gone', *args)
            self.assertEqual(self.notices(), [])
        # Firefox's own way to say so in the environment. It has to reach Firefox, or that opens a window.
        self.assertNotIn('MOZ_HEADLESS', self.opens(self.home / 'gone', '--version'))
        self.env['MOZ_HEADLESS'] = '1'
        call = self.opens(self.home / 'gone')
        self.assertEqual(call[call.index('MOZ_HEADLESS') - 1:call.index('MOZ_HEADLESS') + 2], ['--setenv', 'MOZ_HEADLESS', '1'])
        self.assertEqual(self.notices(), [])
        (self.home / 'gone').rmdir()
        self.assertEqual((self.run_wrapper().returncode, self.window()), (1, []))
        del self.env['MOZ_HEADLESS']
        for name in ['WAYLAND_DISPLAY', 'DISPLAY']:
            self.env.pop(name, None)
        self.assertEqual((self.run_wrapper().returncode, self.window()), (1, []))

    def notices(self):
        """The notifications sent, each as (title, text)."""
        path = self.root / 'notice'
        words = path.read_text().split('\0')[:-1] if path.exists() else []
        found = []
        for i, word in enumerate(words):
            if word == 'susssasa{sv}i':
                self.assertEqual(words[i + 1:i + 4], ['Firefox', '0', 'firefox'])
                self.assertEqual(words[i + 6:i + 12], ['0', '1', 'desktop-entry', 's', 'org.mozilla.firefox', '0'])
                found.append((words[i + 4], words[i + 5]))
        return found

    def test_a_new_folder_is_named_once(self):
        a, b = self.folder_at('Files', 'A & <b>'), self.folder_at('Files', 'B')
        self.link(a)
        self.env['FAKE_NO_NOTICE'] = '1'
        self.opens(a)
        del self.env['FAKE_NO_NOTICE']
        self.opens(a)  # It could not be sent before, so it is sent now.
        self.opens(a)
        self.opens(a, '--private-session')
        self.link('Files/A & <b>')
        self.opens(a)
        name = f'{self.home}/Files/A &amp; &lt;b&gt;'
        self.assertEqual(self.notices(), [('Firefox can now change a new folder',
            f'Your Downloads link leads to {name}. Firefox can read, change and delete everything in that folder.\n'
            'To undo this: in your home folder, delete the link “Downloads” and make a new folder with that name. '
            'The files in the other folder stay there.')])
        self.link(b)
        self.opens(b)
        self.link(a)
        self.opens(a)
        self.assertEqual(len(self.notices()), 2)
        # The list is in no folder that the browser gets.
        call = self.opens(a)
        for flag in ['--bind', '--bind-try', '--dev-bind', '--bind-fd']:
            for src, _ in self.pairs(call, flag):
                self.assertFalse(str(self.home / '.local/state').startswith(src), src)

    def test_a_terminal_names_a_new_folder_in_text(self):
        folder = self.folder_at('Files')
        self.link(folder)
        for times in [1, 0]:
            code, seen = self.in_terminal()
            self.assertEqual((code, seen.count(f'Your Downloads link leads to {folder}. ')), (0, times), seen)
        self.assertEqual(self.notices(), [])

    def test_a_normal_folder_gets_no_notice(self):
        self.assertEqual(self.run_wrapper().returncode, 0)
        self.assertEqual(self.notices(), [])
        self.assertFalse((self.home / '.local/state').exists())

    def test_folders_that_hold_settings_or_programs_are_refused(self):
        for name in ['.mozilla', '.config', '.password-store', 'AppData', 'key4.db', 'Local State', '.aws', '.kube', '.docker', '.netrc',
                     '.git-credentials', '.npmrc', '.pki', '.bash_history']:
            folder = self.folder_at('old ' + name)
            (folder / name).mkdir()
            self.link(folder)
            self.assertIn(f'It has “{name}”', self.refused('the folder your Downloads link leads to has settings of programs in it.'))
        self.folder_at('project', '.git', 'hooks')
        self.folder_at('bare', 'hooks')
        (self.home / 'bare' / 'HEAD').write_text('x')
        (self.home / 'tree').mkdir()
        (self.home / 'tree' / '.git').write_text('gitdir: x')
        for name, item in [('project', '.git'), ('bare', 'hooks'), ('tree', '.git')]:
            self.link(name)
            self.assertIn(f'It has “{item}”', self.refused('your Downloads link leads to a code project.'))
        self.folder_at('bin')
        self.folder_at('tools', 'x')
        self.env['PATH'] += f':{self.home}/tools/x'
        for name in ['bin', 'tools', 'tools/x']:
            self.link(name)
            self.refused('the folder your Downloads link leads to is one that commands are run from.')

    def test_a_folder_that_programs_start_from_by_themselves_is_refused(self):
        why = 'a hidden item in your home folder uses the folder your Downloads link leads to.'
        folder = self.folder_at('dot', 'deep')
        for link in ['.config/autostart/x.desktop', '.local/bin/tool', '.config/systemd/user/default.target.wants/x.service',
                     '.local/share/applications/x.desktop']:
            path = self.home / link
            path.parent.mkdir(parents=True, exist_ok=True)
            path.symlink_to(folder / 'file')
            self.link('dot')
            self.assertIn(f'“{link}”', self.refused(why))
            path.unlink()
            self.opens(self.home / 'dot')
        # The autostart folder is itself a link, and so is what is in it. A link in a circle is no obstacle.
        self.folder_at('other')
        (self.home / 'other' / 'y.desktop').symlink_to(folder / 'file')
        (self.home / '.config/loop').symlink_to('loop')
        (self.home / '.config/autostart').rmdir()
        (self.home / '.config/autostart').symlink_to('../other')
        self.refused(why)
        (self.home / 'other' / 'y.desktop').unlink()
        for line in [f'Exec={folder}/run', 'Exec=sh -c "~/dot/run"']:
            (self.home / 'other' / 'y.desktop').write_text(f'[Desktop Entry]\n{line}\n')
            self.assertIn('“.config/autostart/y.desktop”', self.refused(why))
        (self.home / 'other' / 'y.desktop').write_text('[Desktop Entry]\nExec=/usr/bin/dots\n')
        self.opens(self.home / 'dot')

    def test_a_service_that_starts_from_the_folder_is_found_however_it_is_written(self):
        why = 'a hidden item in your home folder uses the folder your Downloads link leads to.'
        folder = self.folder_at('dot', 'my run')
        self.link('dot')
        for place in ['.config/systemd/user/a.service', '.config/systemd/user/a.service.d/b.conf', '.local/share/systemd/user/a.service',
                      '.local/share/systemd/user/a.service.d/b.conf']:
            path = self.home / place
            path.parent.mkdir(parents=True, exist_ok=True)
            for start in [f'"{folder}/x"', '%h/dot/x', '-%h/dot/x', '~/dot/x', '$HOME/dot/x', '${HOME}/dot/x', 'sh -c "\\"$HOME\\"/dot/x"',
                          f"'{self.home}'/dot/x", f'--run={folder}/x']:
                path.write_text(f'[Service]\nExecStart={start}\n')
                self.assertIn(f'“{place}”', self.refused(why, terminal=False), start)
            path.unlink()
        self.opens(self.home / 'dot')

    def test_a_folder_named_like_one_of_the_system_is_not_mistaken_for_it(self):
        start = self.folder_at('.config', 'autostart') / 'x.desktop'
        for name in ['share', 'lib', 'bin2', 'local/share']:
            folder = self.folder_at('Files', name) if name == 'local/share' else self.folder_at(name)
            self.link(folder)
            for line in [f'/usr/{name}/x/run', f'/usr/local/{name}/run', f'/opt/x/{name}/run --in=/usr/{name}/x', f'~/other/{name}/run']:
                start.write_text(f'[Desktop Entry]\nExec={line}\n')
                self.opens(folder)

    def test_a_name_can_not_turn_the_text_around(self):
        turned = 'a\u202eb\u2066c\u200fd\u061ce'
        self.link(turned)
        self.assertIn('Downloads is a link to a?b?c?d?e.', self.refused('the folder your Downloads link leads to isn’t there or can’t be reached.'))
        # Letters of any script stay as they are, with the joining signs that some of them need.
        name = 'பதிவிறக்கம் ക്\u200dഷ تنزيل'
        self.opens(self.link(self.folder_at(turned)) or self.home / turned)
        self.opens(self.link(self.folder_at(name)) or self.home / name)
        shown = [text.splitlines()[0] for _, text in self.notices()]
        self.assertEqual([f'/{n}.' in text for n, text in zip(['a?b?c?d?e', name], shown)], [True, True], shown)

    def test_a_windows_drive_without_an_owner_gets_a_way_out(self):
        files = self.folder_at('Files', 'theirs').parent
        findmnt = self.bin / 'findmnt'
        findmnt.write_text('#!/bin/sh\necho exfat\n')
        findmnt.chmod(0o755)
        self.link('Files/theirs')
        run = self.in_drives('--bind', '/usr/share', files / 'theirs')
        self.assertIn(f'uid={os.getuid()}', self.refused('the folder your Downloads link leads to belongs to another user.', run=run))

    # From here: what a program inside the sandbox could try. It can write in the shown folder and the
    # profile, now and in earlier runs, but not in the home folder itself.

    def test_a_link_left_in_a_folder_firefox_can_write_is_not_followed(self):
        self.folder_at('Documents')
        files = self.folder_at('Files')
        (files / 'dl').symlink_to(self.home / 'Documents')
        for target in ['Files/dl', files / 'dl', 'Files/dl/../Documents']:
            self.link(target)
            text = self.refused('your Downloads link goes through a second link.')
            self.assertIn(f'The second link is {files}/dl.', text)
        # The program runs as the same user, so it can take the write permission away, as in a system folder.
        for mode in [0o555, 0o1555, 0o500]:
            files.chmod(mode)
            self.addCleanup(files.chmod, 0o700)
            self.link('Files/dl')
            self.refused('your Downloads link goes through a second link.')

    def test_only_known_system_places_may_hold_a_second_link(self):
        """link_place itself, with a stand-in for who owns the folder."""
        text = self.wrapper.read_text()
        code = text[text.index('\nlink_place() {'):]
        code = code[:code.index('\n}\n') + 3]
        stat = self.bin / 'stat'
        stat.write_text('#!/bin/sh\necho "$FAKE_STAT"\n')
        stat.chmod(0o755)

        def ask(place, owner='0 755'):
            return subprocess.run(['bash', '-c', code + 'link_place "$1" /var/home/u /var/mnt', '-', place],
                                  env=dict(self.env, FAKE_STAT=owner)).returncode == 0
        for place in ['', '/var', '/var/mnt', '/var/home/u']:
            self.assertTrue(ask(place), place)
        self.assertTrue(ask('', '0 555'))
        # Not on a drive, even one that says root owns all of it, nor in any other folder of the system.
        for place in ['/var/mnt/data', '/run/media/u/USB', '/var/home/u/Files', '/tmp', '/var/tmp', '/var/home', '/srv']:
            self.assertFalse(ask(place), place)
        # An access list for one more user shows up as the group's write permission.
        for owner in ['1000 755', '0 775', '0 757', '0 1777', '65534 755', '', '0 7550 2']:
            self.assertFalse(ask('', owner), owner)
        self.assertTrue(ask('/var/home/u', '1000 700'))

    def test_the_links_of_the_image_itself_are_followed(self):
        # As in the image: /home and /mnt are links into /var, and all of that belongs to root.
        disk = self.root / 'disk'
        (disk / 'Downloads').mkdir(parents=True)
        (self.home / 'Files').mkdir()
        sandbox = ['/usr/bin/bwrap', '--unshare-user', '--uid', '0', '--gid', '0', '--ro-bind', '/usr', '/usr', '--symlink', 'usr/bin', '/bin',
                   '--symlink', 'usr/lib', '/lib', '--symlink', 'usr/lib64' if os.path.isdir('/usr/lib64') else 'usr/lib', '/lib64',
                   '--proc', '/proc', '--dev', '/dev', '--dir', '/run', '--dir', '/var', '--dir', '/var/mnt', '--dir', '/var/home',
                   '--symlink', 'var/mnt', '/mnt', '--symlink', 'var/home', '/home', '--bind', str(self.root), str(self.root),
                   '--bind', str(self.home), '/var/home/u', '--bind', str(disk), '/var/mnt/data']
        if not os.path.exists(sandbox[0]) or subprocess.run(sandbox + ['/usr/bin/true'], capture_output=True).returncode:
            self.cannot('bubblewrap cannot build a sandbox on this machine')
        for home, target, shown in [('/var/home/u', '/home/u/Files', '/var/home/u/Files'), ('/home/u', '/var/home/u/Files', '/var/home/u/Files'),
                                    ('/home/u', '/mnt/data/Downloads', '/var/mnt/data/Downloads')]:
            self.link(target)
            result = subprocess.run(sandbox + ['bash', str(self.wrapper), '--version'], env=dict(self.env, HOME=home),
                                    capture_output=True, text=True, timeout=60)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(self.shown(), shown)

    def test_a_folder_swapped_after_the_check_does_not_change_what_is_shown(self):
        folder = self.folder_at('Files', 'dl')
        self.folder_at('Documents')
        self.link('Files/dl')
        # The wrapper asks for the colour scheme after it has chosen the folder.
        busctl = self.bin / 'busctl'
        busctl.write_text(f'#!/bin/sh\n[ -L "{folder}" ] || {{ mv "{folder}" "{folder}-old"; ln -s "{self.home}/Documents" "{folder}"; }}\nexit 1\n')
        result = self.run_wrapper()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(folder.is_symlink(), 'the test did not swap it')
        self.assertEqual(self.shown(), f'{folder}-old')

    def test_a_folder_swapped_during_the_check_is_refused(self):
        folder = self.folder_at('Files', 'dl')
        self.folder_at('Documents', 'dl')
        self.link('Files/dl')
        # The path is known and allowed when the wrapper asks who the user is; it is opened after that.
        who = self.bin / 'id'
        who.write_text(f'#!/bin/sh\nif [ ! -L "{self.home}/Files" ]; then mv "{self.home}/Files" "{self.home}/F"; ln -s Documents "{self.home}/Files"; fi\nexec /usr/bin/id "$@"\n')
        who.chmod(0o755)
        self.refused('your Downloads folder changed while Firefox was starting.', terminal=False)
        self.assertTrue((self.home / 'Files').is_symlink(), 'the test did not swap it')
        self.assertFalse(folder.is_symlink())

    @needs_portal
    def test_the_proxy_does_not_get_the_open_folder(self):
        # Through an open folder a program could walk up to the rest of the home folder.
        self.plain_home()
        folder = self.folder_at('Files')
        self.link('Files')
        self.opens(folder)
        given = (self.root / 'calls.jsonl.proxy').read_text().splitlines()
        self.assertTrue(given)
        self.assertNotIn(str(folder), given)

    def in_drives(self, *mounts):
        """Runs the wrapper where /run/media and /mnt hold only the given mounts."""
        user = subprocess.run(['id', '-un'], capture_output=True, text=True, check=True).stdout.strip()
        self.media = f'/run/media/{user}'
        base = ['/usr/bin/bwrap', '--bind', '/', '/', '--dev-bind', '/dev', '/dev', '--tmpfs', '/run', '--dir', self.media,
                '--tmpfs', os.path.realpath('/mnt')]
        if not os.path.exists(base[0]) or subprocess.run(base + ['/bin/true'], capture_output=True).returncode:
            self.cannot('bubblewrap cannot build a sandbox on this machine')
        base += [str(m).replace('MEDIA', self.media) for m in mounts]
        return lambda *args, stderr=subprocess.PIPE: subprocess.run(base + ['bash', str(self.wrapper), *args], env=self.env,
                                                                    stdout=subprocess.PIPE, stderr=stderr, text=True, timeout=60)

    def test_a_folder_on_a_second_drive_opens(self):
        disk = self.root / 'disk'
        (disk / 'Downloads').mkdir(parents=True)
        (self.home / 'photos').symlink_to('/mnt/data')
        run = self.in_drives('--bind', disk, 'MEDIA/Photos', '--bind', disk, os.path.realpath('/mnt') + '/data')
        for target in [f'{self.media}/Photos/Downloads', '/mnt/data/Downloads', 'photos/Downloads']:
            self.link(target)
            result = run()
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertEqual(self.shown(), os.path.realpath('/mnt') + '/data/Downloads' if 'data' in target or 'photos' in target else target)
        self.assertEqual(self.window(), [])

    def test_a_drive_that_is_not_there_gets_the_approved_words(self):
        run = self.in_drives()
        self.link(f'{self.media}/Photos/Downloads')
        text = self.refused('your Downloads folder is on a drive that isn’t available.', run=run)
        self.assertEqual(text.split('\n')[1:], [
            f'Downloads is a link to {self.media}/Photos/Downloads.',
            'To use the drive: connect “Photos”, open it once in Files, then open Firefox again.',
            'To use this computer instead: in your home folder, delete the link “Downloads” and make a new folder '
            'with that name. The files on the drive stay there.'])
        self.link('/mnt/data/Downloads')
        self.assertIn('To use the drive: connect it so that it is at /mnt/data, then open Firefox again.', self.refused('your Downloads folder is on a drive that isn’t available.', run=run))

    def test_a_drive_that_is_there_without_the_folder_is_not_called_missing(self):
        disk = self.root / 'disk'
        disk.mkdir()
        run = self.in_drives('--bind', disk, 'MEDIA/Photos')
        self.link(f'{self.media}/Photos/Downloads')
        self.refused('the folder your Downloads link leads to isn’t there or can’t be reached.', run=run)

    def test_a_whole_drive_a_hidden_folder_on_it_and_a_link_on_it_are_refused(self):
        disk = self.root / 'disk'
        (disk / 'home' / '.ssh').mkdir(parents=True)
        (disk / 'dl').symlink_to(self.home)
        mnt = os.path.realpath('/mnt')
        run = self.in_drives('--bind', disk, 'MEDIA/Photos', '--tmpfs', mnt + '/data')
        for target, why in [(f'{self.media}/Photos', 'your Downloads link leads to a whole drive.'),
                            ('/mnt/data', 'your Downloads link leads to a whole drive.'),
                            (f'{self.media}/Photos/home/.ssh', 'your Downloads link leads to a hidden folder.'),
                            (f'{self.media}/Photos/dl', 'your Downloads link goes through a second link.'),
                            (self.media, 'your Downloads link leads outside your home folder and your drives.')]:
            self.link(target)
            self.refused(why, run=run)

    def test_another_users_folder_and_a_second_way_to_the_home_are_refused(self):
        self.folder_at('Files', 'theirs')
        self.folder_at('Files', 'mine')
        self.folder_at('.config')
        self.folder_at('Files', 'conf')
        files = self.home / 'Files'
        self.folder_at('Files', 'above')
        # A folder of root belongs to someone else in here too.
        run = self.in_drives('--bind', '/usr/share', files / 'theirs', '--bind', self.home / '.config', files / 'conf',
                             '--bind', self.home, files / 'mine', '--bind', self.root, files / 'above')
        self.link('Files/theirs')
        self.refused('the folder your Downloads link leads to belongs to another user.', run=run)
        self.link('Files/mine')
        self.refused('your Downloads link would show it your whole home folder.', run=run)
        # The disk with the home folder can be mounted a second time.
        self.link('Files/above')
        self.refused('your Downloads link would show it your whole home folder.', run=run)
        self.link('Files/conf')
        self.refused('a hidden item in your home folder uses the folder your Downloads link leads to.', run=run)

    @needs(shutil.which('bwrap'), 'bubblewrap is not installed')
    def test_real_bubblewrap_shows_only_the_folder_and_saves_into_it(self):
        self.plain_home()
        folder = self.folder_at('Files', 'dl')
        (self.home / 'Files' / 'private.txt').write_text('private')
        if subprocess.run(['bwrap', '--unshare-pid', '--ro-bind', '/', '/', '--proc', '/proc', '/bin/true'], capture_output=True).returncode \
                or not os.path.isdir('/lib64'):
            self.cannot('bubblewrap cannot build a sandbox on this machine')
        (self.bin / 'bwrap').unlink()
        self.link('Files/dl')
        probe = ('echo saved > "$HOME/Downloads/new.txt"; ls -A "$HOME"; test ! -L "$HOME/Downloads" || echo link; '
                 'for f in /proc/self/fd/*; do cat "$f/../private.txt" "$f/private.txt"; done 2>/dev/null; true')
        result = subprocess.run(['bash', str(self.wrapper), '--shell', '-c', probe], env=self.env,
                                capture_output=True, text=True, timeout=60)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(sorted(result.stdout.split()), ['.cache', '.mozilla', 'Downloads'])
        self.assertEqual((folder / 'new.txt').read_text(), 'saved\n')


class MissingToolTests(unittest.TestCase):
    def test_a_missing_tool_is_a_skip_at_a_desk_and_a_failure_in_ci(self):
        code = ("import importlib.util, sys, unittest\n"
                "s = importlib.util.spec_from_file_location('t', sys.argv[1]); t = importlib.util.module_from_spec(s); s.loader.exec_module(t)\n"
                "@t.needs(False, 'no tool')\nclass A(unittest.TestCase):\n    def test_a(self): pass\n"
                "class B(unittest.TestCase):\n    @t.needs(False, 'no tool')\n    def test_b(self): pass\n"
                "r = unittest.TestResult()\n"
                "for c in (A, B): unittest.defaultTestLoader.loadTestsFromTestCase(c).run(r)\n"
                "print(len(r.skipped), len(r.failures))")
        for ci, counts in [('', '2 0'), ('true', '0 2')]:
            result = subprocess.run([sys.executable, '-I', '-c', code, __file__], env=dict(os.environ, CI=ci), capture_output=True, text=True)
            self.assertEqual(result.stdout.strip(), counts, result.stderr)


@needs(shutil.which('xdg-dbus-proxy') and shutil.which('dbus-run-session') and shutil.which('gdbus')
       and subprocess.run([sys.executable, '-c', 'import gi'], capture_output=True).returncode == 0,
       'the D-Bus proxy or the GLib bindings are not installed')
class RealFilterTests(unittest.TestCase):
    """The real proxy, with the wrapper's own rules, in front of a stand-in desktop or another media player on a private bus."""

    def on_a_private_bus(self, root):
        """Run the folder's run.sh. This bus can start no program by itself: a real document portal started from here
        would take the place of the one of the person's desktop."""
        (root / 'bus.conf').write_text('<busconfig><type>session</type><listen>unix:tmpdir=/tmp</listen><policy context="default">'
                                       '<allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>')
        env = {'PATH': '/usr/bin:/bin', 'HOME': str(root), 'XDG_RUNTIME_DIR': str(root), 'LC_ALL': 'C.UTF-8'}
        return subprocess.run(['dbus-run-session', f'--config-file={root}/bus.conf', '--', 'bash', str(root / 'run.sh'), str(root)], env=env,
                              capture_output=True, text=True, timeout=60)

    # What Firefox asks: (object path below the desktop's, interface.method), and whether it may.
    ASKS = {
        ('', 'org.freedesktop.portal.FileChooser.OpenFile'): True,
        ('', 'org.freedesktop.portal.Camera.AccessCamera'): True,
        ('', 'org.freedesktop.portal.Camera.OpenPipeWireRemote'): True,
        ('', 'org.freedesktop.portal.ScreenCast.CreateSession'): True,
        ('', 'org.freedesktop.portal.ScreenCast.Start'): True,
        ('', 'org.freedesktop.DBus.Properties.GetAll org.freedesktop.portal.ScreenCast'): True,
        ('/session/a/b', 'org.freedesktop.portal.Session.Close'): True,
        ('/request/a/b', 'org.freedesktop.portal.Request.Close'): True,
        ('', 'org.freedesktop.portal.Settings.ReadOne'): False,
        ('', 'org.freedesktop.portal.OpenURI.OpenURI'): True,
        ('', 'org.freedesktop.portal.OpenURI.SchemeSupported'): True,
        ('', 'org.freedesktop.portal.OpenURI.OpenFile'): False,
        ('', 'org.freedesktop.portal.OpenURI.OpenDirectory'): False,
        ('', 'org.freedesktop.portal.RemoteDesktop.CreateSession'): False,
        ('', 'org.freedesktop.portal.Screenshot.Screenshot'): False,
        ('', 'org.freedesktop.portal.Notification.AddNotification'): False,
    }

    def test_camera_and_screen_requests_pass_and_the_rest_is_refused(self):
        for own in (OWN_NAMES, []):  # the saved profile, then a private session
            with self.subTest(own=own):
                self.assertEqual(self.portal_answers(own), self.ASKS)

    def portal_answers(self, own):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / 'portal.py').write_text(FAKE_PORTAL)
            asks = '\n'.join(
                f'gdbus call --address "unix:path=$1/proxy" -d org.freedesktop.portal.Desktop -o /org/freedesktop/portal/desktop{path} -m {call} >/dev/null 2>&1 && echo yes || echo no'
                for path, call in self.ASKS)
            (root / 'run.sh').write_text(f"""
{sys.executable} "$1/portal.py" org.freedesktop.portal.Desktop > "$1/ready" & P=$!
mkfifo "$1/up"; exec 4<>"$1/up"  # the proxy stops when this end closes
xdg-dbus-proxy --fd=3 "$DBUS_SESSION_BUS_ADDRESS" "$1/proxy" {' '.join("'" + r + "'" for r in [*PROXY_RULES, OPEN_LINKS, *own])} 3>"$1/up" & X=$!
read -r -N1 -t 5 -u 4 _
for i in $(seq 50); do grep -q ready "$1/ready" && break; sleep 0.1; done
{asks}
kill $P $X
""")
            result = self.on_a_private_bus(root)
        answers = [line == 'yes' for line in result.stdout.split()]
        self.assertEqual(len(answers), len(self.ASKS), result.stderr)
        return dict(zip(self.ASKS, answers))

    # Names a program behind the filter tries to take, and whether it may.
    NAMES = {
        'org.mpris.MediaPlayer2.firefox.instance_1_23': True,
        'org.mpris.MediaPlayer2.firefoxy': False,
        'org.mpris.MediaPlayer2.spotify': False,
        'org.mpris.MediaPlayer2': False,
        'org.nizho.PrivacyIndicator': False,
        'org.kde.plasmashell': False,
    }

    def media_names(self, own):
        """With the wrapper's rules and `own`: which names can be taken, then whether another player can be called."""
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            (root / 'player.py').write_text(FAKE_PLAYER)
            proxy = 'gdbus call --address "unix:path=$1/proxy"'
            asks = '\n'.join(
                f'{proxy} -d org.freedesktop.DBus -o /org/freedesktop/DBus -m org.freedesktop.DBus.RequestName {name} 4 2>/dev/null '
                f'| grep -q "uint32 1" && echo yes || echo no' for name in self.NAMES)
            other = '-d org.mpris.MediaPlayer2.other -o /org/mpris/MediaPlayer2 -m org.mpris.MediaPlayer2.Player.Next'
            (root / 'run.sh').write_text(f"""
{sys.executable} "$1/player.py" org.mpris.MediaPlayer2.other > "$1/ready" & P=$!
mkfifo "$1/up"; exec 4<>"$1/up"  # the proxy stops when this end closes
xdg-dbus-proxy --fd=3 "$DBUS_SESSION_BUS_ADDRESS" "$1/proxy" {' '.join("'" + r + "'" for r in [*PROXY_RULES, OPEN_LINKS, *own])} 3>"$1/up" & X=$!
read -r -N1 -t 5 -u 4 _
for i in $(seq 50); do grep -q ready "$1/ready" && break; sleep 0.1; done
{asks}
gdbus call --address "$DBUS_SESSION_BUS_ADDRESS" {other} >/dev/null 2>&1 && echo yes || echo no
{proxy} {other} >/dev/null 2>&1 && echo yes || echo no
kill $P $X
""")
            result = self.on_a_private_bus(root)
        lines = [line == 'yes' for line in result.stdout.split()]
        self.assertEqual(len(lines), len(self.NAMES) + 2, result.stderr)
        self.assertTrue(lines[-2], 'the other player answers on the bus itself')
        return dict(zip(self.NAMES, lines)), lines[-1]

    def test_firefox_can_be_a_media_player_but_not_another_one(self):
        self.assertEqual(self.media_names(OWN_NAMES), (self.NAMES, False))

    def test_a_private_session_can_not_be_a_media_player(self):
        self.assertEqual(self.media_names([]), (dict.fromkeys(self.NAMES, False), False))


class SoundNameTests(unittest.TestCase):
    """Other programs can read the names of sounds; Firefox's must not be the title of the page."""
    RULE = REPO / 'system' / 'pipewire-firefox-names.conf'

    def test_the_rule_is_installed_where_the_sound_server_reads_it(self):
        self.assertIn('\nCOPY system/pipewire-firefox-names.conf /usr/share/pipewire/pipewire-pulse.conf.d/50-nizho-firefox-names.conf\n',
                      (REPO / 'Containerfile').read_text())

    @needs(all(map(shutil.which, ('pipewire', 'pipewire-pulse', 'pacat', 'parecord', 'pw-dump'))), 'needs PipeWire and the PulseAudio tools')
    def test_a_private_sound_server_gives_firefox_one_name_and_leaves_others(self):
        with tempfile.TemporaryDirectory() as run:
            conf = Path(run, 'config/pipewire/pipewire-pulse.conf.d')
            conf.mkdir(parents=True)
            shutil.copy(self.RULE, conf)
            env = {'PATH': '/usr/bin', 'HOME': run, 'XDG_RUNTIME_DIR': run, 'XDG_CONFIG_HOME': f'{run}/config', 'LANG': 'C.UTF-8',
                   'PULSE_SERVER': f'unix:{run}/pulse/native', 'DBUS_SESSION_BUS_ADDRESS': f'unix:path={run}/none'}
            started = []
            def start(*command, **more):
                started.append(subprocess.Popen(command, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, **more))
            def names():
                dump = json.loads(subprocess.run(['pw-dump'], env=env, capture_output=True, text=True, timeout=60).stdout or '[]')
                props = [(o.get('info') or {}).get('props') or {} for o in dump]
                return sorted((p['media.class'], p.get('media.name')) for p in props if p.get('media.class', '').startswith('Stream/')), dump
            try:
                start('pipewire')
                self.wait_for(Path(run, 'pipewire-0'))
                start('pipewire-pulse')
                self.wait_for(Path(run, 'pulse/native'))
                for client, title in (('Firefox', 'page title'), ('Player', 'song title')):
                    start('pacat', '--playback', f'--client-name={client}', f'--stream-name={title}', '/dev/zero')
                    start('parecord', '--raw', f'--client-name={client}', f'--stream-name={title}', '/dev/null')
                until = time.monotonic() + 10
                while len(names()[0]) < 4 and time.monotonic() < until:
                    time.sleep(.2)
                got, dump = names()
            finally:
                for process in reversed(started):
                    process.kill()
                    process.wait()
        self.assertEqual(got, [('Stream/Input/Audio', 'Firefox'), ('Stream/Input/Audio', 'song title'),
                               ('Stream/Output/Audio', 'Firefox'), ('Stream/Output/Audio', 'song title')])
        # Also not in the ports. pacat puts the name on its connection too; Firefox does not.
        self.assertNotIn('page title', json.dumps([o for o in dump if not o['type'].endswith(':Client')]))

    def wait_for(self, path):
        until = time.monotonic() + 10
        while not path.exists():
            self.assertLess(time.monotonic(), until, f'{path.name} did not start')
            time.sleep(.1)


class PolicyTests(unittest.TestCase):
    def test_policies_turn_off_telemetry_studies_and_browser_doh(self):
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        self.assertIs(policies['DisableTelemetry'], True)
        self.assertIs(policies['DisableFirefoxStudies'], True)
        # Off at the start, and not locked: the person may choose Firefox's own DNS, and it stays chosen.
        self.assertEqual(policies['DNSOverHTTPS'], {'Enabled': False, 'Locked': False})

    def test_firefox_starts_with_its_own_strict_tracking_protection(self):
        # With an EnableTrackingProtection or Cookies policy Firefox calls the result Custom and leaves
        # the rest of its Strict list out, and with a Category in the policy nobody can change it. A
        # default for the category does nothing: Firefox reads only a value set in the profile.
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        self.assertNotIn('EnableTrackingProtection', policies)
        self.assertNotIn('Cookies', policies)
        for name in policies['Preferences']:
            self.assertFalse(name.startswith(('browser.contentblocking.', 'privacy.', 'network.cookie.', 'network.http.referer.')), name)
        build = (REPO / 'Containerfile').read_text()
        self.assertIn('\nCOPY system/firefox-autoconfig.js /usr/lib64/firefox/defaults/pref/nizho-autoconfig.js\n', build)
        self.assertIn('\nCOPY system/firefox-nizho.cfg /usr/lib64/firefox/nizho.cfg\n', build)
        autoconfig = (REPO / 'system' / 'firefox-autoconfig.js').read_text()
        self.assertIn('\npref("general.config.filename", "nizho.cfg");\n', autoconfig)
        self.assertIn('\npref("general.config.sandbox_enabled", true);\n', autoconfig, 'else nizho.cfg may run any code in some builds')

    @needs(shutil.which('node'), 'needs node')
    def test_strict_is_set_once_and_the_choice_after_that_stays(self):
        # The file as Firefox runs it: without the first line, with its getPref and pref.
        first, script = (REPO / 'system' / 'firefox-nizho.cfg').read_text().split('\n', 1)
        self.assertTrue(first.startswith('//'))
        run = '''const all = JSON.parse(process.argv[1]), getPref = n => n in all ? all[n] : null;
let left = Number(process.argv[3]);
const pref = (n, v) => { if (left-- == 0) throw 'stop'; all[n] = v };
try { new Function('getPref', 'pref', process.argv[2])(getPref, pref) } catch (e) { if (e != 'stop') throw e }
console.log(JSON.stringify(all));'''
        def start(profile, stop_after=-1):
            return json.loads(subprocess.run(['node', '-e', run, json.dumps(profile), script, str(stop_after)], capture_output=True, text=True, check=True).stdout)
        category = 'browser.contentblocking.category'
        for profile in ({}, {category: 'custom'}):
            after = start(profile)
            self.assertEqual(after[category], 'strict')
            self.assertIs(after['privacy.trackingprotection.allow_list.baseline.enabled'], True, 'else more sites break than with a click on Strict')
            self.assertIs(after['privacy.trackingprotection.allow_list.convenience.enabled'], False)
            for choice in ('standard', 'custom', 'strict'):
                chosen = {**after, category: choice, 'privacy.trackingprotection.allow_list.convenience.enabled': True}
                self.assertEqual(start(chosen), chosen)
            # A start that stops after some of the settings does not count: the next one does it all.
            for done in range(len(set(after) - set(profile)) + (category in profile)):
                stopped = start(profile, done)
                self.assertNotEqual(stopped, after)
                self.assertEqual(start(stopped), after, f'stopped after {done} settings')

    def test_fedora_start_page_tile_and_bookmarks_are_off_and_can_be_changed(self):
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        self.assertIs(policies['NoDefaultBookmarks'], True)
        self.assertEqual(policies['Preferences']['browser.startup.homepage'], {'Value': 'about:home', 'Status': 'default'})
        self.assertEqual(policies['Preferences']['browser.newtabpage.pinned'], {'Value': '[]', 'Status': 'default'})

    def test_a_new_profile_asks_for_no_sponsored_tiles_stories_or_suggestions(self):
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        for name, keys in (('FirefoxHome', ('SponsoredTopSites', 'Stories', 'SponsoredStories', 'Pocket', 'SponsoredPocket')),
                           ('FirefoxSuggest', ('WebSuggestions', 'SponsoredSuggestions', 'ImproveSuggest'))):
            for key in keys:
                self.assertIs(policies[name][key], False, (name, key))
            self.assertIs(policies[name]['Locked'], False, 'the user can turn them back on')

    def test_a_new_profile_does_not_ask_mozilla_for_the_weather(self):
        # The New Tab weather card asks merino.services.mozilla.com for the place and its weather when
        # Firefox starts. FirefoxHome.Weather is not enough: a rollout from Mozilla writes over that
        # default (measured on Firefox 162.0, 2026-12-23), so the feed itself is off by default.
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        self.assertEqual(policies['Preferences']['browser.newtabpage.activity-stream.feeds.weatherfeed'],
                         {'Value': False, 'Status': 'default'})

    def test_every_preference_is_a_default_the_user_can_change(self):
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        for name, setting in policies['Preferences'].items():
            self.assertEqual(setting['Status'], 'default', name)

    def test_the_camera_is_asked_for_through_the_desktop(self):
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        self.assertEqual(policies['Preferences']['media.webrtc.camera.allow-pipewire'], {'Value': True, 'Status': 'default'})

    def test_links_go_to_the_desktop_which_also_knows_the_default_browser(self):
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        self.assertEqual(policies['Preferences']['widget.use-xdg-desktop-portal.mime-handler'], {'Value': 1, 'Status': 'default'})
        self.assertIs(policies['DontCheckDefaultBrowser'], True)

    def test_policies_send_the_file_dialog_through_the_portal(self):
        policies = json.loads((REPO / 'system' / 'firefox-policies.json').read_text())['policies']
        self.assertEqual(policies['Preferences']['widget.use-xdg-desktop-portal.file-picker'],
                         {'Value': 1, 'Status': 'default'})


class LinkTypeTests(unittest.TestCase):
    def test_terminal_and_command_links_lose_their_app_and_others_keep_it(self):
        with tempfile.TemporaryDirectory() as folder:
            cache, apps = Path(folder) / 'mimeinfo.cache', Path(folder) / 'mimeapps.list'
            cache.write_text('[MIME Cache]\nx-scheme-handler/ssh=a.desktop;b.desktop;\nx-scheme-handler/vscode=c.desktop;\n'
                             'x-scheme-handler/vnd.libreoffice.command=d.desktop;\ntext/plain=e.desktop;\n')
            apps.write_text('[Default Applications]\ntext/plain=e.desktop\n')
            tool = Path(__file__).resolve().parents[1] / 'system' / 'nizho-link-types'
            command = [sys.executable, '-I', str(tool), str(cache), str(apps)]
            subprocess.run(command, check=True)
            self.assertEqual(apps.read_text(), '[Default Applications]\ntext/plain=e.desktop\n\n[Removed Associations]\n'
                             'x-scheme-handler/ssh=a.desktop;b.desktop;\nx-scheme-handler/vnd.libreoffice.command=d.desktop;\n')
            self.assertNotEqual(subprocess.run(command, capture_output=True).returncode, 0)

    def test_office_links_that_open_a_document_from_a_server_lose_their_app(self):
        # LibreOffice takes these five too ("ms-word:ofe|u|https://..."): the same thing as its own server links.
        office = ['ms-word', 'ms-excel', 'ms-powerpoint', 'ms-visio', 'ms-access']
        with tempfile.TemporaryDirectory() as folder:
            cache, apps = Path(folder) / 'mimeinfo.cache', Path(folder) / 'mimeapps.list'
            cache.write_text('[MIME Cache]\n' + ''.join(f'x-scheme-handler/{name}=libreoffice-startcenter.desktop;\n' for name in office)
                             + 'x-scheme-handler/mailto=m.desktop;\n')
            apps.write_text('[Default Applications]\n')
            tool = Path(__file__).resolve().parents[1] / 'system' / 'nizho-link-types'
            subprocess.run([sys.executable, '-I', str(tool), str(cache), str(apps)], check=True)
            removed = apps.read_text().split('[Removed Associations]\n')[1].splitlines()
            self.assertEqual(removed, [f'x-scheme-handler/{name}=libreoffice-startcenter.desktop;' for name in office])
        wrapper = (Path(__file__).resolve().parents[1] / 'system' / 'nizho-firefox').read_text()
        asked = re.search(r'^ASK_LINKS=\(([^)]*)\)', wrapper, re.M).group(1).split()
        self.assertEqual(asked, list(runpy.run_path(str(tool))['TYPES']))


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

    def test_the_desktop_can_name_the_sandboxed_browser_when_it_asks(self):
        # xdg-desktop-portal takes the name from <app id>.desktop and shows the id when there is none.
        text = (REPO / 'Containerfile').read_text()
        for app, name in ((APP_ID, 'Firefox'), (APP_ID + '.Private', 'Firefox (private session)')):
            lines = (REPO / 'system' / f'{app}.desktop').read_text().splitlines()
            self.assertIn(f'Name={name}', lines)
            self.assertIn('NoDisplay=true', lines, 'not a second launcher')
            self.assertFalse([line for line in lines if line.startswith('MimeType')])
            self.assertIn(f'COPY system/{app}.desktop /usr/share/applications/{app}.desktop', text)

    @needs(shutil.which('desktop-file-validate'), 'desktop-file-validate is not installed')
    def test_it_is_a_valid_desktop_file(self):
        result = subprocess.run(['desktop-file-validate', str(self.PATH)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


if __name__ == '__main__':
    unittest.main()
