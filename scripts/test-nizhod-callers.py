#!/usr/bin/env python3
"""Every change the apps ask of nizhod lets polkit ask for the password. Offline and unprivileged.

    python3 -I scripts/test-nizhod-callers.py

nizhod asks polkit about each of its methods that changes something, and passes on whether the caller allows a
question (the D-Bus flag "allow interactive authorization", nizhod/src/ipc/authorization.rs). A call without that
flag is refused at once wherever a password is needed, and no window appears. The apps share one description of
nizhod's methods (nizho-shell/nizho-dashboard/src/dbus.rs): each method there that nizhod asks polkit about must
carry the flag. Whether the window really appears needs a running polkit: a step for the test machine.
"""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SERVICE = ROOT / "nizhod/src/ipc/interface.rs"
CALLER = ROOT / "nizho-shell/nizho-dashboard/src/dbus.rs"
FLAG = "#[zbus(allow_interactive_auth)]"


def methods_that_ask(text):
    """The D-Bus methods of nizhod that end in a question to polkit, by themselves or through a helper of the type."""
    exported, own = text.split('#[interface(name = "org.nizho.nizhod")]', 1)[1].rsplit("\nimpl NizhodIface {", 1)
    bodies = lambda part: {m[1]: m[2] for m in re.finditer(r"\n    (?:///[^\n]*\n    |#\[[^\n]*\]\n    )*async fn (\w+)\((.*?)\n    }\n", part, re.S)}
    asks = lambda body: "authorization::check(" in body
    helpers = {name for name, body in bodies(own).items() if asks(body)}
    found = set()
    for name, body in bodies(exported).items():
        if asks(body) or any(f"self.{helper}(" in body for helper in helpers):
            found.add(name)
    return found


def declared(text):
    """name -> whether the flag stands on it, for each method (not property) the apps' description of nizhod has."""
    trait = text.split("trait Nizhod {", 1)[1].split("\n}\n", 1)[0]
    out = {}
    for m in re.finditer(r"((?:    #\[[^\n]*\]\n)*)    fn (\w+)\(", trait):
        if "#[zbus(property)]" not in m[1]:
            out[m[2]] = FLAG in m[1]
    return out


class Callers(unittest.TestCase):
    def test_nizhod_asks_about_the_methods_this_test_expects(self):
        # If this list changes, the reading above still understands the file.
        self.assertEqual(methods_that_ask(SERVICE.read_text()),
                         {"enforce_all", "put_back", "use_again", "keep_open", "close_ports", "open_ports", "forget"})

    def test_every_method_that_needs_a_password_may_be_asked_for_it(self):
        have = declared(CALLER.read_text())
        for name in sorted(methods_that_ask(SERVICE.read_text())):
            self.assertIn(name, have, f"the apps cannot call {name}")
            self.assertTrue(have[name], f"{name} is called without the flag: polkit refuses it and no window appears")

    def test_the_reading_tells_a_flagged_method_from_a_bare_one(self):
        sample = "trait Nizhod {\n    #[zbus(property)]\n    fn firewall(&self) -> zbus::Result<bool>;\n" \
                 f"    {FLAG}\n    fn a(&self) -> zbus::Result<()>;\n    fn b(&self) -> zbus::Result<()>;\n}}\n"
        self.assertEqual(declared(sample), {"a": True, "b": False})


if __name__ == "__main__":
    unittest.main()
