#!/usr/bin/env python3
"""Exercise the deployed helper with fake account commands and temporary paths.

No host accounts, system configuration, services, or disks are changed.
Run: python3 scripts/test-oobe-apply.py
"""

import fcntl
import os
from pathlib import Path
import subprocess
import tempfile
import unittest


MOCK_COMMAND = r'''#!/usr/bin/python3
import json, os, subprocess
from pathlib import Path
import sys
name = Path(sys.argv[0]).name
root = Path(os.environ['OOBE_TEST_ROOT'])
with (root / 'calls').open('a') as log:
    log.write(json.dumps([name, *sys.argv[1:]]) + '\n')
if name == os.environ.get('OOBE_TEST_FAIL'):
    sys.exit(1)
if name == 'id':
    user = sys.argv[-1]
    existing = {'root', 'nizhosetup', 'daemon'}
    existing.update((root / 'accounts').read_text().splitlines())
    sys.exit(0 if user in existing else 1)
if name == 'useradd':
    marker = root / 'var/lib/nizho-oobe-partial'
    with (root / 'marker-at-useradd').open('a') as seen:
        seen.write(marker.read_text() if marker.exists() else 'absent\n')
    with (root / 'accounts').open('a') as accounts:
        accounts.write(sys.argv[-1] + '\n')
if name == 'chpasswd':
    (root / 'password-input').write_text(sys.stdin.read())
if name == 'runuser':
    assert sys.argv[1] == '-u' and sys.argv[3] == '--'
    assert sys.argv[2] in (root / 'accounts').read_text().splitlines()
    sys.exit(subprocess.run(sys.argv[4:], check=False).returncode)
'''


class ApplyTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix='nizho-oobe-test-')
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for name in ('run', 'etc/sudoers.d', 'var/lib', 'bin'):
            (self.root / name).mkdir(parents=True)
        (self.root / 'accounts').write_text('')
        for zone in ('UTC', 'Europe/Berlin', 'Asia/Kolkata', 'America/Argentina/Buenos_Aires', 'Etc/GMT+5'):
            fake = self.root / 'usr/share/zoneinfo' / zone
            fake.parent.mkdir(parents=True, exist_ok=True)
            fake.write_text('TZif')
        xkb = self.root / 'usr/share/X11/xkb/rules/evdev.lst'
        xkb.parent.mkdir(parents=True, exist_ok=True)
        xkb.write_text('! model\n  pc105  Generic 105-key PC\n\n! layout\n  us   English (US)\n  de   German\n'
                       '  in   Indian\n  fr   French\n  ru   Russian\n\n! variant\n  intl  us: English (US, intl.)\n  dvorak  us: English (Dvorak)\n')
        listed = self.root / 'usr/share/nizho/keyboards.tsv'
        listed.parent.mkdir(parents=True, exist_ok=True)
        listed.write_text('us\tus\t\tEnglish (US)\t\t\nde\tde\t\tGerman\t\t\nfr\tfr\t\tFrench\t\tshift\n')
        scheme = self.root / 'usr/share/color-schemes/Nizho.colors'
        scheme.parent.mkdir(parents=True, exist_ok=True)
        scheme.write_text('green-scheme')
        accents = self.root / 'usr/share/nizho/accents.list'
        accents.parent.mkdir(parents=True, exist_ok=True)
        accents.write_text((Path(__file__).resolve().parents[1] / 'nizho-shell/nizho-shell-common/accents.list').read_text())
        (self.root / 'etc/nizhod').mkdir()
        (self.root / 'etc/nizhod/nizhod.toml').write_text(
            'check_interval_secs = 60\n\n[dns]\nserver = "9.9.9.9"\n\n[hostname]\nname = "nizho"\n')
        (self.root / 'etc/sudoers.d/95-nizho-oobe').write_text('setup-only grant')
        source = Path(os.environ.get(
            'NIZHO_OOBE_HELPER_SOURCE',
            Path(__file__).resolve().parents[1] / 'system' / 'nizho-oobe-apply',
        )).read_text()
        for prefix in ('/run/', '/etc/', '/var/lib/', '/home/', '/usr/share/zoneinfo/', '/usr/share/color-schemes/', '/usr/share/nizho/', '/usr/share/X11/', '/usr/libexec/', '/usr/bin/nizho-'):
            source = source.replace(prefix, str(self.root) + prefix)
        self.helper = self.root / 'helper'
        self.helper.write_text(source)
        for name in ('id', 'useradd', 'chpasswd', 'chown', 'systemctl', 'runuser', 'vara', 'git', 'timedatectl', 'localectl', 'kwriteconfig6'):
            command = self.root / 'bin' / name
            command.write_text(MOCK_COMMAND)
            command.chmod(0o755)
        phone = self.root / 'usr/libexec/nizho-phone-link'
        phone.parent.mkdir(parents=True, exist_ok=True)
        phone.write_text(MOCK_COMMAND)
        phone.chmod(0o755)
        typing = self.root / 'usr/bin/nizho-typing'
        typing.parent.mkdir(parents=True, exist_ok=True)
        typing.write_text(MOCK_COMMAND)
        typing.chmod(0o755)
        self.env = dict(os.environ, OOBE_TEST_ROOT=str(self.root))
        self.env['PATH'] = str(self.root / 'bin') + os.pathsep + '/usr/bin:/bin'

    def run_helper(self, user='alice', autologin='1', password='test-password\n', look=None, dev=None, host=None, zone=None,
                   accent=None, locale=None, keyboard=None, phone=None, typing=None):
        args = ['bash', str(self.helper), user, autologin]
        later = (host, dev, zone, accent, locale, keyboard, phone, typing)
        if look is None and any(a is not None for a in later):
            look = 'dark'          # later arguments are positional: the look must come first
        if look is not None:
            args.append(look)
        if any(a is not None for a in later):
            args.append(host or 'nizho')
        if dev is not None:
            args.extend(dev)
        elif any(a is not None for a in (zone, accent, locale, keyboard, phone, typing)):
            args.extend(['', '', ''])      # no version control, then the time zone
        if any(a is not None for a in (zone, accent, locale, keyboard, phone, typing)):
            args.append(zone or '')
        if any(a is not None for a in (accent, locale, keyboard, phone, typing)):
            args.append(accent or 'green')
        if any(a is not None for a in (locale, keyboard, phone, typing)):
            args.append(locale or '')
        if any(a is not None for a in (keyboard, phone, typing)):
            args.append(keyboard or '')
        if any(a is not None for a in (phone, typing)):
            args.append(phone or '')
        if typing is not None:
            args.append(typing)
        return subprocess.run(
            args, input=password,
            text=True, capture_output=True, env=self.env, timeout=5,
        )

    def assert_no_account_changes(self):
        self.assertEqual((self.root / 'accounts').read_text(), '')
        self.assertFalse((self.root / 'password-input').exists())
        self.assertFalse((self.root / 'var/lib/nizho-firstboot-done').exists())

    def test_rejects_root_and_setup_accounts(self):
        for user in ('root', 'nizhosetup', 'daemon'):
            with self.subTest(user=user):
                self.assertNotEqual(self.run_helper(user=user).returncode, 0)
                self.assert_no_account_changes()

    def test_rejects_existing_regular_account(self):
        (self.root / 'accounts').write_text('alice\n')
        self.assertNotEqual(self.run_helper().returncode, 0)
        self.assertFalse((self.root / 'password-input').exists())

    def test_rejects_multiline_and_invalid_usernames(self):
        for user in ('alice\nroot', 'alice:root', '-root', 'Alice', 'a' * 32, ''):
            with self.subTest(user=user):
                self.assertNotEqual(self.run_helper(user=user).returncode, 0)
                self.assert_no_account_changes()

    def test_rejects_bad_autologin_flag(self):
        for flag in ('', 'yes', '2', '1\n0'):
            with self.subTest(flag=flag):
                self.assertNotEqual(self.run_helper(autologin=flag).returncode, 0)
                self.assert_no_account_changes()

    def test_rejects_missing_and_short_passwords_before_creation(self):
        for password in ('', '\n', 'short\n'):
            with self.subTest(password=password):
                self.assertNotEqual(self.run_helper(password=password).returncode, 0)
                self.assert_no_account_changes()

    def test_rejects_completed_setup(self):
        (self.root / 'var/lib/nizho-firstboot-done').touch()
        self.assertNotEqual(self.run_helper().returncode, 0)
        self.assertEqual((self.root / 'accounts').read_text(), '')
        self.assertFalse((self.root / 'password-input').exists())

    def test_rejects_concurrent_setup(self):
        with (self.root / 'run/nizho-oobe.lock').open('w') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            self.assertNotEqual(self.run_helper().returncode, 0)
            self.assert_no_account_changes()

    def test_creates_account_and_revokes_setup_privileges(self):
        result = self.run_helper(password='pass:with\\characters\n')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / 'accounts').read_text(), 'alice\n')
        self.assertEqual((self.root / 'password-input').read_text(), 'alice:pass:with\\characters\n')
        self.assertTrue((self.root / 'var/lib/nizho-firstboot-done').exists())
        self.assertFalse((self.root / 'etc/sudoers.d/95-nizho-oobe').exists())
        # Relogin=false: SDDM shows the login screen after Log out.
        self.assertEqual((self.root / 'etc/sddm.conf.d/20-autologin.conf').read_text(),
                         '[Autologin]\nUser=alice\nSession=plasma.desktop\nRelogin=false\n')
        self.assertNotEqual(self.run_helper().returncode, 0)

    def test_autologin_off_removes_previous_config(self):
        config = self.root / 'etc/sddm.conf.d/20-autologin.conf'
        config.parent.mkdir()
        config.write_text('old config')
        result = self.run_helper(autologin='0')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse(config.exists())

    def test_new_look_is_written_through_the_unprivileged_account(self):
        result = self.run_helper(look='light')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / 'home/alice/.config/nizho-look').read_text(), 'light\n')
        import json
        calls = [json.loads(line) for line in (self.root / 'calls').read_text().splitlines()]
        writes = [call for call in calls if call[0] == 'runuser']
        self.assertEqual(len(writes), 1)
        self.assertEqual(writes[0][1:4], ['-u', 'alice', '--'])
        self.assertNotIn('test-password', str(writes))

    def test_light_look_selects_the_light_login_theme(self):
        self.assertEqual(self.run_helper(look='light').returncode, 0)
        theme = self.root / 'etc/sddm.conf.d/30-nizho-theme.conf'
        self.assertEqual(theme.read_text(), '[Theme]\nCurrent=nizho-light\n')

    def test_dark_look_keeps_the_image_login_theme(self):
        self.assertEqual(self.run_helper(look='dark').returncode, 0)
        self.assertFalse((self.root / 'etc/sddm.conf.d/30-nizho-theme.conf').exists())

    def test_legacy_caller_defaults_to_dark(self):
        self.assertEqual(self.run_helper().returncode, 0)
        self.assertEqual((self.root / 'home/alice/.config/nizho-look').read_text(), 'dark\n')

    def test_invalid_look_is_rejected_before_account_creation(self):
        for look in ['', 'blue', '../dark', 'light\ndark']:
            # An omitted argument defaults to dark; an explicit empty argument
            # follows the helper's current defaulting convention too.
            if not look:
                continue
            self.assertNotEqual(self.run_helper(look=look).returncode, 0)
            self.assert_no_account_changes()

    def test_failed_unprivileged_write_does_not_complete_setup(self):
        self.env['OOBE_TEST_FAIL'] = 'runuser'
        self.assertNotEqual(self.run_helper(look='light').returncode, 0)
        self.assertFalse((self.root / 'var/lib/nizho-firstboot-done').exists())
        self.assertFalse((self.root / 'home/alice/.config/nizho-look').exists())
        self.assertTrue((self.root / 'etc/sudoers.d/95-nizho-oobe').exists())

    def test_user_creation_failure_does_not_set_password_or_finish(self):
        self.env['OOBE_TEST_FAIL'] = 'useradd'
        self.assertNotEqual(self.run_helper().returncode, 0)
        self.assert_no_account_changes()

    # Interrupted setup. /var/lib/nizho-oobe-partial names the account this
    # helper is creating; only that account may be continued.
    def marker(self):
        return self.root / 'var/lib/nizho-oobe-partial'

    def sudo_rule(self):
        return self.root / 'etc/sudoers.d/95-nizho-oobe'

    def test_the_marker_is_written_before_useradd_and_removed_on_success(self):
        result = self.run_helper()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / 'marker-at-useradd').read_text(), 'alice\n')
        self.assertFalse(self.marker().exists())
        self.assertFalse(Path(str(self.marker()) + '.new').exists())
        self.assertFalse(self.sudo_rule().exists())

    def test_a_crash_after_useradd_leaves_a_private_marker_and_the_sudo_rule(self):
        self.env['OOBE_TEST_FAIL'] = 'runuser'
        self.assertNotEqual(self.run_helper().returncode, 0)
        self.assertEqual((self.root / 'accounts').read_text(), 'alice\n')
        self.assertEqual(self.marker().read_text(), 'alice\n')
        self.assertEqual(self.marker().stat().st_mode & 0o777, 0o600)
        self.assertTrue(self.sudo_rule().exists())
        self.assertFalse((self.root / 'var/lib/nizho-firstboot-done').exists())

    def test_setup_continues_after_a_crash_after_useradd(self):
        for failing in ('chpasswd', 'runuser', 'systemctl'):
            with self.subTest(failing=failing):
                self.setUp()
                self.env['OOBE_TEST_FAIL'] = failing
                self.assertNotEqual(self.run_helper(password='first-password\n').returncode, 0)
                self.assertTrue(self.sudo_rule().exists())
                self.env.pop('OOBE_TEST_FAIL')
                result = self.run_helper(password='second-password\n')
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn('continuing the interrupted setup', result.stderr)
                # The account is made once and gets the password from the run that finished.
                self.assertEqual((self.root / 'accounts').read_text(), 'alice\n')
                self.assertEqual(len(self.calls_to('useradd')), 1)
                self.assertEqual((self.root / 'password-input').read_text(), 'alice:second-password\n')
                self.assertEqual((self.root / 'home/alice/.config/nizho-look').read_text(), 'dark\n')
                self.assertTrue((self.root / 'var/lib/nizho-firstboot-done').exists())
                self.assertFalse(self.marker().exists())
                self.assertFalse(self.sudo_rule().exists())

    def test_a_continued_setup_undoes_choices_the_interrupted_run_made(self):
        self.env['OOBE_TEST_FAIL'] = 'systemctl'
        self.assertNotEqual(self.run_helper(look='light', host='laptop', accent='blue', phone='yes').returncode, 0)
        self.assertTrue(self.autostart().exists())
        self.env.pop('OOBE_TEST_FAIL')
        result = self.run_helper(look='dark', accent='green', phone='no')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(['nizho-phone-link', 'off'], self.calls_to('nizho-phone-link'))
        self.assertFalse(self.autostart().exists())
        self.assertIn('[hostname]\nname = "nizho"', (self.root / 'etc/nizhod/nizhod.toml').read_text())
        self.assertEqual((self.root / 'etc/sddm.conf.d/30-nizho-theme.conf').read_text(), '[Theme]\nCurrent=nizho\n')
        # The login screen's accent is put back to the chosen green (no theme copies any more).
        sddm = [c for c in self.written_settings() if any(a.endswith('var/lib/sddm/.config/kdeglobals') for a in c)]
        self.assertEqual(sddm[-2][-1], '77,180,145', sddm)

    def test_a_marker_for_another_half_made_account_refuses(self):
        (self.root / 'accounts').write_text('bob\n')
        self.marker().write_text('bob\n')
        self.marker().chmod(0o600)
        result = self.run_helper(user='alice')
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn("'bob'", result.stderr)
        self.assertEqual((self.root / 'accounts').read_text(), 'bob\n')
        self.assertFalse((self.root / 'password-input').exists())
        self.assertEqual(self.marker().read_text(), 'bob\n')
        self.assertTrue(self.sudo_rule().exists())

    def test_a_marker_for_another_user_never_adopts_this_account(self):
        (self.root / 'accounts').write_text('alice\n')
        self.marker().write_text('bob\n')
        self.marker().chmod(0o600)
        result = self.run_helper(user='alice')
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn('account already exists', result.stderr)
        self.assertFalse((self.root / 'password-input').exists())
        self.assertFalse((self.root / 'var/lib/nizho-firstboot-done').exists())
        self.assertTrue(self.sudo_rule().exists())

    def test_a_marker_from_a_run_that_made_no_account_is_replaced(self):
        self.marker().write_text('bob\n')
        self.marker().chmod(0o600)
        result = self.run_helper(user='alice')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / 'marker-at-useradd').read_text(), 'alice\n')
        self.assertFalse(self.marker().exists())

    def test_an_existing_account_without_a_marker_refuses(self):
        (self.root / 'accounts').write_text('alice\n')
        result = self.run_helper(user='alice')
        self.assertEqual(result.returncode, 2, result.stderr)
        self.assertIn('account already exists', result.stderr)
        self.assertFalse((self.root / 'password-input').exists())
        self.assertEqual(self.calls_to('useradd'), [])
        self.assertEqual(self.calls_to('runuser'), [])
        self.assertFalse(self.marker().exists())
        self.assertTrue(self.sudo_rule().exists())

    def test_a_damaged_marker_stops_setup(self):
        target = self.root / 'elsewhere'
        target.write_text('alice\n')
        for damage in ('symlink', 'directory', 'two lines', 'bad name', 'empty'):
            with self.subTest(damage=damage):
                self.setUp()
                (self.root / 'accounts').write_text('alice\n')
                if damage == 'symlink':
                    self.marker().symlink_to(target)
                elif damage == 'directory':
                    self.marker().mkdir()
                else:
                    self.marker().write_text({'two lines': 'alice\nalice\n', 'bad name': 'Alice\n', 'empty': ''}[damage])
                result = self.run_helper(user='alice')
                self.assertEqual(result.returncode, 1, result.stderr)
                self.assertIn('setup cannot continue', result.stderr)
                self.assertFalse((self.root / 'password-input').exists())
                self.assertTrue(self.sudo_rule().exists())

    def test_a_failed_useradd_removes_the_marker_and_keeps_the_sudo_rule(self):
        self.env['OOBE_TEST_FAIL'] = 'useradd'
        self.assertEqual(self.run_helper().returncode, 1)
        self.assertFalse(self.marker().exists())
        self.assertTrue(self.sudo_rule().exists())

    def test_the_done_flag_means_nothing_runs_even_with_a_marker(self):
        (self.root / 'accounts').write_text('alice\n')
        self.marker().write_text('alice\n')
        self.marker().chmod(0o600)
        (self.root / 'var/lib/nizho-firstboot-done').touch()
        result = self.run_helper(user='alice')
        self.assertEqual(result.returncode, 1, result.stderr)
        self.assertIn('already complete', result.stderr)
        self.assertFalse((self.root / 'calls').exists())
        self.assertEqual(self.marker().read_text(), 'alice\n')
        self.assertTrue(self.sudo_rule().exists())

    def test_failed_desktop_configuration_keeps_setup_incomplete(self):
        self.env['OOBE_TEST_FAIL'] = 'systemctl'
        self.assertNotEqual(self.run_helper().returncode, 0)
        self.assertFalse((self.root / 'var/lib/nizho-firstboot-done').exists())
        self.assertTrue((self.root / 'etc/sudoers.d/95-nizho-oobe').exists())


    def calls(self):
        import json
        path = self.root / 'calls'
        return [json.loads(l) for l in path.read_text().splitlines()] if path.exists() else []

    def test_version_control_is_set_up_as_the_new_account(self):
        result = self.run_helper(look='dark', dev=['vara,git', 'Alice Example', 'alice@example.org'])
        self.assertEqual(result.returncode, 0, result.stderr)
        home = str(self.root / 'home/alice')
        tool_calls = [c for c in self.calls() if c[0] == 'runuser' and c[4:5] == ['env']]
        expected_env = ['env', '--chdir=' + home, 'HOME=' + home, 'XDG_CONFIG_HOME=' + home + '/.config']
        self.assertEqual(tool_calls, [
            ['runuser', '-u', 'alice', '--', *expected_env, 'vara', 'identity', 'set', '--default',
             '--name', 'Alice Example', '--email', 'alice@example.org'],
            ['runuser', '-u', 'alice', '--', *expected_env, 'git', 'config', '--global', 'user.name', 'Alice Example'],
            ['runuser', '-u', 'alice', '--', *expected_env, 'git', 'config', '--global', 'user.email', 'alice@example.org'],
        ])
        self.assertTrue((self.root / 'var/lib/nizho-firstboot-done').exists())

    def test_without_version_control_no_tool_runs(self):
        result = self.run_helper(look='dark')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertFalse([c for c in self.calls() if c[0] in ('vara', 'git')])

    def test_only_git_when_only_git_is_chosen(self):
        result = self.run_helper(look='light', dev=['git', 'Alice', 'a@b.c'])
        self.assertEqual(result.returncode, 0, result.stderr)
        names = [c[0] for c in self.calls()]
        self.assertIn('git', names)
        self.assertNotIn('vara', names)

    def test_bad_version_control_input_is_rejected_before_account_creation(self):
        for dev in (['svn', 'Alice', 'a@b.c'], ['vara', '', 'a@b.c'], ['vara', 'Alice', 'not-an-email'],
                    ['vara', 'Ali\nce', 'a@b.c'], ['vara', 'Alice', 'a b@c.d'], ['vara;git', 'Alice', 'a@b.c']):
            with self.subTest(dev=dev):
                result = self.run_helper(look='dark', dev=dev)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assert_no_account_changes()

    def test_partial_version_control_arguments_are_rejected(self):
        result = self.run_helper(look='dark', dev=['vara', 'Alice'])
        self.assertEqual(result.returncode, 2)
        self.assert_no_account_changes()

    def test_failed_tool_setup_still_finishes_the_account(self):
        self.env['OOBE_TEST_FAIL'] = 'vara'
        result = self.run_helper(look='dark', dev=['vara', 'Alice', 'a@b.c'])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('could not set the VARA identity', result.stderr)
        self.assertTrue((self.root / 'var/lib/nizho-firstboot-done').exists())

    def test_a_chosen_computer_name_goes_into_nizhods_settings(self):
        result = self.run_helper(look='dark', host='ram-pc')
        self.assertEqual(result.returncode, 0, result.stderr)
        toml = (self.root / 'etc/nizhod/nizhod.toml').read_text()
        self.assertIn('[hostname]\nname = "ram-pc"', toml)
        self.assertIn('server = "9.9.9.9"', toml)

    def test_the_default_computer_name_leaves_nizhods_settings_alone(self):
        before = (self.root / 'etc/nizhod/nizhod.toml').read_text()
        self.assertEqual(self.run_helper(look='dark').returncode, 0)
        self.assertEqual((self.root / 'etc/nizhod/nizhod.toml').read_text(), before)

    def test_bad_computer_names_are_rejected_before_account_creation(self):
        for host in ('1abc', 'a-', 'Abc', 'my pc', 'a_b', 'b' * 31, 'a;rm', '-x'):
            with self.subTest(host=host):
                result = self.run_helper(look='dark', host=host)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assert_no_account_changes()
    def zone_calls(self):
        import json
        calls = [json.loads(line) for line in (self.root / 'calls').read_text().splitlines()]
        return [c for c in calls if c[0] == 'timedatectl']

    def calls_to(self, name):
        import json
        calls = [json.loads(line) for line in (self.root / 'calls').read_text().splitlines()]
        return [c for c in calls if c[0] == name]

    def test_a_chosen_language_is_set_for_the_whole_system(self):
        result = self.run_helper(look='dark', locale='ta_IN.UTF-8')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls_to('localectl'), [['localectl', 'set-locale', 'LANG=ta_IN.UTF-8']])

    def test_a_chosen_keyboard_is_set_for_the_login_screen_and_for_the_user(self):
        result = self.run_helper(look='dark', keyboard='de')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(['localectl', 'set-x11-keymap', 'de'], self.calls_to('localectl'))
        writes = [c for c in self.calls_to('kwriteconfig6') if any(a.endswith('/.config/kxkbrc') for a in c)]
        keys = {c[c.index('--key') + 1]: c[-1] for c in writes}
        self.assertEqual(keys.get('LayoutList'), 'de')
        self.assertEqual(keys.get('Use'), 'true')

    def test_language_and_keyboard_come_with_the_zone_and_the_accent(self):
        result = self.run_helper(look='dark', zone='Europe/Berlin', accent='blue', locale='de_DE.UTF-8', keyboard='de')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.zone_calls(), [['timedatectl', 'set-timezone', 'Europe/Berlin']])
        self.assertFalse((self.root / 'home/alice/.config/nizho-accent').exists())
        self.assertIn(['localectl', 'set-locale', 'LANG=de_DE.UTF-8'], self.calls_to('localectl'))
        self.assertIn(['localectl', 'set-x11-keymap', 'de'], self.calls_to('localectl'))

    def test_a_bad_language_is_refused_before_any_change(self):
        for bad in ('en_US', 'ta_IN.UTF-8; reboot', '../etc/passwd', 'EN_us.UTF-8', 'C', 'ta_IN.UTF-8 ', '-x.UTF-8'):
            with self.subTest(locale=bad):
                result = self.run_helper(look='dark', locale=bad)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assert_no_account_changes()

    def keyboard_set(self, keyboard):
        """(what localectl was told, the layout keys of the new account)"""
        self.temp.cleanup()
        self.setUp()
        result = self.run_helper(look='dark', keyboard=keyboard)
        self.assertEqual(result.returncode, 0, result.stderr)
        writes = [c for c in self.calls_to('kwriteconfig6') if any(a.endswith('/.config/kxkbrc') for a in c)]
        told = [c[2:] for c in self.calls_to('localectl') if c[1] == 'set-x11-keymap']
        return told[-1], {c[c.index('--key') + 1]: c[-1] for c in writes if '--delete' not in c}

    def test_a_keyboard_without_latin_letters_comes_second(self):
        # The password was typed with the first one. The sign-in, the lock screen and the desktop start with it.
        both = 'grp:alt_shift_toggle'
        for keyboard, layouts, variants in (('de,ru', 'de,ru', ','), ('us(dvorak),ru', 'us,ru', 'dvorak,'), ('ru', 'us,ru', ',')):
            with self.subTest(keyboard=keyboard):
                told, keys = self.keyboard_set(keyboard)
                self.assertEqual(told, [layouts, '', variants, both])
                self.assertEqual((keys['LayoutList'], keys['VariantList'], keys['Options'], keys['ResetOldOptions']), (layouts, variants, both, 'true'))

    def test_a_variant_is_handed_on(self):
        told, keys = self.keyboard_set('us(dvorak)')
        self.assertEqual(told, ['us', '', 'dvorak'])
        self.assertEqual((keys['LayoutList'], keys['VariantList']), ('us', 'dvorak'))
        self.assertNotIn('Options', keys)
        # A setup that goes on with another keyboard leaves nothing of the first one.
        removed = [c for c in self.calls_to('kwriteconfig6') if '--delete' in c and any(a.endswith('/.config/kxkbrc') for a in c)]
        self.assertEqual([c[c.index('--key') + 1] for c in removed], ['ResetOldOptions', 'Options'])

    def test_a_keyboard_the_system_does_not_list_is_refused(self):
        for bad in ('us(zz)', 'de(dvorak)', 'us,ru,de', 'us,', ',ru', 'us(dvorak', 'us,zz', 'zz', 'de;reboot', '../us', 'US', 'de us', '-us'):
            with self.subTest(keyboard=bad):
                result = self.run_helper(look='dark', keyboard=bad)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assert_no_account_changes()

    def test_leaving_language_and_keyboard_out_changes_nothing(self):
        result = self.run_helper(look='dark', zone='Europe/Berlin')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls_to('localectl'), [])

    def test_a_failing_localectl_does_not_stop_the_account_being_made(self):
        self.env['OOBE_TEST_FAIL'] = 'localectl'
        result = self.run_helper(look='dark', locale='ta_IN.UTF-8', keyboard='de')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('warning', result.stderr)
        self.assertTrue((self.root / 'var/lib/nizho-firstboot-done').exists())

    def typing_calls(self):
        return [c[1:] for c in self.calls_to('nizho-typing')]

    def test_a_typing_choice_is_set_up_as_the_new_account(self):
        for choice in ('ta-sound', 'ta-tamil99', 'hi-sound', 'hi-inscript'):
            with self.subTest(typing=choice):
                self.setUp()
                result = self.run_helper(locale='ta_IN.UTF-8', keyboard='us', typing=choice)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(self.typing_calls(), [[choice]])
                runs = [c for c in self.calls_to('runuser') if any(a.endswith('nizho-typing') for a in c)]
                self.assertEqual(runs[0][1:4], ['-u', 'alice', '--'])

    def test_no_typing_choice_runs_nothing(self):
        result = self.run_helper(locale='ta_IN.UTF-8', typing='')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.typing_calls(), [])

    def test_an_unknown_typing_choice_is_refused_before_any_change(self):
        for bad in ('off', 'ta', 'ta-sound;reboot', '../ta-sound', 'TA-SOUND'):
            with self.subTest(typing=bad):
                result = self.run_helper(typing=bad)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assert_no_account_changes()

    def test_failed_typing_setup_still_finishes_the_account(self):
        self.env['OOBE_TEST_FAIL'] = 'nizho-typing'
        result = self.run_helper(typing='ta-sound')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('warning', result.stderr)
        self.assertTrue((self.root / 'var/lib/nizho-firstboot-done').exists())

    def test_fourteen_arguments_are_one_too_many(self):
        result = subprocess.run(['bash', str(self.helper), 'alice', '1', 'dark', 'nizho', '', '', '', '', 'green', 'ta_IN.UTF-8', 'de', 'no', 'ta-sound', 'extra'],
                                input='x\n', text=True, capture_output=True, env=self.env, timeout=5)
        self.assertEqual(result.returncode, 2)
        self.assert_no_account_changes()

    def test_a_chosen_time_zone_is_set(self):
        result = self.run_helper(look='dark', zone='Europe/Berlin')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.zone_calls(), [['timedatectl', 'set-timezone', 'Europe/Berlin']])

    def test_deeper_and_signed_zone_names_are_accepted(self):
        for zone in ('America/Argentina/Buenos_Aires', 'Etc/GMT+5', 'UTC'):
            with self.subTest(zone=zone):
                self.setUp()
                self.assertEqual(self.run_helper(zone=zone).returncode, 0)
                self.assertEqual(self.zone_calls(), [['timedatectl', 'set-timezone', zone]])

    def test_a_time_zone_chosen_with_version_control_is_set_after_it(self):
        result = self.run_helper(host='nizho', dev=('git', 'Alice', 'alice@example.com'), zone='Asia/Kolkata')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.zone_calls(), [['timedatectl', 'set-timezone', 'Asia/Kolkata']])

    def test_without_a_time_zone_the_image_zone_is_left_alone(self):
        self.assertEqual(self.run_helper().returncode, 0)
        self.assertEqual(self.zone_calls(), [])

    def test_bad_time_zones_are_rejected_before_account_creation(self):
        for zone in ('../etc/passwd', 'Europe/../Berlin', '/etc/passwd', 'Europe/Nowhere', 'Europe/Berlin\nUTC',
                     'Europe/Berlin; reboot', 'a/b/c/d', 'Europe//Berlin', '$(id)', 'Europe/Berlin ', '.'):
            with self.subTest(zone=zone):
                self.setUp()
                self.assertNotEqual(self.run_helper(zone=zone).returncode, 0)
                self.assert_no_account_changes()
                self.assertFalse((self.root / 'calls').exists() and self.zone_calls())

    def test_failed_time_zone_change_does_not_stop_the_account(self):
        self.env['OOBE_TEST_FAIL'] = 'timedatectl'
        result = self.run_helper(zone='Europe/Berlin')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.root / 'accounts').read_text(), 'alice\n')
        self.assertTrue((self.root / 'var/lib/nizho-firstboot-done').exists())
    def written_settings(self):
        import json
        calls = [json.loads(line) for line in (self.root / 'calls').read_text().splitlines()]
        return [c for c in calls if c[0] == 'kwriteconfig6']

    PRESETS = {'green': '77,180,145', 'teal': '5,167,167', 'blue': '84,151,217', 'indigo': '132,137,218',
               'purple': '174,123,197', 'pink': '203,113,150', 'red': '210,115,108', 'orange': '202,125,68'}

    def test_every_preset_is_accepted_and_written_over_the_base_scheme(self):
        for name, rgb in self.PRESETS.items():
            for look, scheme, wall in (('dark', 'Nizho', 'Nizho-Dark'), ('light', 'NizhoLight', 'Nizho-Light')):
                with self.subTest(accent=name, look=look):
                    self.setUp()
                    result = self.run_helper(look=look, accent=name)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    flat = [' '.join(c) for c in self.written_settings()]
                    self.assertTrue(any(c.endswith('--key ColorScheme ' + scheme) for c in flat), flat)
                    self.assertTrue(any(c.endswith('--key AccentColor ' + rgb) and '/home/alice/' in c for c in flat), flat)
                    self.assertTrue(any('/home/alice/' in c and c.endswith('--key accentColorFromWallpaper false') for c in flat), flat)
                    self.assertTrue(any(c.endswith('--key defaultWallpaperTheme ' + wall) for c in flat), flat)
                    self.assertFalse(any('Blue' in c for c in flat), flat)
                    self.assertFalse((self.root / 'home/alice/.config/nizho-accent').exists())

    def test_green_is_the_default_accent(self):
        self.assertEqual(self.run_helper(look='dark').returncode, 0)
        flat = [' '.join(c) for c in self.written_settings()]
        self.assertTrue(any('/home/alice/' in c and c.endswith('--key AccentColor 77,180,145') for c in flat), flat)

    def test_a_bad_accent_is_rejected_before_account_creation(self):
        for accent in ('gray', 'Blue', 'blue\nreboot', 'blue;id', '$(id)', ' blue', 'blue ', '#5497d9', '77,180,145', '../x'):
            with self.subTest(accent=accent):
                self.setUp()
                result = self.run_helper(accent=accent)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assert_no_account_changes()

    def test_a_missing_accent_list_refuses_every_accent(self):
        (self.root / 'usr/share/nizho/accents.list').unlink()
        self.assertEqual(self.run_helper(accent='green').returncode, 2)
        self.assert_no_account_changes()

    def test_accent_and_time_zone_can_be_given_together(self):
        result = self.run_helper(look='dark', zone='Europe/Berlin', accent='purple')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.zone_calls(), [['timedatectl', 'set-timezone', 'Europe/Berlin']])

    def test_the_login_screen_gets_the_chosen_accent_not_a_theme_copy(self):
        result = self.run_helper(look='dark', accent='teal')
        self.assertEqual(result.returncode, 0, result.stderr)
        sddm = [c for c in self.written_settings() if any(a.endswith('var/lib/sddm/.config/kdeglobals') for a in c)]
        self.assertEqual([c[-1] for c in sddm], ['5,167,167', 'false'], sddm)
        # The file is seeded from the Nizho scheme when the image has none yet.
        self.assertEqual((self.root / 'var/lib/sddm/.config/kdeglobals').read_text(), 'green-scheme')
        self.assertIn(['chown', 'sddm:sddm', str(self.root / 'var/lib/sddm/.config'),
                       str(self.root / 'var/lib/sddm/.config/kdeglobals')], self.calls_to('chown'))

    def login_theme(self, look, accent):
        self.assertEqual(self.run_helper(look=look, accent=accent).returncode, 0)
        return (self.root / 'etc/sddm.conf.d/30-nizho-theme.conf').read_text()

    def test_no_accent_selects_a_themed_login_copy_any_more(self):
        self.assertEqual(self.login_theme('light', 'blue'), '[Theme]\nCurrent=nizho-light\n')
        self.setUp()
        self.assertEqual(self.run_helper(look='dark', accent='orange').returncode, 0)
        self.assertFalse((self.root / 'etc/sddm.conf.d/30-nizho-theme.conf').exists())

    def test_a_failing_sddm_write_does_not_stop_the_account(self):
        (self.root / 'usr/share/color-schemes/Nizho.colors').unlink()
        result = self.run_helper(look='dark', accent='blue')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('could not give the login screen the chosen accent', result.stderr)
        self.assertTrue((self.root / 'var/lib/nizho-firstboot-done').exists())

    def autostart(self, user='alice'):
        return self.root / 'home' / user / '.config/autostart/org.kde.kdeconnect.daemon.desktop'

    def test_phone_link_defaults_to_no_when_the_argument_is_missing(self):
        result = self.run_helper(look='dark', keyboard='de')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls_to('nizho-phone-link'), [])
        self.assertFalse(self.autostart().exists())

    def test_the_old_calling_convention_still_works_and_links_nothing(self):
        result = self.run_helper()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls_to('nizho-phone-link'), [])
        self.assertTrue((self.root / 'var/lib/nizho-firstboot-done').exists())

    def check_no_link(self, answer):
        result = self.run_helper(phone=answer)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls_to('nizho-phone-link'), [])
        self.assertFalse(self.autostart().exists())

    def test_an_empty_answer_links_nothing(self):
        self.check_no_link('')

    def test_a_no_answer_links_nothing(self):
        self.check_no_link('no')

    def test_yes_opens_the_rule_and_starts_kde_connect_at_login(self):
        result = self.run_helper(phone='yes')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls_to('nizho-phone-link'), [['nizho-phone-link', 'on']])
        text = self.autostart().read_text()
        self.assertIn('Exec=/usr/bin/kdeconnectd', text)
        self.assertIn('Hidden=false', text)

    def test_yes_with_every_other_argument_given(self):
        result = self.run_helper(look='light', host='laptop', zone='Europe/Berlin', accent='blue',
                                 locale='de_DE.UTF-8', keyboard='de', phone='yes')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls_to('nizho-phone-link'), [['nizho-phone-link', 'on']])
        self.assertTrue(self.autostart().exists())

    def test_a_failed_rule_does_not_stop_the_account_and_writes_no_autostart(self):
        self.env['OOBE_TEST_FAIL'] = 'nizho-phone-link'
        result = self.run_helper(phone='yes')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn('could not link your phone', result.stderr)
        self.assertFalse(self.autostart().exists())
        self.assertTrue((self.root / 'var/lib/nizho-firstboot-done').exists())

    def test_anything_but_yes_or_no_is_refused_before_the_account_is_made(self):
        for answer in ('YES', 'true', '1', 'yes;reboot', 'y'):
            with self.subTest(answer=answer):
                self.assertNotEqual(self.run_helper(phone=answer).returncode, 0)
                self.assert_no_account_changes()
                self.assertEqual(self.calls_to('nizho-phone-link') if (self.root / 'calls').exists() else [], [])

    def test_too_many_arguments_are_refused(self):
        args = ['bash', str(self.helper), 'alice', '1', 'dark', 'nizho', '', '', '', '', 'green', '', '', 'yes', 'extra']
        result = subprocess.run(args, input='test-password\n', text=True, capture_output=True, env=self.env, timeout=5)
        self.assertNotEqual(result.returncode, 0)
        self.assert_no_account_changes()


APPLY_LOOK_MOCK = r'''#!/usr/bin/python3
import json, os, subprocess, sys
from pathlib import Path
name = Path(sys.argv[0]).name
root = Path(os.environ['OOBE_TEST_ROOT'])
with (root / 'calls').open('a') as log:
    log.write(json.dumps([name, *sys.argv[1:]]) + '\n')
store_path = root / 'store.json'
store = json.loads(store_path.read_text()) if store_path.exists() else {}

def put(file, group, key, value):
    store.setdefault(Path(file).name, {}).setdefault(group, {})[key] = value
    store_path.write_text(json.dumps(store))

def drop(file, group, key):
    groups = store.get(Path(file).name, {})
    groups.get(group, {}).pop(key, None)
    if group in groups and not groups[group]:
        del groups[group]
    if Path(file).name in store and not groups:
        del store[Path(file).name]
    store_path.write_text(json.dumps(store))

def parse(argv):
    f, groups, key, rest = None, [], None, []
    it = iter(argv)
    for a in it:
        if a == '--file':
            f = next(it)
        elif a == '--group':
            groups.append(next(it))
        elif a == '--key':
            key = next(it)
        else:
            rest.append(a)
    return f, '/'.join(groups), key, rest

if name == 'kwriteconfig6':
    f, g, k, rest = parse(sys.argv[1:])
    if '--delete' in rest:
        drop(f, g, k)
    elif rest:
        put(f, g, k, rest[-1])
elif name == 'kreadconfig6':
    default = ''
    argv = sys.argv[1:]
    if '--default' in argv:
        i = argv.index('--default')
        default = argv[i + 1]
        del argv[i:i + 2]
    f, g, k, rest = parse(argv)
    print(store.get(Path(f).name, {}).get(g, {}).get(k, default))
elif name == 'dbus-send':
    print('   boolean true')
    # A Plasma script answers "nizho-ok" unless the test says Plasma isn't ready.
    if any('evaluateScript' in a for a in sys.argv) and not os.environ.get('PLASMA_NOT_READY'):
        js = [a for a in sys.argv if a.startswith('string:') and 'screenGeometry' in a]
        if js and os.environ.get('FAKE_SCREEN'):
            # Run the real script against a stand-in desktop of the given size and report what it did.
            w, h = os.environ['FAKE_SCREEN'].split('x')
            stub = ("var __adds = []; var __d = {widgets: function () { return []; }, addWidget: function (id, x, y, w, h) "
                    "{ __adds.push([id, x, y, w, h]); }}; function desktopForScreen() { return __d; } "
                    "function screenGeometry() { return {width: %s, height: %s}; } var __out = ''; "
                    "function print(s) { __out = s; }\n" % (w, h))
            tail = "\nrequire('fs').writeFileSync(process.env.FAKE_ADDS, JSON.stringify(__adds)); console.log(__out);"
            r = subprocess.run(['node', '-e', stub + js[0][len('string:'):] + tail], capture_output=True, text=True)
            print('   string "%s"' % r.stdout.strip())
        else:
            moved = 'moved=%s;' % os.environ.get('NIZHO_CLOCKS', '0') if any('moved' in a for a in sys.argv) else ''
            print('   string "nizho-ok %s"' % moved)
elif name == os.environ.get('FAILS'):
    sys.exit(255)
elif name == 'plasma-apply-colorscheme':
    if '--help' in sys.argv:
        print('Usage: plasma-apply-colorscheme [options] colorscheme')
        if os.environ.get('APPLY_HAS_ACCENT'):
            print('  --accent-color <color>  Sets the accent colour')
    elif os.environ.get('SCHEME_RESETS_ACCENT') and '--accent-color' not in sys.argv:
        put('kdeglobals', 'General', 'AccentColor', '77,180,145')
        put('kdeglobals', 'General', 'accentColorFromWallpaper', 'false')
'''


class ApplyLookTests(unittest.TestCase):
    """system/nizho-apply-look with a fake kwriteconfig6/kreadconfig6 backed by a JSON store."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix='nizho-look-test-')
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        (self.root / 'bin').mkdir()
        (self.root / 'home/alice/.config').mkdir(parents=True)
        accents = self.root / 'usr/share/nizho/accents.list'
        accents.parent.mkdir(parents=True)
        accents.write_text((Path(__file__).resolve().parents[1] / 'nizho-shell/nizho-shell-common/accents.list').read_text())
        source = (Path(__file__).resolve().parents[1] / 'system' / 'nizho-apply-look').read_text()
        for prefix in ('/usr/share/nizho/', '/usr/share/wallpapers/', '/usr/libexec/', '/usr/lib/'):
            source = source.replace(prefix, str(self.root) + prefix)
        for pkg in ('Nizho-Light', 'Nizho-Dark', 'Nizho-Dot-Light', 'Nizho-Dot-Dark'):
            (self.root / 'usr/share/wallpapers' / pkg / 'contents/images').mkdir(parents=True)
        self.script = self.root / 'apply-look'
        self.script.write_text(source)
        for name in ('kwriteconfig6', 'kreadconfig6', 'plasma-apply-colorscheme', 'plasma-apply-desktoptheme',
                     'plasma-apply-wallpaperimage', 'systemctl', 'dbus-send', 'pkill', 'systemd-run'):
            command = self.root / 'bin' / name
            command.write_text(APPLY_LOOK_MOCK)
            command.chmod(0o755)
        # The Nizho style hands its wallpaper to nizho-wallpaper (the Ribbon that changes through the day).
        helper = self.root / 'usr/libexec/nizho-wallpaper'
        helper.parent.mkdir(parents=True, exist_ok=True)
        helper.write_text(APPLY_LOOK_MOCK)
        helper.chmod(0o755)
        self.env = dict(os.environ, OOBE_TEST_ROOT=str(self.root), HOME=str(self.root / 'home/alice'))
        self.env['PATH'] = str(self.root / 'bin') + os.pathsep + '/usr/bin:/bin'

    def seed(self, rgb, from_wallpaper):
        import json
        (self.root / 'store.json').write_text(json.dumps(
            {'kdeglobals': {'General': {'AccentColor': rgb, 'accentColorFromWallpaper': from_wallpaper}}}))

    def run_look(self, *args, **env):
        return subprocess.run(['bash', str(self.script), *args], text=True, capture_output=True,
                              env=dict(self.env, **env), timeout=10)

    def general(self):
        import json
        return json.loads((self.root / 'store.json').read_text())['kdeglobals']['General']

    def calls(self, name):
        import json
        return [c for c in (json.loads(line) for line in (self.root / 'calls').read_text().splitlines()) if c[0] == name]

    def icon_theme(self):
        import json
        return json.loads((self.root / 'store.json').read_text())['kdeglobals']['Icons']['Theme']

    def test_the_icon_theme_follows_style_and_look_including_coming_back_from_dot(self):
        steps = [('dot', 'light', 'Nizho-Dot'), ('dot', 'dark', 'Nizho-Dot-Dark'),
                 ('nizho', 'light', 'Nizho-Light'), ('dot', 'dark', 'Nizho-Dot-Dark'),
                 ('nizho', 'dark', 'Nizho'), ('dot', 'light', 'Nizho-Dot'), ('nizho', 'light', 'Nizho-Light')]
        for style, look, theme in steps:
            with self.subTest(style=style, look=look):
                self.assertEqual(self.run_look('--style', style, look).returncode, 0)
                self.assertEqual(self.icon_theme(), theme)

    def test_a_look_switch_without_an_accent_keeps_the_users_accent_and_wallpaper_flag(self):
        self.seed('210,115,108', 'true')
        result = self.run_look('dark')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.general()['AccentColor'], '210,115,108')
        self.assertEqual(self.general()['accentColorFromWallpaper'], 'true')
        self.assertIn(['plasma-apply-colorscheme', 'Nizho'], self.calls('plasma-apply-colorscheme'))

    def test_a_look_switch_puts_the_accent_back_if_applying_the_scheme_moved_it(self):
        self.seed('210,115,108', 'true')
        result = self.run_look('light', SCHEME_RESETS_ACCENT='1')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.general()['AccentColor'], '210,115,108')
        self.assertEqual(self.general()['accentColorFromWallpaper'], 'true')
        self.assertIn(['plasma-apply-colorscheme', 'NizhoLight'], self.calls('plasma-apply-colorscheme'))

    def test_a_look_switch_never_writes_the_accent_when_none_is_given(self):
        self.seed('210,115,108', 'true')
        self.assertEqual(self.run_look('dark').returncode, 0)
        writes = [' '.join(c) for c in self.calls('kwriteconfig6')]
        self.assertFalse(any('AccentColor' in w or 'accentColorFromWallpaper' in w for w in writes), writes)

    def test_a_preset_writes_its_rgb_and_turns_the_wallpaper_accent_off(self):
        self.seed('1,2,3', 'true')
        result = self.run_look('dark', 'purple')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.general()['AccentColor'], '174,123,197')
        self.assertEqual(self.general()['accentColorFromWallpaper'], 'false')
        # Always the base scheme, never a Blue one.
        self.assertEqual([c[1:] for c in self.calls('plasma-apply-colorscheme') if '--help' not in c], [['Nizho']])

    def test_a_hex_colour_is_accepted(self):
        self.assertEqual(self.run_look('light', '#E93A58').returncode, 0)
        self.assertEqual(self.general()['AccentColor'], '233,58,88')

    def test_every_listed_preset_is_accepted(self):
        for name, rgb in ApplyTests.PRESETS.items():
            with self.subTest(preset=name):
                self.assertEqual(self.run_look('dark', name).returncode, 0)
                self.assertEqual(self.general()['AccentColor'], rgb)

    def test_the_live_path_is_used_when_plasma_can_do_it(self):
        result = self.run_look('dark', 'teal', APPLY_HAS_ACCENT='1')
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn(['plasma-apply-colorscheme', '--accent-color', '#05a7a7'], self.calls('plasma-apply-colorscheme'))
        self.assertEqual(self.general()['AccentColor'], '5,167,167')

    def test_without_the_option_the_file_is_written_instead(self):
        self.assertEqual(self.run_look('dark', 'teal').returncode, 0)
        self.assertFalse(any('--accent-color' in c for c in self.calls('plasma-apply-colorscheme')))
        self.assertEqual(self.general()['AccentColor'], '5,167,167')

    def test_invalid_values_exit_2_and_change_nothing(self):
        for args in (['dark', 'gray'], ['dark', 'Blue'], ['dark', '#12345'], ['dark', '#gggggg'], ['dark', '77,180,145'],
                     ['dark', 'blue;id'], ['dark', '../x'], ['sepia'], [], ['dark', 'blue', 'extra']):
            with self.subTest(args=args):
                result = self.run_look(*args)
                self.assertEqual(result.returncode, 2, result.stderr)
        self.assertFalse((self.root / 'calls').exists())

    def test_the_old_accent_file_is_neither_read_nor_written(self):
        (self.root / 'home/alice/.config/nizho-accent').write_text('blue\n')
        self.assertEqual(self.run_look('dark').returncode, 0)
        self.assertEqual((self.root / 'home/alice/.config/nizho-accent').read_text(), 'blue\n')
        self.assertFalse(any('AccentColor' in ' '.join(c) for c in self.calls('kwriteconfig6')))
        self.run_look('dark', 'red')
        self.assertEqual(self.general()['AccentColor'], '210,115,108')
        self.assertEqual((self.root / 'home/alice/.config/nizho-accent').read_text(), 'blue\n')
        self.assertNotIn('Blue', ' '.join(' '.join(c) for c in self.calls('plasma-apply-colorscheme')))

    def test_the_icons_are_nizhos_even_when_the_icon_switcher_changes_nothing(self):
        import json
        # A home switched from ArkaOS: plasma-changeicons ran without error and left "Arka" (VM, 21 Dec).
        (self.root / 'store.json').write_text(json.dumps({'kdeglobals': {'Icons': {'Theme': 'Arka'}}}))
        changer = self.root / 'usr/libexec/plasma-changeicons'
        changer.parent.mkdir(parents=True, exist_ok=True)
        changer.write_text('#!/bin/sh\nexit 0\n')
        changer.chmod(0o755)
        for look, theme in (('dark', 'Nizho'), ('light', 'Nizho-Light')):
            with self.subTest(look=look):
                self.assertEqual(self.run_look(look).returncode, 0)
                store = json.loads((self.root / 'store.json').read_text())
                self.assertEqual(store['kdeglobals']['Icons']['Theme'], theme)


    def store(self):
        import json
        path = self.root / 'store.json'
        return json.loads(path.read_text()) if path.exists() else {}

    def wallpapers(self):
        return [c[1] for c in self.calls('plasma-apply-wallpaperimage')]

    def clock_script(self):
        scripts = [a for c in self.calls('dbus-send') for a in c if 'digitalclock' in a]
        self.assertEqual(len(scripts), 1, scripts)
        return scripts[0]

    def test_nizho_to_dot_to_nizho_leaves_the_settings_as_they_were(self):
        for seeded in (True, False):
            with self.subTest(accent_set=seeded):
                (self.root / 'store.json').unlink(missing_ok=True)
                if seeded:
                    self.seed('210,115,108', 'true')
                self.assertEqual(self.run_look('--style', 'nizho', 'dark').returncode, 0)
                before = self.store()
                result = self.run_look('--style', 'dot', 'dark')
                self.assertEqual(result.returncode, 0, result.stderr)
                # In Dot the accent is the mark colour (signal orange by default), then it all comes back.
                self.assertEqual(self.general()['AccentColor'], '240,90,36')
                self.assertEqual(self.run_look('--style', 'nizho', 'dark').returncode, 0)
                self.assertEqual(self.store(), before)
                self.assertFalse((self.root / 'home/alice/.config/nizho/accent-before-dot').exists())

    def test_the_dot_style_applies_its_schemes_and_the_mark_colour_as_the_accent(self):
        self.seed('210,115,108', 'true')
        for look, scheme in (('dark', 'NizhoDot'), ('light', 'NizhoDotLight')):
            with self.subTest(look=look):
                (self.root / 'calls').unlink(missing_ok=True)
                result = self.run_look('--style', 'dot', look, APPLY_HAS_ACCENT='1', SCHEME_RESETS_ACCENT='1')
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(['plasma-apply-colorscheme', scheme], self.calls('plasma-apply-colorscheme'))
                self.assertIn(['plasma-apply-colorscheme', '--accent-color', '#f05a24'], self.calls('plasma-apply-colorscheme'))
                self.assertEqual(self.general(), {'AccentColor': '240,90,36', 'accentColorFromWallpaper': 'false'})

    def test_the_dot_mark_colour_follows_the_choice_and_round_trips(self):
        self.seed('210,115,108', 'true')
        before = self.general()
        cfg = self.root / 'home/alice/.config/nizho'
        cfg.mkdir(parents=True, exist_ok=True)
        # nizho -> dot (default: signal orange)
        self.assertEqual(self.run_look('--style', 'dot', 'dark', APPLY_HAS_ACCENT='1').returncode, 0)
        self.assertEqual(self.general()['AccentColor'], '240,90,36')
        # dot/green: Nizho green, live and in the dock; the saved accent is still the user's own
        (cfg / 'dot-accent').write_text('green\n')
        (self.root / 'calls').unlink(missing_ok=True)
        self.assertEqual(self.run_look('dark', APPLY_HAS_ACCENT='1').returncode, 0)
        self.assertEqual(self.general()['AccentColor'], '77,180,145')
        self.assertIn(['plasma-apply-colorscheme', '--accent-color', '#4db491'], self.calls('plasma-apply-colorscheme'))
        self.assertEqual((cfg / 'accent-before-dot').read_text(), 'AccentColor=210,115,108\naccentColorFromWallpaper=true\n')
        # back to orange: the user's saved accent is untouched by either mark
        (cfg / 'dot-accent').write_text('orange\n')
        self.assertEqual(self.run_look('dark', APPLY_HAS_ACCENT='1').returncode, 0)
        self.assertEqual(self.general()['AccentColor'], '240,90,36')
        self.assertEqual((cfg / 'accent-before-dot').read_text(), 'AccentColor=210,115,108\naccentColorFromWallpaper=true\n')
        # dot -> nizho: the user's accent is restored exactly, whichever mark was on
        (cfg / 'dot-accent').write_text('green\n')
        self.assertEqual(self.run_look('dark', APPLY_HAS_ACCENT='1').returncode, 0)
        self.assertEqual(self.run_look('--style', 'nizho', 'dark', APPLY_HAS_ACCENT='1').returncode, 0)
        self.assertEqual(self.general(), before)
        self.assertFalse((cfg / 'accent-before-dot').exists())

    def test_an_unknown_dot_accent_value_is_signal_orange(self):
        cfg = self.root / 'home/alice/.config/nizho'
        cfg.mkdir(parents=True, exist_ok=True)
        (cfg / 'dot-accent').write_text('purple\n')
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        self.assertEqual(self.general()['AccentColor'], '240,90,36')

    def test_an_accent_given_in_the_dot_style_comes_back_in_the_nizho_style(self):
        self.seed('1,2,3', 'true')
        self.assertEqual(self.run_look('--style', 'dot', 'dark', 'purple').returncode, 0)
        self.assertEqual(self.general()['AccentColor'], '240,90,36')   # the mark colour, not the purple
        self.assertNotIn('--accent-color', [a for c in self.calls('plasma-apply-colorscheme') for a in c if a == '#ae7bc5'])
        self.assertEqual(self.run_look('--style', 'nizho', 'dark').returncode, 0)
        self.assertEqual(self.general()['AccentColor'], '174,123,197')
        self.assertEqual(self.general()['accentColorFromWallpaper'], 'false')

    def test_an_accent_picked_in_kde_while_in_the_dot_style_is_kept(self):
        import json
        self.seed('210,115,108', 'true')
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        store = self.store()
        store.setdefault('kdeglobals', {}).setdefault('General', {})['AccentColor'] = '1,2,3'
        (self.root / 'store.json').write_text(json.dumps(store))
        self.assertEqual(self.run_look('--style', 'nizho', 'dark').returncode, 0)
        self.assertEqual(self.general()['AccentColor'], '1,2,3')
        self.assertNotEqual(self.general().get('accentColorFromWallpaper'), 'true')
        self.assertFalse((self.root / 'home/alice/.config/nizho/accent-before-dot').exists())

    def wallpaper_calls(self):
        return [c for c in self.calls('nizho-wallpaper') if c[1:] != ['lock']]

    def test_the_dot_wallpapers_replace_the_nizho_ones_and_a_custom_wallpaper_stays(self):
        pkgs = self.root / 'usr/share/wallpapers'
        self.assertEqual(self.run_look('--style', 'dot', 'light').returncode, 0)
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        self.assertEqual(self.run_look('--style', 'nizho', 'dark').returncode, 0)
        # The Dot wallpapers go through nizho-wallpaper, which replaces only a Nizho wallpaper (or none).
        self.assertEqual(self.wallpapers(), [])
        self.assertEqual(self.wallpaper_calls(), [['nizho-wallpaper', 'apply-image', str(pkgs / 'Nizho-Dot-Light')],
                                                  ['nizho-wallpaper', 'apply-image', str(pkgs / 'Nizho-Dot-Dark')],
                                                  ['nizho-wallpaper', 'apply', 'dark']])
        custom = self.root / 'my-wallpaper.png'
        custom.write_text('x')
        (self.root / 'home/alice/.config/nizho').mkdir(parents=True, exist_ok=True)
        (self.root / 'home/alice/.config/nizho/wallpaper').write_text(str(custom) + '\n')
        for args in (('--style', 'dot', 'light'), ('--style', 'nizho', 'dark'), ('--style', 'dot', 'dark')):
            self.assertEqual(self.run_look(*args).returncode, 0)
        self.assertEqual(self.wallpapers(), [str(custom)] * 3)
        self.assertEqual(len(self.wallpaper_calls()), 3)   # the two Dot applies above and the first Nizho one

    def test_a_wallpaper_the_dot_style_set_is_swapped_when_leaving_it(self):
        (self.root / 'home/alice/.config/nizho').mkdir(parents=True, exist_ok=True)
        (self.root / 'home/alice/.config/nizho/wallpaper').write_text(str(self.root / 'usr/share/wallpapers/Nizho-Dot-Dark') + '\n')
        self.assertEqual(self.run_look('--style', 'nizho', 'dark').returncode, 0)
        self.assertEqual(self.wallpapers(), [])
        self.assertEqual(self.wallpaper_calls(), [['nizho-wallpaper', 'apply', 'dark']])

    def test_a_switch_that_did_not_go_through_says_so(self):
        # Settings shows "Couldn't switch the style completely" for this. The rest of the switch is still done.
        for style in ('nizho', 'dot'):
            for fails in ('plasma-apply-colorscheme', 'plasma-apply-desktoptheme'):
                with self.subTest(style=style, fails=fails):
                    self.assertEqual(self.run_look('--style', style, 'dark', FAILS=fails).returncode, 1)
                    self.assertEqual(self.wallpaper_calls()[-1][1], 'apply-image' if style == 'dot' else 'apply')
                    self.assertEqual(self.run_look('--style', style, 'dark').returncode, 0)

    def test_a_desktop_that_does_not_answer_is_a_failed_switch(self):
        quick = dict(PLASMA_NOT_READY='1', NIZHO_LOOK_TRIES='1')
        for style in ('nizho', 'dot', 'nizho'):
            with self.subTest(style=style):
                self.assertEqual(self.run_look('--style', style, 'dark', **quick).returncode, 1)
                self.assertEqual(self.run_look('--style', style, 'dark').returncode, 0)

    def test_every_tool_failing_is_a_failed_switch(self):
        for name in ('kwriteconfig6', 'kreadconfig6', 'plasma-apply-colorscheme', 'plasma-apply-desktoptheme', 'dbus-send'):
            (self.root / 'bin' / name).write_text('#!/bin/sh\nexit 1\n')
        self.assertEqual(self.run_look('--style', 'dot', 'dark', NIZHO_LOOK_TRIES='1').returncode, 1)

    def test_an_unknown_style_exits_2_and_changes_nothing(self):
        for args in (['--style', 'neon', 'dark'], ['--style', 'dark'], ['--style', 'dot'], ['--style'], ['--style', '', 'dark', 'x', 'y']):
            with self.subTest(args=args):
                self.assertEqual(self.run_look(*args).returncode, 2)
        self.assertFalse((self.root / 'calls').exists())
        self.assertFalse((self.root / 'home/alice/.config/nizho-style').exists())

    def test_without_the_option_the_saved_style_stays(self):
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        self.assertEqual((self.root / 'home/alice/.config/nizho-style').read_text(), 'dot\n')
        self.assertEqual(self.run_look('light').returncode, 0)
        self.assertEqual((self.root / 'home/alice/.config/nizho-style').read_text(), 'dot\n')
        self.assertIn(['plasma-apply-colorscheme', 'NizhoDotLight'], self.calls('plasma-apply-colorscheme'))
        self.assertEqual(self.run_look('--style', 'nizho', 'light').returncode, 0)
        self.assertEqual(self.run_look('dark').returncode, 0)
        self.assertEqual((self.root / 'home/alice/.config/nizho-style').read_text(), 'nizho\n')
        self.assertEqual(self.calls('plasma-apply-colorscheme')[-1], ['plasma-apply-colorscheme', 'Nizho'])

    def test_the_dot_clock_script_names_doto_and_the_nizho_one_only_resets_doto(self):
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        script = self.clock_script()
        for part in ("writeConfig('fontFamily','Nizho Dot')", "writeConfig('fontSize',16)",
                     "writeConfig('fontStyleName','')", "writeConfig('fontWeight',400)"):
            self.assertIn(part, script)
        self.assertIn("currentConfigGroup = ['Appearance']", script)
        # The clock's own settings are saved once, before the first change.
        self.assertIn("if (w.readConfig('nizhoBeforeDot','') != 'saved') { w.writeConfig('nizhoFamilyBeforeDot', "
                      "w.readConfig('fontFamily',''));", script)
        self.assertLess(script.index("nizhoBeforeDot','saved'"), script.index("writeConfig('fontFamily','Nizho Dot')"))
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('--style', 'nizho', 'dark').returncode, 0)
        script = self.clock_script()
        # The font from before Dot comes back, unless the user picked another one while in Dot.
        self.assertIn("var ours = (f == 'Nizho Dot' || f == 'Doto')", script)
        self.assertIn("if (ours) { var sf = w.readConfig('nizhoFamilyBeforeDot','')", script)
        self.assertIn("w.writeConfig('fontSize', w.readConfig('nizhoSizeBeforeDot',12))", script)
        self.assertIn("w.writeConfig('nizhoBeforeDot','')", script)
        self.assertIn("else if (ours) { w.writeConfig('fontFamily',''); w.writeConfig('fontSize',12); }", script)
        self.assertNotIn("writeConfig('fontFamily','Nizho Dot')", script)
        self.assertNotIn("writeConfig('fontSize',16)", script)

    def widget_scripts(self):
        return [a for c in self.calls('dbus-send') for a in c if 'org.nizho.dotclock' in a]

    def test_the_desktop_clock_is_added_once_and_removed_on_return(self):
        mark = self.root / 'home/alice/.config/nizho/dot-desktop-clock'
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        added = self.widget_scripts()
        self.assertEqual(len(added), 1, added)
        self.assertIn("addWidget('org.nizho.dotclock'", added[0])
        self.assertIn("widgets('org.nizho.dotclock').length == 0", added[0])
        self.assertIn("64, 80, 400, 192)", added[0])
        self.assertTrue(mark.exists())
        # A light/dark switch inside Dot doesn't add it again (a clock the user removed stays removed).
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('light').returncode, 0)
        self.assertEqual(self.widget_scripts(), [])
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('--style', 'nizho', 'light').returncode, 0)
        removed = self.widget_scripts()
        self.assertEqual(len(removed), 1, removed)
        self.assertIn(".remove()", removed[0])
        self.assertNotIn("addWidget", removed[0])
        self.assertFalse(mark.exists())
        # Nizho to Nizho touches no widget.
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('dark').returncode, 0)
        self.assertEqual(self.widget_scripts(), [])

    def nizho_clock_scripts(self):
        return [a for c in self.calls('dbus-send') for a in c if 'org.nizho.widget.clock' in a]

    def test_the_nizho_clock_makes_room_for_the_dot_clock_and_comes_back(self):
        mark = self.root / 'home/alice/.config/nizho/dot-desktop-clock'
        self.assertEqual(self.run_look('--style', 'dot', 'dark', NIZHO_CLOCKS='1').returncode, 0)
        scripts = self.nizho_clock_scripts()
        self.assertEqual(len(scripts), 1, scripts)
        self.assertIn('(g.x == 16 || g.x == 24 || g.x == 32) && g.y == g.x && g.width == 160 && g.height == 160', scripts[0])
        self.assertNotIn('addWidget', scripts[0])
        self.assertEqual(mark.read_text(), 'nizho-clock\n')
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('--style', 'nizho', 'dark').returncode, 0)
        back = self.nizho_clock_scripts()
        self.assertEqual(len(back), 1, back)
        self.assertIn("addWidget('org.nizho.widget.clock', 16, 16, 160, 160)", back[0])
        self.assertIn("widgets('org.nizho.widget.clock').length == 0", back[0])
        # After the Dot widgets are gone, so that its place is free.
        every = [a for c in self.calls('dbus-send') for a in c]
        self.assertGreater(every.index(back[0]), every.index(self.tile_scripts()[0]))

    def test_a_desktop_without_the_nizho_clock_is_not_given_one(self):
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('--style', 'nizho', 'dark').returncode, 0)
        self.assertEqual(self.nizho_clock_scripts(), [])

    def tile_scripts(self):
        return [a for c in self.calls('dbus-send') for a in c if 'org.nizho.dot.toggles' in a]

    def test_the_dot_tiles_are_placed_once_and_removed_on_return(self):
        mark = self.root / 'home/alice/.config/nizho/dot-desktop-tiles'
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        added = self.tile_scripts()
        self.assertEqual(len(added), 1, added)
        s = added[0]
        for name in ('toggles', 'wifi', 'volume', 'battery', 'brightness', 'privacy', 'timer', 'worldclock',
                     'media', 'date', 'powermode'):
            self.assertIn("'org.nizho.dot.%s'" % name, s)
        self.assertNotIn('analogclock', s)
        # Widest of 6, 4 or 2 columns, a 208 px pitch from a 64 px margin, 192 px tall tiles.
        self.assertIn('W >= 1360', s)
        self.assertIn('cols = 6', s)
        self.assertIn('W >= 944', s)
        self.assertIn('cols = 4', s)
        self.assertIn('var cols = 2', s)
        self.assertIn('64 + c * 208, 80 + r * 208, span * 192 + (span - 1) * 16, 192', s)
        # A tile already on the desktop is not added twice.
        self.assertIn('d.widgets(items[i][0]).length == 0', s)
        self.assertTrue(mark.exists())
        # Light/dark inside Dot adds nothing (a tile the user removed stays removed).
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('light').returncode, 0)
        self.assertEqual(self.tile_scripts(), [])
        # Back to Nizho: only these tiles are removed.
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('--style', 'nizho', 'light').returncode, 0)
        removed = self.tile_scripts()
        self.assertEqual(len(removed), 1, removed)
        self.assertIn('.remove()', removed[0])
        self.assertNotIn('addWidget', removed[0])
        self.assertFalse(mark.exists())
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('dark').returncode, 0)
        self.assertEqual(self.tile_scripts(), [])

    def place_tiles(self, size):
        import json, shutil
        if shutil.which('node') is None:
            self.skipTest('node is not installed')
        adds = self.root / 'adds.json'
        self.assertEqual(self.run_look('--style', 'dot', 'dark', FAKE_SCREEN=size, FAKE_ADDS=str(adds)).returncode, 0)
        mark = self.root / 'home/alice/.config/nizho/dot-desktop-tiles'
        return json.loads(adds.read_text()), mark.read_text().split()

    def test_the_dot_tiles_fill_a_tall_screen_in_six_columns_with_no_overlap(self):
        adds, placed = self.place_tiles('1800x1125')
        self.assertEqual(len(adds), 11)
        self.assertEqual([a[0].split('.')[-1] for a in adds], [p.split('.')[-1] for p in placed])
        self.assertEqual(max(a[1] + a[3] for a in adds), 64 + 6 * 208 - 16)
        cells = {(0, 80), (1, 80)}   # the clock
        for _id, x, y, w, h in adds:
            self.assertEqual(h, 192)
            for cx in range((x - 64) // 208, (x - 64 + w + 16) // 208):
                self.assertNotIn((cx, y), cells)
                cells.add((cx, y))
        # Three full rows: no hole and nothing alone on a row.
        self.assertEqual(cells, {(c, 80 + r * 208) for c in range(6) for r in range(3)})
        # Everything is inside the screen with a 64 px margin.
        self.assertLessEqual(max(a[2] + a[4] for a in adds), 1125 - 64)

    def test_four_columns_leave_no_hole_either(self):
        adds, _ = self.place_tiles('1280x800')
        cells = {(0, 80), (1, 80)}
        for _id, x, y, w, h in adds:
            cells |= {(c, y) for c in range((x - 64) // 208, (x - 64 + w + 16) // 208)}
        self.assertEqual(cells, {(c, 80 + r * 208) for c in range(4) for r in range(3)})

    def test_tiles_that_do_not_fit_the_screen_height_are_skipped_and_not_recorded(self):
        # 600 px tall: (600 - 64 - 80 + 16) / 208 = 2 rows of six, so the third row is skipped.
        adds, placed = self.place_tiles('1800x600')
        names = [a[0].split('.')[-1] for a in adds]
        self.assertEqual(names, ['battery', 'date', 'toggles', 'powermode', 'media', 'timer', 'worldclock'])
        self.assertEqual([p.split('.')[-1] for p in placed], names)
        for skipped in ('privacy', 'brightness', 'volume', 'wifi'):
            self.assertNotIn('org.nizho.dot.' + skipped, placed)
        self.assertLessEqual(max(a[2] + a[4] for a in adds), 600 - 64)

    def test_a_screen_with_no_room_places_nothing_but_still_counts_as_done(self):
        adds, placed = self.place_tiles('1800x200')
        self.assertEqual(adds, [])
        self.assertEqual(placed, [])

    def test_the_dot_tiles_are_retried_when_plasma_was_not_ready(self):
        mark = self.root / 'home/alice/.config/nizho/dot-desktop-tiles'
        self.assertEqual(self.run_look('--style', 'dot', 'dark', PLASMA_NOT_READY='1', NIZHO_LOOK_TRIES='1').returncode, 1)
        self.assertFalse(mark.exists())
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('light').returncode, 0)
        self.assertEqual(len(self.tile_scripts()), 1)
        self.assertTrue(mark.exists())

    def test_a_plasma_that_is_not_ready_gets_the_clock_on_the_next_run(self):
        mark = self.root / 'home/alice/.config/nizho/dot-desktop-clock'
        self.assertEqual(self.run_look('--style', 'dot', 'dark', PLASMA_NOT_READY='1', NIZHO_LOOK_TRIES='2').returncode, 1)
        self.assertEqual(self.widget_scripts(), [])
        self.assertFalse(mark.exists())
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('light').returncode, 0)
        self.assertEqual(len(self.widget_scripts()), 1)
        self.assertTrue(mark.exists())
        # A removal Plasma didn't confirm is tried again too.
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('--style', 'nizho', 'light', PLASMA_NOT_READY='1', NIZHO_LOOK_TRIES='1').returncode, 1)
        self.assertTrue(mark.exists())
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('light').returncode, 0)
        self.assertIn(".remove()", self.widget_scripts()[0])
        self.assertFalse(mark.exists())

    def test_a_kde_accent_picked_in_dot_survives_a_light_dark_switch(self):
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        saved = self.root / 'home/alice/.config/nizho/accent-before-dot'
        self.assertTrue(saved.exists())
        # The user picks an accent in KDE while in Dot, then switches to light.
        self.seed('10,20,30', 'false')
        self.assertEqual(self.run_look('light').returncode, 0)
        self.assertIn('AccentColor=10,20,30', saved.read_text())

    def test_the_privacy_pill_is_told_the_style_in_the_same_plasma_run(self):
        for style, want in (('dot', 'true'), ('nizho', 'false')):
            with self.subTest(style=style):
                (self.root / 'calls').unlink(missing_ok=True)
                self.assertEqual(self.run_look('--style', style, 'dark').returncode, 0)
                script = self.clock_script()   # one script: the clock and the pill share it
                self.assertIn("widgets('org.nizho.statuspill')", script)
                self.assertIn("writeConfig('dotStyle', %s)" % want, script)

    def test_the_dot_clock_can_be_turned_off(self):
        (self.root / 'home/alice/.config/nizho').mkdir(parents=True, exist_ok=True)
        (self.root / 'home/alice/.config/nizho/dot-clock').write_text('off\n')
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        script = self.clock_script()
        self.assertNotIn("writeConfig('fontFamily','Nizho Dot')", script)
        self.assertIn("writeConfig('fontSize',12)", script)

    def test_only_the_exact_word_off_turns_the_dot_clock_off(self):
        (self.root / 'home/alice/.config/nizho').mkdir(parents=True, exist_ok=True)
        (self.root / 'home/alice/.config/nizho/dot-clock').write_text('not off at all\n')
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        self.assertIn("writeConfig('fontFamily','Nizho Dot')", self.clock_script())

    def test_the_dot_dock_colours(self):
        for style, look, bg in (('dot', 'light', '#edf6f6f4'), ('dot', 'dark', '#eb101010'), ('nizho', 'dark', '#a61c2027')):
            with self.subTest(style=style, look=look):
                conf = self.root / 'home/alice/.config/crystal-dock/KDE/appearance.conf'
                conf.parent.mkdir(parents=True, exist_ok=True)
                conf.write_text('')
                (self.root / 'calls').unlink(missing_ok=True)
                self.assertEqual(self.run_look('--style', style, look).returncode, 0)
                writes = [c for c in self.calls('kwriteconfig6') if 'backgroundColor2D' in c]
                self.assertEqual(writes[0][-1], bg)
                dots = [c[-1] for c in self.calls('kwriteconfig6') if 'activeIndicatorColor2D' in ' '.join(c)]
                if style == 'dot':
                    # The small dock dots use the mark colour of the look: #C2410C on light, the fill on dark.
                    self.assertEqual(dots, ['#C2410C' if look == 'light' else '#F05A24'] * 2)

if __name__ == '__main__':
    unittest.main()
