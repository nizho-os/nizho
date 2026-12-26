#!/usr/bin/env python3
"""Known security reports for the Rust libraries in this repository's Cargo.lock files.

Asks https://api.osv.dev for every library and version, and sends nothing else. Ends with 1 when a report about a
security fault applies, with 2 when the answer could not be had, and with 0 otherwise. Notes that are no fault by
themselves (a library nobody maintains any more) are listed only.

  scripts/check-rust-advisories.py [folder]
"""
import json
import subprocess
import sys
import tomllib
import urllib.request
from pathlib import Path

API = "https://api.osv.dev/v1/"


def ask(path, body=None):
    data = None if body is None else json.dumps(body).encode()
    request = urllib.request.Request(API + path, data, {"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return json.load(answer)


def libraries(root):
    """(name, version) -> the lock files that hold it. Our own crates have no source and are left out."""
    found = {}
    files = subprocess.run(["git", "-C", str(root), "ls-files", "-z", "*Cargo.lock"], capture_output=True, text=True, check=True)
    for name in filter(None, files.stdout.split("\0")):
        for package in tomllib.loads((root / name).read_text()).get("package", []):
            if "source" in package:
                found.setdefault((package["name"], package["version"]), []).append(name)
    return found


def reports(found, ask=ask):
    """[(is a fault, line to print)], one for each library and report."""
    keys, lines, seen = sorted(found), [], set()
    for start in range(0, len(keys), 500):
        part = keys[start:start + 500]
        queries = [{"package": {"ecosystem": "crates.io", "name": n}, "version": v} for n, v in part]
        results = ask("querybatch", {"queries": queries})["results"]
        if len(results) != len(part):
            raise ValueError("the answer does not match the question")
        for key, result in zip(part, results):
            if result.get("next_page_token"):
                raise ValueError(f"more reports about {key[0]} than one answer holds")
            for hit in result.get("vulns", []):
                report = ask("vulns/" + hit["id"])
                names = {hit["id"], *(report.get("aliases") or [])}
                if report.get("withdrawn") or any((key, n) in seen for n in names):
                    continue
                seen.update((key, n) for n in names)
                affected = [a for a in report.get("affected", []) if a.get("package", {}).get("name") == key[0]]
                note = bool(affected) and all((a.get("database_specific") or {}).get("informational") for a in affected)
                fixed = sorted({e["fixed"] for a in affected for r in a.get("ranges", []) for e in r.get("events", []) if "fixed" in e})
                lines.append((not note, f"{'note ' if note else 'FAULT'} {key[0]} {key[1]}: {hit['id']} {report.get('summary') or ''}"
                                        f" | fixed in {', '.join(fixed) or 'no version yet'} | {', '.join(found[key])}"))
    return lines


def main():
    root = Path(sys.argv[1] if len(sys.argv) > 1 else Path(__file__).resolve().parent.parent)
    found = libraries(root)
    if not found:
        print("no libraries found")
        return 2
    try:
        lines = reports(found)
    except (OSError, ValueError, KeyError) as error:
        print(f"could not ask osv.dev: {error}")
        return 2
    for _, line in lines:
        print(line)
    faults = sum(fault for fault, _ in lines)
    print(f"{len(found)} libraries, {faults} faults, {len(lines) - faults} notes")
    return 1 if faults else 0


if __name__ == "__main__":
    sys.exit(main())
