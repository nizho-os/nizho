#!/usr/bin/env python3
"""Make a version one step newer than the one being tested, and offer it to the test machine only.

The start test uses it to see that the version being tested can still update itself. The next version is the tested
image plus one small file. It is signed with a key made for this run. A registry on 127.0.0.1 of the test computer
offers it, for as long as the test runs; nothing is written to ghcr.io. Only the small file and the descriptions of the
image are in that registry: the machine has the rest already, and a program that asks for more gets "not found".

The machine follows ghcr.io/nizho-os/nizho as always. offer() is what its containers settings need so that this name
leads here. The rule for signatures is not part of it, see start_test.py.
"""
import base64
import datetime
import gzip
import hashlib
import http.server
import io
import json
import re
import subprocess
import tarfile
import tempfile
import threading
from pathlib import Path

MARKER = "usr/share/nizho-start-test/next-version"
MANIFEST = "application/vnd.oci.image.manifest.v1+json"
CONFIG = "application/vnd.oci.image.config.v1+json"
LAYER = "application/vnd.oci.image.layer.v1.tar+gzip"
SIGNATURE = "application/vnd.dev.cosign.simplesigning.v1+json"
# The test computer, as a machine with qemu's own network sees it.
HOST = "10.0.2.2"


def digest_of(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def one_file_layer(now):
    """(compressed layer, digest of the uncompressed one) with only MARKER and the folders above it."""
    raw = io.BytesIO()
    with tarfile.open(fileobj=raw, mode="w", format=tarfile.PAX_FORMAT) as tar:
        parts = MARKER.split("/")
        for depth in range(1, len(parts)):
            folder = tarfile.TarInfo("/".join(parts[:depth]))
            folder.type, folder.mode, folder.mtime = tarfile.DIRTYPE, 0o755, int(now.timestamp())
            tar.addfile(folder)
        text = b"made by the start test\n"
        file = tarfile.TarInfo(MARKER)
        file.size, file.mode, file.mtime = len(text), 0o644, int(now.timestamp())
        tar.addfile(file, io.BytesIO(text))
    return gzip.compress(raw.getvalue(), mtime=0), digest_of(raw.getvalue())


def new_key():
    """(private key file's content, public key) of a P-256 key, the kind Nizho signs with."""
    private = subprocess.run(["openssl", "genpkey", "-algorithm", "EC", "-pkeyopt", "ec_paramgen_curve:P-256"],
                             check=True, capture_output=True).stdout
    public = subprocess.run(["openssl", "pkey", "-pubout"], input=private, check=True, capture_output=True).stdout
    return private, public.decode()


def sign(private, data):
    with tempfile.TemporaryDirectory() as tmp:
        key = Path(tmp) / "key"
        key.touch(0o600)
        key.write_bytes(private)
        return subprocess.run(["openssl", "dgst", "-sha256", "-sign", key], input=data, check=True,
                              capture_output=True).stdout


class NextVersion:
    """image: the name the machine follows, without a tag. manifest, config: those of the tested version, as bytes."""

    def __init__(self, image, tag, manifest, config, now=None):
        now = now or datetime.datetime.now(datetime.timezone.utc)
        self.image, self.tag, self.blobs, self.manifests, self.missing = image, tag, {}, {}, []
        old, about = json.loads(manifest), json.loads(config)
        if digest_of(config) != old["config"]["digest"] or old["config"]["mediaType"] != CONFIG or not old["layers"]:
            raise ValueError("not the image's own description")
        layer, inside = one_file_layer(now)
        stamp = now.strftime("%Y-%m-%dT%H:%M:%SZ")
        about["created"] = stamp
        about["rootfs"]["diff_ids"].append(inside)
        about.setdefault("history", []).append({"created": stamp, "created_by": "start test: the next version"})
        about["config"].setdefault("Labels", {})["org.opencontainers.image.version"] = tag + ".next"
        new = {**old, "config": self.blob(json.dumps(about).encode(), CONFIG),
               "layers": old["layers"] + [self.blob(layer, LAYER)]}
        self.digest = self.manifest(new, tag)
        # The signature, in the form and at the place cosign puts it.
        private, self.key = new_key()
        payload = json.dumps({"critical": {"identity": {"docker-reference": image},
                                           "image": {"docker-manifest-digest": self.digest},
                                           "type": "cosign container image signature"}, "optional": None}).encode()
        signed = {**self.blob(payload, SIGNATURE), "annotations": {
            "dev.cosignproject.cosign/signature": base64.b64encode(sign(private, payload)).decode()}}
        about = {"architecture": "", "os": "", "config": {}, "rootfs": {"type": "layers", "diff_ids": [digest_of(payload)]}}
        self.manifest({"schemaVersion": 2, "mediaType": MANIFEST, "config": self.blob(json.dumps(about).encode(), CONFIG),
                       "layers": [signed]}, self.digest.replace(":", "-") + ".sig")
        self.server = None

    def blob(self, data, kind):
        self.blobs[digest_of(data)] = data
        return {"mediaType": kind, "digest": digest_of(data), "size": len(data)}

    def manifest(self, content, tag):
        data = json.dumps(content).encode()
        self.manifests[tag] = self.manifests[digest_of(data)] = data
        return digest_of(data)

    def answer(self, path):
        """(status, kind, content) for a path of the registry protocol; reading only."""
        if path in ("/v2", "/v2/"):
            return 200, "application/json", b"{}"
        found = re.fullmatch(r"/v2/next/(manifests|blobs)/([A-Za-z0-9_.:-]+)", path)
        kind, name = found.groups() if found else (None, None)
        data = (self.manifests if kind == "manifests" else self.blobs).get(name)
        if data is None:
            self.missing.append(path)
            return 404, "application/json", b'{"errors":[{"code":"NOT_FOUND"}]}'
        return 200, MANIFEST if kind == "manifests" else "application/octet-stream", data

    def start(self):
        me = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                status, kind, data = me.answer(self.path.split("?")[0])
                self.send_response(status)
                self.send_header("Content-Type", kind)
                self.send_header("Content-Length", str(len(data)))
                self.send_header("Docker-Distribution-API-Version", "registry/2.0")
                if status == 200:
                    self.send_header("Docker-Content-Digest", digest_of(data))
                self.end_headers()
                if self.command != "HEAD":
                    self.wfile.write(data)

            do_HEAD = do_GET

            def log_message(self, *_):
                pass

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        return self.server.server_port

    def stop(self):
        if self.server:
            self.server.shutdown()
            self.server.server_close()

    def offer(self, host=HOST):
        """{file: content} for the machine's containers settings."""
        here = f"{host}:{self.server.server_port}/next"
        return {"/etc/containers/registries.conf.d/start-test.conf":
                f'[[registry]]\nprefix = "{self.image}"\nlocation = "{here}"\ninsecure = true\n',
                "/etc/containers/registries.d/start-test.yaml":
                f"docker:\n  {here}:\n    use-sigstore-attachments: true\n"}


def fetch(image, tag, digest):
    """The next version after image@digest. Reads the two descriptions from the registry, as anyone can."""
    def read(*more):
        return subprocess.run(["skopeo", "inspect", *more, "--raw", f"docker://{image}@{digest}"], check=True,
                              capture_output=True, timeout=300).stdout
    manifest = read()
    if digest_of(manifest) != digest:
        raise ValueError("the registry sent another image")
    return NextVersion(image, tag, manifest, read("--config"))
