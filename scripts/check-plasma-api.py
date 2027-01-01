#!/usr/bin/env python3
"""Checks that every Plasma type and name the top bar menu uses is in the installed modules.

Most of these modules are Plasma's own private ones: a Plasma update may rename something, and QML would then
show a blank value instead of failing. Each adapter in desktop/plasma-quicksettings/contents/ui/backend/ lists
what it uses:

    // plasma-api: <module> <Type> [property, method or enum value ...]
    // plasma-api-roles: <module> <ModelType> <model role ...>
    // plasma-api-strings: <module> <name ...>
    // plasma-api-lib: <module> <library with more of the module's types>

The names are looked up in the module's .qmltypes. A type the module doesn't describe there (plasma-pa's) is
looked for as a string in the module's library, which is weaker: it shows the name exists, not where.
The same goes for a name missing from a type whose parent class is not in the .qmltypes (GlobalConfig gets
save from KConfig's class).
A model role `name` must be in the model type's enum as `name`, `NameRole` or `nameRole`. A model that has no
such enum (plasma-strings) is checked by string, again the weaker way.
The image build runs this and stops on a mismatch.

    python3 -I scripts/check-plasma-api.py [--qml-dir DIR] [--backend DIR]
"""
import argparse
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BACKEND = ROOT / "desktop" / "plasma-quicksettings" / "contents" / "ui" / "backend"
# Imports an adapter needs no list for: Qt itself, Kirigami (a public framework with a stable API), the
# engines the desktop runs programs and reads devices with, and our own module of the desktop widgets.
PLAIN = ("QtQuick", "QtQml", "org.kde.kirigami", "org.kde.plasma.plasma5support", "org.nizho.widgets")


def blocks(text, kind):
    """Each `kind { ... }` block of a qmltypes file, braces matched."""
    for m in re.finditer(r"\b%s\s*\{" % kind, text):
        depth, i = 1, m.end()
        while depth and i < len(text):
            depth += {"{": 1, "}": -1}.get(text[i], 0)
            i += 1
        yield text[m.end():i - 1]


def components(text):
    """(C++ name, QML names, prototype, member names) for each component."""
    for body in blocks(text, "Component"):
        name = re.search(r'\bname:\s*"([^"]+)"', body)
        if not name:
            continue
        exports = re.search(r"\bexports:\s*\[([^\]]*)\]", body)
        qml = {e.split("/")[-1].split()[0] for e in re.findall(r'"([^"]+)"', exports.group(1))} if exports else set()
        proto = re.search(r'\bprototype:\s*"([^"]+)"', body)
        members = set()
        for kind in ("Property", "Method", "Signal"):
            for b in blocks(body, kind):
                n = re.search(r'\bname:\s*"([^"]+)"', b)
                if n:
                    members.add(n.group(1))
        for b in blocks(body, "Enum"):
            values = re.search(r"\bvalues:\s*[\[{](.*?)[\]}]", b, re.S)
            if values:
                members.update(re.findall(r'"([^"]+)"', values.group(1)))
        yield name.group(1), qml, proto.group(1) if proto else None, members


class Module:
    def __init__(self, qml_dir, uri, extra_libs):
        self.dir = qml_dir / Path(*uri.split("."))
        qmldir = self.dir / "qmldir"
        self.found = qmldir.is_file()
        self.parts, self.libraries = {}, []
        if not self.found:
            return
        for path in self.dir.glob("*.qmltypes"):
            for name, qml, proto, members in components(path.read_text(errors="replace")):
                self.parts[name] = (qml, proto, members)
        for plugin in re.findall(r"^(?:optional )?plugin\s+(\S+)", qmldir.read_text(), re.M):
            self.libraries.append(self.dir / f"lib{plugin}.so")
        libdir = qml_dir.parent.parent  # <libdir>/qt6/qml
        # Any version suffix: the unversioned name comes only with a distribution's -devel package.
        for lib in extra_libs:
            self.libraries += sorted(libdir.glob(lib + "*"))[:1]
        self._bytes = None

    def members(self, qml_name):
        """The names of a type and everything it inherits from, or None when qmltypes don't describe it."""
        found = None
        for name, (qml, proto, members) in self.parts.items():
            # A type can be exported under its own name, or only as its C++ class (Adapter, Device).
            if qml_name not in qml:
                continue
            found = set() if found is None else found
            while name in self.parts:
                _, proto, members = self.parts[name]
                found |= members
                name = proto
        return found

    def open_ended(self, qml_name):
        """True when a type inherits from a class qmltypes don't describe, so its list of names is not complete."""
        for name, (qml, proto, _) in self.parts.items():
            if qml_name in qml:
                while name in self.parts:
                    name = self.parts[name][1]
                if name not in (None, "QObject", "QQuickItem"):
                    return True
        return False

    def has_string(self, word):
        if self._bytes is None:
            self._bytes = b"".join(p.read_bytes() for p in self.libraries if p.is_file())
        return b"\0" + word.encode() + b"\0" in self._bytes or word.encode("utf-16-le") in self._bytes


def read_lists(backend):
    wanted, libs, problems = [], {}, []
    roles, strings = [], []
    for path in sorted(backend.glob("*.qml")):
        text = path.read_text()
        listed = set()
        for m in re.finditer(r"^// plasma-api-(roles|strings): (\S+) (.+)$", text, re.M):
            kind, uri, rest = m.group(1), m.group(2), m.group(3).split()
            listed.add(uri)
            if kind == "roles":
                roles.append((path.name, uri, rest[0], rest[1:]))
            else:
                strings.append((path.name, uri, rest))
        for m in re.finditer(r"^// plasma-api(-lib)?: (\S+) (.+)$", text, re.M):
            is_lib, uri, rest = m.group(1), m.group(2), m.group(3).split()
            if is_lib:
                libs.setdefault(uri, []).extend(rest)
                continue
            listed.add(uri)
            wanted.append((path.name, uri, rest[0], rest[1:]))
        code = re.sub(r"//.*", "", text)
        for uri in re.findall(r"^import\s+([A-Za-z][\w.]*)", code, re.M):
            if not uri.startswith(PLAIN) and uri not in listed:
                problems.append(f"{path.name}: imports {uri} but lists nothing from it")
        used = [(f, f"{t}.", n) for f, _, t, n in wanted + roles] + [(f, "", n) for f, _, n in strings]
        for file, type_name, names in used:
            if file != path.name:
                continue
            for name in names:
                # A signal is used by its handler's name (onSomething).
                if not re.search(r"\b(%s|on%s)\b" % (re.escape(name), re.escape(name[0].upper() + name[1:])), code):
                    problems.append(f"{path.name}: lists {type_name}{name} but does not use it")
        # Where a delegate takes the whole `model`, every role read from it has to be listed.
        read = re.findall(r"\bmodel\.([A-Za-z]\w*)", code) if "required property var model" in code else []
        for role in read:
            known = [n for f, _, _, n in roles if f == path.name] + [n for f, _, n in strings if f == path.name]
            if not any(role in n for n in known):
                problems.append(f"{path.name}: reads model.{role} but no roles or strings line lists it")
    return wanted, roles, strings, libs, problems


def check(qml_dir, backend):
    wanted, roles, strings, libs, problems = read_lists(backend)
    modules = {}

    def module_for(uri):
        if uri not in modules:
            modules[uri] = Module(qml_dir, uri, libs.get(uri, []))
        return modules[uri]

    for file, uri, type_name, names in roles:
        module = module_for(uri)
        members = module.members(type_name) if module.found else None
        for name in names:
            if members is None or not {name, name + "Role", name[0].upper() + name[1:] + "Role"} & members:
                problems.append(f"{file}: {uri} {type_name} has no role {name!r}")
    for file, uri, names in strings:
        module = module_for(uri)
        for name in names:
            if not module.found or not module.has_string(name):
                problems.append(f"{file}: {uri} has no {name!r} in its library")
    for file, uri, type_name, names in wanted:
        module = module_for(uri)
        if not module.found:
            problems.append(f"{file}: module {uri} is not installed")
            continue
        members = module.members(type_name)
        if members is None:
            for word in [type_name] + names:
                if not module.has_string(word):
                    problems.append(f"{file}: {uri} has no {word!r} in its library")
            continue
        for name in names:
            if name not in members and not (module.open_ended(type_name) and module.has_string(name)):
                problems.append(f"{file}: {uri} {type_name} has no {name!r}")
    if not (wanted or roles or strings):
        problems.append(f"no plasma-api lines in {backend}")
    return wanted, problems


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--qml-dir", type=Path)
    ap.add_argument("--backend", type=Path, default=BACKEND)
    args = ap.parse_args()
    qml_dir = args.qml_dir
    if qml_dir is None:
        qml_dir = next((d for d in (Path("/usr/lib64/qt6/qml"), Path("/usr/lib/qt6/qml")) if d.is_dir()), None)
    if qml_dir is None or not qml_dir.is_dir():
        print("no Qt 6 QML directory found", file=sys.stderr)
        return 2
    wanted, problems = check(qml_dir, args.backend)
    for p in problems:
        print("FAIL", p)
    if not problems:
        print(f"OK: {len(wanted)} listed types and their names are in {qml_dir}")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main())
