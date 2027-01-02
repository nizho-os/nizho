#!/usr/bin/env python3
"""Exercise the deployed helper with fake account commands and temporary paths.

No host accounts, system configuration, services, or disks are changed.
Run: python3 scripts/test-oobe-apply.py
"""

import fcntl
import json
import os
from pathlib import Path
import resource
import shutil
import signal
import subprocess
import tempfile
import time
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
if os.environ.get('OOBE_TEST_KILL'):
    # The helper and everything it started die at this call, as when the power goes.
    turn = root / 'turn'
    turn.write_text(str(int(turn.read_text()) + 1 if turn.exists() else 1))
    if turn.read_text() == os.environ['OOBE_TEST_KILL']:
        os.killpg(0, 9)
if name == os.environ.get('OOBE_TEST_LIE'):
    sys.exit(0)
if name in ('mkdir', 'mv', 'rm', 'touch'):
    os.execv('/usr/bin/' + name, sys.argv)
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
    (root / 'home' / sys.argv[-1]).mkdir(parents=True, exist_ok=True)
if name == 'mkhomedir_helper':
    (root / 'home' / sys.argv[1]).mkdir(parents=True)
if name == 'chpasswd':
    (root / 'password-input').write_text(sys.stdin.read())
if name == 'getent' and sys.argv[1] == 'group':
    sys.exit(0 if sys.argv[2] in ('wheel', 'video', 'users') else 2)
if name == 'getent' and sys.argv[1] == 'shadow':
    print(f"{sys.argv[2]}:{'$y$j9T$x' if (root / 'password-input').exists() else '!'}:20000::::::")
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
        for name in ('id', 'useradd', 'chpasswd', 'chown', 'systemctl', 'runuser', 'vara', 'git', 'timedatectl', 'localectl', 'kwriteconfig6', 'getent', 'usermod', 'mkhomedir_helper'):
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
            text=True, capture_output=True, env=self.env, timeout=20, start_new_session=True,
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

    def test_killed_at_every_step_and_continued(self):
        def run():
            self.setUp()
            for name in ('mkdir', 'mv', 'rm', 'touch'):
                shutil.copy(self.root / 'bin/id', self.root / 'bin' / name)
        choices = dict(dev=('git', 'Alice', 'alice@example.com'), zone='Europe/Berlin', locale='de_DE.UTF-8', keyboard='de', phone='yes', typing='ta-sound', host='laptop')
        run()
        self.assertEqual(self.run_helper(**choices).returncode, 0)
        whole = self.after_setup()
        calls = [json.loads(line)[0] for line in (self.root / 'calls').read_text().splitlines()]
        self.assertGreater(len(calls), 40)
        # Of several calls of one tool behind each other only the first: the others are the same step.
        for n in [i + 1 for i, name in enumerate(calls) if i == 0 or calls[i - 1] != name]:
            with self.subTest(call=n):
                run()
                self.env['OOBE_TEST_KILL'] = str(n)
                self.assertEqual(self.run_helper(password='first-password\n', **choices).returncode, -9)
                self.env.pop('OOBE_TEST_KILL')
                if not (self.root / 'var/lib/nizho-firstboot-done').exists():
                    self.assertTrue(self.sudo_rule().exists(), 'setup cannot be started again')
                    result = self.run_helper(password='second-password\n', **choices)
                    self.assertEqual(result.returncode, 0, result.stderr)
                    self.assertEqual((self.root / 'password-input').read_text(), 'alice:second-password\n')
                self.assertEqual(self.after_setup(), whole)

    def after_setup(self):
        """What setup leaves behind that a person or the next start meets."""
        # A continued setup writes the login theme also when it is the default one.
        default = {'etc/sddm.conf.d/30-nizho-theme.conf': '[Theme]\nCurrent=nizho\n'}
        return default | {str(p.relative_to(self.root)): p.read_text() for top in ('home', 'etc/sddm.conf.d', 'etc/nizhod', 'accounts')
                for p in sorted([self.root / top, *(self.root / top).rglob('*')]) if p.is_file()}

    def test_a_continued_account_is_whole(self):
        # The power went while useradd worked: the account is there, without its group and its folder.
        (self.root / 'accounts').write_text('alice\n')
        self.marker().write_text('alice\n')
        result = self.run_helper()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls_to('usermod'), [['usermod', '-aG', 'wheel', 'alice']])
        self.assertEqual(self.calls_to('mkhomedir_helper'), [['mkhomedir_helper', 'alice']])

    def test_a_password_that_was_not_saved_does_not_end_setup(self):
        for how in ('OOBE_TEST_LIE', 'OOBE_TEST_FAIL'):
            with self.subTest(how):
                self.setUp()
                self.env[how] = 'chpasswd'
                result = self.run_helper()
                self.assertNotEqual(result.returncode, 0, 'nobody could sign in, and setup would not come again')
                self.assertIn('the password could not be saved', result.stderr)
                self.assertTrue(self.sudo_rule().exists())

    def test_a_continued_account_with_a_password_that_was_not_saved_does_not_end_setup(self):
        self.env['OOBE_TEST_FAIL'] = 'runuser'
        self.assertNotEqual(self.run_helper(password='first-password\n').returncode, 0)
        # The first password is saved. Its hash says nothing about the second one.
        self.env['OOBE_TEST_FAIL'] = 'chpasswd'
        result = self.run_helper(password='second-password\n')
        self.assertNotEqual(result.returncode, 0, 'the password that was typed last does not open the account')
        self.assertIn('the password could not be saved', result.stderr)
        self.assertTrue(self.sudo_rule().exists())
        self.assertFalse((self.root / 'var/lib/nizho-firstboot-done').exists())

    def test_a_name_that_a_group_has_is_refused_with_the_reason(self):
        result = self.run_helper(user='video')
        self.assertEqual(result.returncode, 2)
        self.assertIn('choose another username', result.stderr)
        self.assert_no_account_changes()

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

    def test_keep_the_same_name_is_said_only_once_the_account_was_begun(self):
        keep = 'nizho-oobe-apply: keep the same username to continue\n'
        self.env['OOBE_TEST_FAIL'] = 'chpasswd'
        failed = self.run_helper()
        self.assertTrue(failed.returncode and failed.stderr.endswith(keep), failed.stderr)
        self.env['OOBE_TEST_FAIL'] = 'systemctl'
        self.assertTrue(self.run_helper().stderr.endswith(keep))
        del self.env['OOBE_TEST_FAIL']
        for refused in (self.run_helper(user='video'), self.run_helper(user='bob'), self.run_helper(password='short\n')):
            self.assertTrue(refused.returncode)
            self.assertNotIn(keep, refused.stderr)
        self.assertNotIn(keep, self.run_helper().stderr)

    def test_a_failed_useradd_removes_the_marker_and_keeps_the_sudo_rule(self):
        self.env['OOBE_TEST_FAIL'] = 'useradd'
        failed = self.run_helper()
        self.assertEqual(failed.returncode, 1)
        self.assertNotIn('keep the same username', failed.stderr)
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
        result = self.run_helper(look='dark', host='kim-pc')
        self.assertEqual(result.returncode, 0, result.stderr)
        toml = (self.root / 'etc/nizhod/nizhod.toml').read_text()
        self.assertIn('[hostname]\nname = "kim-pc"', toml)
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
        js = [a for a in sys.argv if a.startswith('string:')]
        if js and os.environ.get('FAKE_DESK'):
            # Run the real script against a stand-in desktop, kept in a file: {size, next, widgets: [{id, type, box, conf}]}.
            stub = """
                const fs = require('fs'), desk = JSON.parse(fs.readFileSync(process.env.FAKE_DESK)); let said = '';
                function wrap(w) { return {
                    id: w.id, type: w.type, currentConfigGroup: [],
                    // Counted from the edge of the screen, above the top bar, once Plasma has started.
                    geometry: { x: w.box[0], y: w.box[1] + 36, width: w.box[2], height: w.box[3] },
                    readConfig: (k, d) => k in w.conf ? w.conf[k] : d, writeConfig: (k, v) => { w.conf[k] = String(v) }, reloadConfig: () => {},
                    remove: () => { desk.widgets = desk.widgets.filter(o => o !== w) } } }
                const d = { currentConfigGroup: [], widgets: t => desk.widgets.filter(w => !t || w.type === t).map(wrap),
                    readConfig: (k, d) => k === 'ItemGeometries-' + desk.size.join('x') ? desk.widgets.map(w => 'Applet-' + w.id + ':' + w.box.join(',') + ',0;').join('') : d,
                    addWidget: (type, x, y, w, h) => { const n = { id: desk.next++, type: type, box: [x, y, w, h], conf: {} }; desk.widgets.push(n); return wrap(n) } };
                const desktops = () => [d], desktopForScreen = () => d, panels = () => [], print = s => { said = s };
                const screenGeometry = () => ({ x: 0, y: 0, width: desk.size[0], height: desk.size[1] });
            """
            tail = "\nfs.writeFileSync(process.env.FAKE_DESK, JSON.stringify(desk)); console.log(said);"
            r = subprocess.run([os.environ['NODE'], '-e', stub + '(function () {' + js[0][len('string:'):] + '\n})();' + tail], capture_output=True, text=True)
            print('   string "%s"' % (r.stdout.strip() or r.stderr))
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
        return [a for c in self.calls('dbus-send') for a in c if 'org.nizho.dotclock' in a or 'org.nizho.widget.clock' in a]

    CLOCK = 'org.nizho.widget.clock'
    WALL = ['org.nizho.dotclock'] + ['org.nizho.dot.' + n for n in (
        'battery', 'date', 'toggles', 'powermode', 'media', 'timer', 'worldclock', 'privacy', 'brightness', 'volume', 'wifi')]
    CLOCK_MARK, TILES_MARK = 'dot-desktop-clock', 'dot-desktop-tiles'

    def mark(self, name):
        return self.root / 'home/alice/.config/nizho' / name

    def desk(self, size, *widgets):
        """A desktop with these widgets: (type, x, y, width, height) or with a dict of settings behind them."""
        import json, shutil
        if shutil.which('node') is None:
            self.skipTest('node is not installed')
        self.env['NODE'] = shutil.which('node')   # not in /usr/bin everywhere, and PATH is short here
        self.desk_file = self.root / 'desk.json'
        self.desk_file.write_text(json.dumps({'size': size, 'next': 50, 'widgets': [
            {'id': i + 2, 'type': w[0], 'box': list(w[1:5]), 'conf': dict(w[5]) if len(w) > 5 else {}} for i, w in enumerate(widgets)]}))

    def widgets(self):
        import json
        return json.loads(self.desk_file.read_text())['widgets']

    def look(self, style, look='dark', want=0, **env):
        result = self.run_look('--style', style, look, FAKE_DESK=str(self.desk_file), **env)
        self.assertEqual(result.returncode, want, result.stderr)
        return self.widgets()

    def dot(self, widgets):
        return [w for w in widgets if w['type'].startswith('org.nizho.dot')]

    def assert_apart(self, widgets, size):
        low = size[1] - 36 - (79 if size[1] <= 800 else 99)
        for i, a in enumerate(widgets):
            x, y, w, h = a['box']
            if a['type'].startswith('org.nizho.dot'):
                self.assertTrue(x >= 16 and y >= 16 and x + w <= size[0] - 112 and y + h <= low, (size, a))
            for b in widgets[i + 1:]:
                if a['type'].startswith('org.nizho.dot') or b['type'].startswith('org.nizho.dot'):
                    p, q, r, s = b['box']
                    self.assertFalse(x < p + r + 16 and p < x + w + 16 and y < q + s + 16 and q < y + h + 16, (size, a, b))

    def test_a_clean_desktop_gets_the_approved_wall_and_its_clock_back(self):
        for size in ([1440, 900], [1800, 1125], [1920, 1080], [2560, 1440]):
            for corner in (16, 24, 32):
                with self.subTest(size=size, corner=corner):
                    self.desk(size, (self.CLOCK, corner, corner, 160, 160))
                    there = self.look('dot')
                    self.assertEqual([w['type'] for w in there], self.WALL)
                    self.assertEqual(there[0]['box'], [64, 80, 400, 192])
                    # Six columns and three rows: no hole and nothing alone on a row.
                    cells = sorted((c, (w['box'][1] - 80) // 208) for w in there
                                   for c in range((w['box'][0] - 64) // 208, (w['box'][0] - 64 + w['box'][2] + 16) // 208))
                    self.assertEqual(cells, sorted((c, r) for c in range(6) for r in range(3)))
                    self.assert_apart(there, size)
                    self.assertEqual([w['box'] for w in self.look('nizho')], [[corner, corner, 160, 160]])
                    self.assertFalse(self.mark(self.CLOCK_MARK).exists() or self.mark(self.TILES_MARK).exists())

    def test_the_wall_moves_away_from_the_dock_and_the_files_on_a_smaller_screen(self):
        for size, first, count in (([1366, 768], [16, 32], 12), ([1360, 768], [16, 32], 12), ([1280, 800], [64, 64], 8), ([1024, 768], [64, 32], 8)):
            with self.subTest(size=size):
                self.desk(size)
                there = self.look('dot')
                self.assertEqual((there[0]['box'][:2], len(there)), (first, count))
                self.assert_apart(there, size)
                self.assertEqual(self.look('nizho'), [])

    # The desktop of the VM test of 28 December, where the wall lay over these two.
    OWN = (('org.nizho.widget.world', 464, 416, 160, 160, {'size': 'S', 'timeZones': 'Asia/Tokyo'}), ('org.nizho.widget.clock', 1024, 416, 160, 160, {'size': 'S'}))

    def test_own_widgets_are_never_covered_moved_or_removed(self):
        left = [(self.CLOCK, 16, 16, 160, 160), ('org.nizho.widget.analog', 16, 192, 160, 160), ('org.nizho.widget.calendar', 16, 368, 336, 160),
                ('org.nizho.widget.battery', 16, 544, 160, 160), ('org.nizho.widget.toggles', 1048, 400, 336, 160)]
        for name, size, own in (('vm', [1440, 900], self.OWN), ('left', [1440, 900], left), ('left', [1920, 1080], left), ('left', [2560, 1440], left),
                                ('middle', [1920, 1080], [('org.kde.plasma.notes', 700, 300, 400, 300)]),
                                ('two at the corner', [1440, 900], [left[0], ('org.nizho.widget.timer', 192, 16, 160, 160)]),
                                ('a larger clock', [1440, 900], [(self.CLOCK, 16, 16, 336, 160, {'size': 'M'})]),
                                ('small screen', [1366, 768], left[:4])):
            with self.subTest(name=name, size=size):
                self.desk(size, *own)
                before = self.widgets()
                there = self.look('dot')
                self.assertEqual([w for w in there if w not in self.dot(there)], before)
                self.assertIn('org.nizho.dotclock', [w['type'] for w in there])
                self.assertGreaterEqual(len(self.dot(there)), 6)
                self.assert_apart(there, size)
                # All on one grid of 16 px.
                self.assertEqual(len({(w['box'][0] % 208, w['box'][1] % 208) for w in self.dot(there)}), 1)
                self.assertTrue(all(v % 16 == 0 for w in self.dot(there) for v in w['box']))
                self.assertEqual(self.look('dot', 'light'), there)
                self.assertEqual(self.look('nizho', 'light'), before)

    def test_what_finds_no_place_is_not_added(self):
        for size, own in (([1440, 900], [('org.kde.plasma.folder', 0, 0, 1440, 864)]), ([1800, 200], [])):
            with self.subTest(size=size):
                self.desk(size, *own)
                before = self.widgets()
                self.assertEqual(self.look('dot'), before)
                self.assertTrue(self.mark(self.CLOCK_MARK).exists() and self.mark(self.TILES_MARK).exists())
                self.assertEqual(self.look('nizho'), before)
        # 600 px high: two rows.
        self.desk([1800, 600])
        self.assertEqual([w['type'] for w in self.look('dot')], self.WALL[:8])

    def test_a_dot_widget_the_person_added_stays(self):
        self.desk([1440, 900], ('org.nizho.dot.timer', 1000, 80, 400, 192, {'minutes': '5'}))
        before = self.widgets()
        there = self.look('dot')
        self.assertEqual([w['type'] for w in there].count('org.nizho.dot.timer'), 1)
        self.assert_apart([w for w in there if w not in before] , [1440, 900])
        # One added while in Dot is theirs too, one they removed stays removed.
        import json
        desk = json.loads(self.desk_file.read_text())
        desk['widgets'] = [w for w in desk['widgets'] if w['type'] != 'org.nizho.dot.battery']
        desk['widgets'].append({'id': 90, 'type': 'org.nizho.dot.analogclock', 'box': [16, 600, 192, 192], 'conf': {}})
        self.desk_file.write_text(json.dumps(desk))
        self.assertEqual(self.look('dot', 'light'), desk['widgets'])
        self.assertEqual([w['id'] for w in self.look('nizho')], [before[0]['id'], 90])

    def test_a_dot_widget_with_the_number_of_a_removed_tile_stays(self):
        # Plasma counts anew at each sign-in: the next widget can get the number that a removed tile had.
        import json
        self.desk([1440, 900], *self.OWN)
        before = self.widgets()
        there = self.look('dot')
        last = self.dot(there)[-1]
        own = {'id': last['id'], 'type': 'org.nizho.dot.analogclock', 'box': [16, 600, 192, 192], 'conf': {}}
        desk = json.loads(self.desk_file.read_text())
        desk['widgets'] = [w for w in there if w != last] + [own]
        self.desk_file.write_text(json.dumps(desk))
        self.assertEqual(self.look('nizho'), before + [own])

    def test_the_clock_comes_back_only_to_a_free_place(self):
        import json
        note = 'org.kde.plasma.notes'
        for name, size, start, box, back in (
                ('free', [1440, 900], 16, [192, 16, 160, 160], [16, 16, 160, 160]),
                ('taken', [1440, 900], 16, [16, 16, 160, 160], [16, 192, 160, 160]),
                ('partly', [1440, 900], 32, [100, 100, 300, 80], [32, 208, 160, 160]),
                ('column', [1440, 900], 16, [16, 16, 160, 720], [192, 16, 160, 160]),
                ('full', [1280, 800], 16, [0, 0, 1280, 764], None)):
            with self.subTest(name=name):
                self.desk(size, (self.CLOCK, start, start, 160, 160))
                self.look('dot')
                desk = json.loads(self.desk_file.read_text())
                desk['widgets'].append({'id': 90, 'type': note, 'box': box, 'conf': {}})
                self.desk_file.write_text(json.dumps(desk))
                there = self.look('nizho')
                self.assertEqual([w['box'] for w in there if w['type'] == note], [box])
                self.assertEqual([w['box'] for w in there if w['type'] == self.CLOCK], [back] if back else [])

    def test_a_desktop_that_an_older_version_put_in_dot_comes_back(self):
        # Its markers name no numbers.
        self.desk([1440, 900], *self.OWN, ('org.nizho.dotclock', 64, 80, 400, 192), ('org.nizho.dot.battery', 480, 80, 192, 192),
                  ('org.nizho.dot.date', 688, 80, 192, 192))
        before = self.widgets()
        for clock, back in (('\n', 2), ('nizho-clock\n', 1)):
            with self.subTest(clock=clock):
                self.desk_file.write_text(self.desk_file.read_text() if back == 2 else self.fresh([1440, 900], before[2:]))
                self.mark('x').parent.mkdir(parents=True, exist_ok=True)
                self.mark(self.CLOCK_MARK).write_text(clock)
                self.mark(self.TILES_MARK).write_text('org.nizho.dot.battery\norg.nizho.dot.date\n')
                self.assertEqual(len(self.look('dot')), len(before) if back == 2 else 3)
                there = self.look('nizho')
                self.assertEqual([w['type'] for w in there], ['org.nizho.widget.world', self.CLOCK] if back == 2 else [self.CLOCK])
                self.assertEqual(there[-1]['box'], [1024, 416, 160, 160] if back == 2 else [16, 16, 160, 160])

    def fresh(self, size, widgets):
        import json
        return json.dumps({'size': size, 'next': 50, 'widgets': widgets})

    def test_a_run_whose_answer_got_lost_adds_nothing_twice(self):
        self.desk([1440, 900], *self.OWN)
        there = self.look('dot')
        self.mark(self.CLOCK_MARK).unlink(); self.mark(self.TILES_MARK).unlink()
        self.assertEqual(self.look('dot'), there)
        self.assertEqual(self.dot(self.look('nizho')), [])

    def test_the_widgets_are_only_touched_when_the_style_changes(self):
        self.assertEqual(self.run_look('--style', 'dot', 'dark').returncode, 0)
        self.assertEqual(len(self.widget_scripts()), 2)
        for args in (['light'], ['--style', 'nizho', 'light'], ['dark']):
            (self.root / 'calls').unlink()
            self.assertEqual(self.run_look(*args).returncode, 0)
            self.assertEqual(len(self.widget_scripts()) + len(self.removal_scripts()), 1 if args[-2:] == ['nizho', 'light'] else 0, args)

    def removal_scripts(self):
        return [a for c in self.calls('dbus-send') for a in c if 'var mine = ' in a]

    def test_the_dot_tiles_are_retried_when_plasma_was_not_ready(self):
        mark = self.root / 'home/alice/.config/nizho/dot-desktop-tiles'
        self.assertEqual(self.run_look('--style', 'dot', 'dark', PLASMA_NOT_READY='1', NIZHO_LOOK_TRIES='1').returncode, 1)
        self.assertFalse(mark.exists())
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('light').returncode, 0)
        self.assertEqual(len(self.widget_scripts()), 2)
        self.assertTrue(mark.exists())

    def test_a_plasma_that_is_not_ready_gets_the_clock_on_the_next_run(self):
        mark = self.root / 'home/alice/.config/nizho/dot-desktop-clock'
        self.assertEqual(self.run_look('--style', 'dot', 'dark', PLASMA_NOT_READY='1', NIZHO_LOOK_TRIES='2').returncode, 1)
        self.assertFalse(any('addWidget' in s for s in self.widget_scripts()))
        self.assertFalse(mark.exists())
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('light').returncode, 0)
        self.assertEqual(len(self.widget_scripts()), 2)
        self.assertTrue(mark.exists())
        # A removal Plasma didn't confirm is tried again too.
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('--style', 'nizho', 'light', PLASMA_NOT_READY='1', NIZHO_LOOK_TRIES='1').returncode, 1)
        self.assertTrue(mark.exists())
        (self.root / 'calls').unlink()
        self.assertEqual(self.run_look('light').returncode, 0)
        self.assertIn(".remove()", self.removal_scripts()[0])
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

class LookSwitchTests(unittest.TestCase):
    """nizho-apply-look pressed quickly, cut off halfway, and with no room left."""

    setUp, seed, run_look, general, calls = (ApplyLookTests.setUp, ApplyLookTests.seed, ApplyLookTests.run_look,
                                             ApplyLookTests.general, ApplyLookTests.calls)

    def start_look(self, *args):
        return subprocess.Popen(['bash', str(self.script), *args], text=True, stdout=subprocess.DEVNULL,
                                stderr=subprocess.DEVNULL, env=self.env, start_new_session=True)

    def config(self, name):
        path = self.root / 'home/alice/.config' / name
        return path.read_text().strip() if path.exists() else None

    def slow(self, name, seconds):
        """A command that takes its time, as on a real desktop."""
        (self.root / 'bin' / name).write_text(APPLY_LOOK_MOCK + f'import time; time.sleep({seconds})\n')

    def test_quick_presses_end_on_the_last_one_everywhere(self):
        self.slow('plasma-apply-desktoptheme', 0.4)
        running = []
        for look in ('light', 'dark', 'light', 'dark', 'light'):
            running.append(self.start_look(look))
            time.sleep(0.15)
        self.assertEqual([p.wait(timeout=60) for p in running], [0] * 5)
        self.assertEqual(self.config('nizho-look'), 'light')
        # One at a time: each switch puts the wallpaper on before the next one touches the colours.
        calls = [json.loads(line) for line in (self.root / 'calls').read_text().splitlines()]
        order = [c[:3] for c in calls if (c[0] == 'plasma-apply-colorscheme' and c[1][:2] != '--') or c[:2] == ['nizho-wallpaper', 'apply']]
        for scheme, wall in zip(order[::2], order[1::2]):
            self.assertIn((scheme[1], wall[1:]), [('NizhoLight', ['apply', 'light']), ('Nizho', ['apply', 'dark'])])
        self.assertEqual(order[-1], ['nizho-wallpaper', 'apply', 'light'])
        self.assertIsNone(self.config('nizho/look-wanted'))

    def test_presses_that_wait_become_one_switch_with_the_last_look_style_and_accent(self):
        kept = self.root / 'home/alice/.config/nizho'
        kept.mkdir()
        running = []
        with (kept / 'look.lock').open('w') as lock:
            fcntl.flock(lock, fcntl.LOCK_EX)
            for args in (['--style', 'dot', 'dark'], ['dark', '#d2736c'], ['light']):
                running.append(self.start_look(*args))
                time.sleep(1)
        for process in running:
            process.wait(timeout=60)
        self.assertEqual([c[1] for c in self.calls('plasma-apply-colorscheme') if c[1][:2] != '--'], ['NizhoDotLight'])
        self.assertIn('210,115,108', self.config('nizho/accent-before-dot'))

    def cut_off(self):
        self.assertEqual(self.run_look('dark').returncode, 0)
        self.slow('plasma-apply-colorscheme', 30)
        process = self.start_look('light')
        deadline = time.monotonic() + 10
        while len(self.calls('plasma-apply-colorscheme')) < 2 and time.monotonic() < deadline:
            time.sleep(0.05)
        os.killpg(process.pid, signal.SIGKILL)
        process.wait(timeout=5)
        (self.root / 'bin/plasma-apply-colorscheme').write_text(APPLY_LOOK_MOCK)
        (self.root / 'calls').unlink()

    def test_a_switch_that_was_cut_off_is_finished_at_the_next_sign_in(self):
        self.cut_off()
        (self.root / 'usr/libexec/nizho-apply-look').write_text('#!/bin/bash\n' + self.script.read_text())
        (self.root / 'usr/libexec/nizho-apply-look').chmod(0o755)
        (self.root / 'usr/share/nizho/nizho-layout.js').write_text('')
        panels = (Path(__file__).resolve().parents[1] / 'desktop/panels/nizho-panels').read_text()
        for prefix in ('/usr/share/nizho/', '/usr/libexec/'):
            panels = panels.replace(prefix, str(self.root) + prefix)
        for _ in range(2):   # the second sign-in has nothing left to finish
            subprocess.run(['bash', '-c', panels], env=self.env, timeout=60, capture_output=True)
            self.assertEqual([c[1] for c in self.calls('plasma-apply-colorscheme')], ['NizhoLight'])
        self.assertEqual(self.config('nizho-look'), 'light')

    def test_the_same_press_again_after_a_cut_also_restarts_the_panel(self):
        self.cut_off()
        # The icons are already the new ones: only the restart of the panel was missed.
        store = json.loads((self.root / 'store.json').read_text())
        store['kdeglobals']['Icons']['Theme'] = 'Nizho-Light'
        (self.root / 'store.json').write_text(json.dumps(store))
        for restarts in (1, 1):   # and not once more on the next press
            self.assertEqual(self.run_look('light').returncode, 0)
            self.assertEqual(len([c for c in self.calls('systemctl') if 'restart' in c]), restarts)

    def test_finish_does_nothing_when_nothing_was_cut_off(self):
        self.assertEqual(self.run_look('--finish').returncode, 0)
        self.assertFalse((self.root / 'calls').exists())

    def test_no_room_left_changes_nothing_and_loses_nothing(self):
        config = self.root / 'home/alice/.config'
        (config / 'nizho-look').write_text('light\n')
        (config / 'nizho-style').write_text('nizho\n')

        def no_room():
            signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
            resource.setrlimit(resource.RLIMIT_FSIZE, (0, 0))
        for args in (['dark'], ['--style', 'dot', 'dark']):
            with self.subTest(args=args):
                result = subprocess.run(['bash', str(self.script), *args], text=True, capture_output=True,
                                        env=dict(self.env, NIZHO_LOOK_TRIES='1'), timeout=60, preexec_fn=no_room)
                self.assertEqual((self.config('nizho-look'), self.config('nizho-style')), ('light', 'nizho'))
                self.assertEqual(result.returncode, 1)
                self.assertIn('nothing was changed', result.stderr)


if __name__ == '__main__':
    unittest.main()
