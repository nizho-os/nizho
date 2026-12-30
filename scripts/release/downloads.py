#!/usr/bin/env python3
"""The installer people download: its SHA-256, and whether every place offers exactly that file.

    downloads.py note         write downloads/ for a new ISO (NAME, SHA256, BYTES, VERSION from the environment)
    downloads.py signature    is downloads/SHA256SUMS signed with a key computers trust?
    downloads.py check        the signature, then fetch the whole file from every place and compare size and SHA-256

The folder downloads/ holds SHA256SUMS, SHA256SUMS.sig (made by live-iso.yml, job "sign") and downloads.json, where the
addresses are added by hand. The website offers an ISO only after `check` was green: it then prints what to paste into the
page. The file is read as a stream and not kept. Tests: scripts/test-downloads.py. Steps: docs/MAINTAINER.md.
Exit codes: 0 good, or nothing is offered yet; 1 not good; 2 wrong arguments.
"""
import base64
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
FOLDER = ROOT / "downloads"
SUMS, SIGNATURE, NOTES = FOLDER / "SHA256SUMS", FOLDER / "SHA256SUMS.sig", FOLDER / "downloads.json"
KEYS = ("cosign.pub", "cosign-backup.pub")
NAME = re.compile(r"nizho-(preview|[0-9][0-9.]{0,10}(-preview)?)-20[0-9]{6}\.iso")
VERSION = re.compile(r"[0-9]{2}\.20[0-9]{6}(\.[0-9]{1,7}){0,2}")


class Stop(Exception):
    """Not good, with the reason."""


def tell(text):
    print(text)
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        with open(path, "a") as f:
            f.write(text + "\n\n")


def note():
    name, digest, size, version = (os.environ.get(n, "") for n in ("NAME", "SHA256", "BYTES", "VERSION"))
    if not NAME.fullmatch(name) or not re.fullmatch(r"[0-9a-f]{64}", digest) or not re.fullmatch(r"[1-9][0-9]{0,12}", size) \
            or not VERSION.fullmatch(version):
        raise Stop("NAME, SHA256, BYTES or VERSION is missing or not what it should be")
    FOLDER.mkdir(exist_ok=True)
    SUMS.write_text(f"{digest}  {name}\n")
    NOTES.write_text(json.dumps({"file": name, "bytes": int(size), "build": version, "places": []}, indent=2) + "\n")


def signature():
    try:
        made = base64.b64decode(SIGNATURE.read_bytes(), validate=False)
        with tempfile.NamedTemporaryFile() as f:
            f.write(made)
            f.flush()
            for key in KEYS:
                if (ROOT / key).exists() and subprocess.run(["openssl", "dgst", "-sha256", "-verify", str(ROOT / key), "-signature", f.name,
                                                             str(SUMS)], capture_output=True).returncode == 0:
                    print(f"SHA256SUMS is signed with {key}")
                    return
    except (OSError, ValueError) as e:
        raise Stop(f"the signature could not be read ({e.__class__.__name__})") from e
    raise Stop("SHA256SUMS is not signed with a key computers trust")


def offered():
    """(name, sha256, bytes, places) from the two files, which must agree."""
    try:
        line = re.fullmatch(r"([0-9a-f]{64})  (\S+)\n", SUMS.read_text())
        notes = json.loads(NOTES.read_text())
        name, size, places = notes["file"], notes["bytes"], notes["places"]
    except (OSError, ValueError, KeyError, TypeError) as e:
        raise Stop(f"downloads/ could not be read ({e.__class__.__name__})") from e
    if not line or line.group(2) != name or not NAME.fullmatch(name) or not isinstance(size, int):
        raise Stop("SHA256SUMS and downloads.json do not name the same file")
    if not isinstance(places, list) or not all(isinstance(u, str) for u in places):
        raise Stop("places in downloads.json is not a list of addresses")
    test = os.environ.get("NIZHO_DOWNLOADS_TEST") == "1"
    for url in places:
        parts = urllib.parse.urlsplit(url)
        if parts.scheme != "https" and not (test and parts.hostname == "127.0.0.1"):
            raise Stop(f"{url} does not begin with https")
        if not parts.path.endswith("/" + name):
            raise Stop(f"{url} does not end with {name}")
    if len({urllib.parse.urlsplit(u).netloc for u in places}) < 2:
        raise Stop("two different places are needed, so that one can fail")
    return name, line.group(1), size, places


def fetch(url, size):
    """(bytes, sha256) of what this address gives. Stops soon after the expected size."""
    # SourceForge shows browsers a page and gives other programs the file.
    ask = urllib.request.Request(url, headers={"User-Agent": "curl/8 (download check)"})
    digest, got = hashlib.sha256(), 0
    with urllib.request.urlopen(ask, timeout=60) as answer:
        if "text/html" in answer.headers.get("Content-Type", ""):
            raise Stop("gives a web page, not the file")
        while got <= size:
            piece = answer.read(1 << 20)
            if not piece:
                break
            digest.update(piece)
            got += len(piece)
    return got, digest.hexdigest()


def look_at(url, digest, size):
    """None when this place has the file, or what is wrong."""
    wrong = "no answer"
    for left in (2, 1, 0):
        try:
            got, found = fetch(url, size)
            if got == size:
                return None if found == digest else "another SHA-256: this is not the file we published"
            wrong = f"{'more than ' if got > size else ''}{min(got, size)} bytes instead of {size}"
        except Stop as e:
            wrong = str(e)
        except urllib.error.HTTPError as e:
            wrong = f"the server says {e.code}"
        except OSError as e:
            wrong = f"no complete answer ({e.__class__.__name__})"
        if left:
            time.sleep(0 if os.environ.get("NIZHO_DOWNLOADS_TEST") == "1" else 30)
    return wrong


def check():
    if not FOLDER.exists():
        tell("No installer is offered yet: there is no folder downloads/.")
        return
    signature()
    name, digest, size, places = offered()
    bad = False
    for url in places:
        wrong = look_at(url, digest, size)
        bad = bad or bool(wrong)
        tell(f"{'BAD ' if wrong else 'good'} {url}" + (f": {wrong}" if wrong else ""))
    if bad:
        raise Stop("not every place has the file. Do not offer it on the website, or take the link away")
    tell(f"### {name} may be offered\n\nFor the page:\n\n```\n{name}   {size / 1e9:.1f} GB ({size} bytes)\n" + "\n".join(places) +
         f"\nSHA-256: {digest}\nWindows, in PowerShell: (Get-FileHash .\\{name}).Hash -eq \"{digest}\"\n```")


COMMANDS = {"note": note, "signature": signature, "check": check}


def main(argv):
    if len(argv) != 2 or argv[1] not in COMMANDS:
        print(__doc__, file=sys.stderr)
        return 2
    try:
        COMMANDS[argv[1]]()
    except Stop as e:
        print(f"::error::{' '.join(str(e).split())}")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
