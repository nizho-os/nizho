#!/usr/bin/env python3
"""Tests scripts/check-plasma-api.py against made-up modules: it passes when the names are there and fails
when a type, a name or a module is missing, or an adapter's list is out of step with its code.

    python3 -I scripts/test-plasma-api.py
"""
import importlib.util
import re
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
spec = importlib.util.spec_from_file_location("api", ROOT / "scripts" / "check-plasma-api.py")
API = importlib.util.module_from_spec(spec)
spec.loader.exec_module(API)

TYPES = '''Module {
    Component {
        name: "BaseThing"
        Property { name: "inherited"; type: "int" }
    }
    Component {
        name: "Thing"
        prototype: "BaseThing"
        exports: ["org.kde.fake/Thing 1.0"]
        Property { name: "percent"; type: "int" }
        Method { name: "toggle"; Parameter { name: "on"; type: "bool" } }
        Enum { name: "State"; values: ["Idle", "Busy"] }
    }
}
'''
ADAPTER = '''// plasma-api: org.kde.fake Thing percent inherited toggle Busy
import QtQuick
import org.kde.fake
QtObject { property var t: Thing { onPercentChanged: toggle(inherited === Thing.Busy || percent) } }
'''


class CheckTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        self.qml = root / "lib" / "qt6" / "qml"
        self.module = self.qml / "org" / "kde" / "fake"
        self.module.mkdir(parents=True)
        (self.module / "qmldir").write_text("module org.kde.fake\nplugin fakeplugin\n")
        (self.module / "fake.qmltypes").write_text(TYPES)
        (self.module / "libfakeplugin.so").write_bytes(b"\0Other\0volume\0" + "Normal".encode("utf-16-le"))
        self.backend = root / "backend"
        self.backend.mkdir()

    def problems(self, adapter=ADAPTER):
        (self.backend / "A.qml").write_text(adapter)
        return API.check(self.qml, self.backend)[1]

    def test_all_present(self):
        self.assertEqual(self.problems(), [])

    def test_a_renamed_property_fails(self):
        (self.module / "fake.qmltypes").write_text(TYPES.replace('"percent"', '"level"'))
        self.assertIn("A.qml: org.kde.fake Thing has no 'percent'", self.problems())

    def test_a_missing_module_fails(self):
        (self.module / "qmldir").unlink()
        self.assertIn("not installed", self.problems()[0])

    def test_a_type_without_qmltypes_is_looked_up_in_the_library(self):
        adapter = "// plasma-api: org.kde.fake Other volume Normal\nimport org.kde.fake\nQtObject { property int v: Other.volume + Other.Normal }\n"
        self.assertEqual(self.problems(adapter), [])
        self.assertIn("has no 'muted'", self.problems(adapter.replace("Other.Normal", "Other.muted").replace("volume Normal", "volume muted"))[0])

    def test_an_import_with_no_list_fails(self):
        self.assertIn("lists nothing", self.problems("import org.kde.fake\nQtObject {}\n")[0])

    def test_a_listed_name_that_is_not_used_fails(self):
        self.assertTrue(any("does not use it" in p for p in self.problems(ADAPTER.replace("toggle(", "other("))))

    def test_a_renamed_model_role_fails(self):
        (self.module / "fake.qmltypes").write_text(TYPES.replace('name: "Thing"\n', 'name: "Thing"\n        Enum { name: "Role"; values: ["SignalRole", "Kind"] }\n'))
        adapter = ("// plasma-api-roles: org.kde.fake Thing Signal Kind\nimport org.kde.fake\n"
                   "Thing { Item { required property var model; property int a: model.Signal + model.Kind } }\n")
        self.assertEqual(self.problems(adapter), [])
        self.assertIn("has no role 'Gone'", self.problems(adapter.replace("Signal", "Gone"))[0])
        self.assertIn("no roles or strings line lists it", self.problems(adapter.replace("+ model.Kind", "+ model.Kind + model.Extra"))[0])

    def test_a_renamed_role_name_known_only_from_the_library_fails(self):
        adapter = "// plasma-api-strings: org.kde.fake volume\nimport org.kde.fake\nItem { property int volume: 0 }\n"
        self.assertEqual(self.problems(adapter), [])
        self.assertIn("has no 'level'", self.problems(adapter.replace("volume", "level"))[0])

    def test_only_the_adapters_import_the_listed_modules(self):
        modules = {uri for _, uri, _, _ in API.read_lists(API.BACKEND)[0]}
        self.assertTrue(modules)
        for path in API.BACKEND.parent.rglob("*.qml"):
            if path.parent == API.BACKEND:
                continue
            imported = set(re.findall(r"^import\s+([A-Za-z][\w.]*)", path.read_text(), re.M))
            self.assertEqual(imported & modules, set(), path.name)


if __name__ == "__main__":
    unittest.main()
