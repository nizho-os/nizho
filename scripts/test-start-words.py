#!/usr/bin/env python3
"""Test what the start screen makes of systemd's questions about the disk (desktop/plymouth-theme-nizho/nizho.script).

    python3 -I scripts/test-start-words.py

The questions are those of systemd 259 (cryptsetup.c: passphrase_type_table, get_password, attach; cryptsetup-tpm2.c). The
functions that choose the words are read out of the shipped script and run here as Python. How it looks, and Plymouth itself, are not tested here.
"""
import re
import unittest
from pathlib import Path

SCRIPT = (Path(__file__).resolve().parent.parent / "desktop/plymouth-theme-nizho/nizho.script").read_text()
DISK = " for disk nizho-root (luks-11111111-2222-3333-4444-555555555555):"
KEY, BOTH, WORDS = ("Please enter " + kind + DISK for kind in ("recovery key", "passphrase or recovery key", "passphrase"))
PINS = "Please enter LUKS2 token PIN:", "Please enter TPM2 PIN:"


class Text(str):
    def CharAt(self, at):
        return self[at:at + 1]

    def SubString(self, start, end):
        return Text(self[start:end])


def function(name):
    """`fun name(...) { ... }` as a Python function: assignments, returns, and `if` with one of those behind it."""
    head, body = re.search(rf"^fun {name}\((.*?)\) \{{\n(.*?)^\}}", SCRIPT, re.M | re.S).groups()
    lines = [f"def {name}({head}):"]
    block = ""
    for line in body.splitlines():
        code = re.sub(r"\s*//.*", "", line).strip().replace("local.", "l_").replace("||", "or").replace("&&", "and")
        if not code:
            continue
        one = re.fullmatch(r"if \((.*)\) ((?:return |l_\w+ = ).*);", code)
        if re.fullmatch(r"if \(.*\)", code):       # what it does is on the next line
            block = f"if {code[4:-1]}: "
        else:
            lines.append("    " + block + (f"if {one[1]}: {one[2]}" if one else code.rstrip(";")))
            block = ""
    return re.sub(r'"([^"]*)"', r'Text("\1")', "\n".join(lines))


class Words(unittest.TestCase):
    def setUp(self):
        space = {"Text": Text, "str_find": str.find}
        for name in ("asked_for", "prompt_words", "again_words", "help_words", "more_help_words"):
            self.assertIn(f"\nfun {name}(", SCRIPT)
            exec(function(name), space)
        self.say = lambda name, text: str(space[name](Text(text)))

    def test_the_question(self):
        for text, words in ((KEY, "Enter your disk recovery key"), (BOTH, "Enter your disk password or disk recovery key"), (WORDS, "Enter your disk password"),
                            (PINS[0], "Enter the PIN to unlock the disk"), (PINS[1], "Enter the PIN to unlock the disk"),
                            ("Please enter security token PIN:", "Enter the security token PIN to unlock the disk"), ("Something else?", "Something else?")):
            self.assertEqual(self.say("prompt_words", text), words)

    def test_help_only_where_the_pin_was_refused(self):
        self.assertEqual(self.say("help_words", KEY), "The PIN can't be used now. The key has 8 groups of 8 letters.")
        self.assertEqual(self.say("more_help_words", KEY), "No key? Undo a Secure Boot change. After wrong PINs, leave the computer on for a while, then restart.")
        # A chip does not count the time it is switched off (seen with an emulated one).
        self.assertIn("leave the computer on", self.say("more_help_words", KEY))
        for text in (BOTH, WORDS, *PINS, "Something else?"):
            self.assertEqual((self.say("help_words", text), self.say("more_help_words", text)), ("", ""), "nothing is known to have been refused")

    def test_a_question_that_comes_back(self):
        for text in (KEY, BOTH, WORDS):
            self.assertEqual(self.say("again_words", text), "That didn't unlock the disk. Try again.")
        self.assertEqual(self.say("again_words", PINS[0]), "The disk is still locked. Enter its PIN.")

    def test_nobody_is_asked_for_a_passphrase(self):
        said = re.findall(r'(?:return|text =) "([^"]+)"', SCRIPT)
        self.assertGreater(len(said), 6)
        for text in said:
            self.assertNotIn("passphrase", text.lower())


if __name__ == "__main__":
    unittest.main(verbosity=2)
