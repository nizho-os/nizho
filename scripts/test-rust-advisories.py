#!/usr/bin/env python3
"""check-rust-advisories.py against made-up answers; nothing is asked on the internet."""
import importlib.util
import unittest
from pathlib import Path

SPEC = importlib.util.spec_from_file_location("check", Path(__file__).with_name("check-rust-advisories.py"))
check = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(check)


def report(name, informational=None, **more):
    return {"summary": "a summary", "affected": [{"package": {"name": name}, "ranges": [{"events": [{"introduced": "0"}, {"fixed": "2.0"}]}],
                                                  "database_specific": {"informational": informational}}], **more}


class Reports(unittest.TestCase):
    def lines(self, found, hits, details):
        def ask(path, body=None):
            if path == "querybatch":
                return {"results": [{"vulns": [{"id": i} for i in hits.get(q["package"]["name"], [])]} for q in body["queries"]]}
            return details[path.removeprefix("vulns/")]
        return check.reports(found, ask)

    def test_a_fault_is_a_fault_and_a_note_is_a_note(self):
        found = {("bad", "1.0"): ["a/Cargo.lock"], ("old", "1.0"): ["b/Cargo.lock"], ("fine", "1.0"): ["a/Cargo.lock"]}
        lines = self.lines(found, {"bad": ["R-1"], "old": ["R-2"]}, {"R-1": report("bad"), "R-2": report("old", "unmaintained")})
        self.assertEqual([fault for fault, _ in lines], [True, False])
        self.assertIn("bad 1.0: R-1 a summary | fixed in 2.0 | a/Cargo.lock", lines[0][1])

    def test_a_report_without_a_kind_or_a_matching_name_counts_as_a_fault(self):
        lines = self.lines({("x", "1"): ["Cargo.lock"]}, {"x": ["R-1"]}, {"R-1": {"affected": []}})
        self.assertEqual([fault for fault, _ in lines], [True])

    def test_one_report_under_two_names_is_listed_once_and_a_withdrawn_one_not_at_all(self):
        details = {"GHSA-1": report("x", aliases=["R-1"]), "R-1": report("x", aliases=["GHSA-1"]), "R-9": report("x", withdrawn="2026-01-01")}
        self.assertEqual(len(self.lines({("x", "1"): ["Cargo.lock"]}, {"x": ["GHSA-1", "R-1", "R-9"]}, details)), 1)

    def test_a_short_answer_is_not_taken_for_no_reports(self):
        with self.assertRaises(ValueError):
            check.reports({("x", "1"): ["Cargo.lock"]}, lambda path, body=None: {"results": []})

    def test_an_answer_that_goes_on_elsewhere_is_not_taken_for_the_whole(self):
        with self.assertRaises(ValueError):
            check.reports({("x", "1"): ["Cargo.lock"]}, lambda path, body=None: {"results": [{"next_page_token": "more"}]})

    def test_this_repository_has_libraries_to_ask_about(self):
        found = check.libraries(Path(__file__).resolve().parent.parent)
        self.assertGreater(len(found), 100)
        self.assertFalse([name for name, _ in found if name.startswith("nizho")])


if __name__ == "__main__":
    unittest.main()
