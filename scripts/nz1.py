#!/usr/bin/env python3
"""The phone's side of "nz1" (see nizho-shell/nizho-send-page/src/nz.rs), for the tests.

    python3 scripts/nz1.py vectors   writes nizho-shell/nizho-send-page/web/vectors.json

Needs the `cryptography` package.
"""
import base64
import json
import os
import sys
from pathlib import Path

from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey, X25519PublicKey
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

CHUNK, TAG = 65536, 16
ALPHABET = "23456789abcdefghjkmnpqrstuvwxyz"
RAW = (serialization.Encoding.Raw, serialization.PublicFormat.Raw)


def derive(ikm, salt, info, n=32):
    return HKDF(algorithm=hashes.SHA256(), length=n, salt=salt or None, info=info.encode()).derive(ikm)


def seal(key, plain):
    return ChaCha20Poly1305(key).encrypt(bytes(12), plain, None)


def open_(key, sealed):
    return ChaCha20Poly1305(key).decrypt(bytes(12), sealed, None)


def b64url(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode()


def session_id(k):
    return derive(k, b"", "nz1 id", 8).hex()


class Phone:
    """One browser tab: its key pair, then the session it agreed with the page program."""

    def __init__(self, key_text, secret=None, salt=None):
        self.k = key_text.encode()
        self.secret = X25519PrivateKey.from_private_bytes(secret) if secret else X25519PrivateKey.generate()
        self.public = self.secret.public_key().public_bytes(*RAW)
        self.hello_salt = salt or os.urandom(16)
        self.s = self.sid = None

    def hello(self):
        return self.hello_salt + seal(derive(self.k, self.hello_salt, "nz1 hello"), self.public)

    def hello_path(self):
        return f"/h/{session_id(self.k)}/{b64url(self.hello())}"

    def take(self, answer):
        """The page program's answer to hello. Returns None, or the reason for being turned away."""
        plain = open_(derive(self.k, self.hello_salt, "nz1 hello answer"), answer)
        if plain[0] == 2:
            return plain[1:].decode()
        theirs = plain[1:33]
        shared = self.secret.exchange(X25519PublicKey.from_public_bytes(theirs))
        self.s = derive(shared + self.k, self.public + theirs, "nz1 session")
        self.sid = derive(self.s, b"", "nz1 sid", 16).hex()
        return None

    def ask(self, message, salt=None):
        """(salt, path) for one sealed question."""
        salt = salt or os.urandom(16)
        sealed = salt + seal(derive(self.s, salt, "nz1 ask"), json.dumps(message).encode())
        return salt, f"/t/{self.sid}/{b64url(sealed)}"

    def answer(self, salt, kind, body):
        return json.loads(open_(derive(self.s, salt, f"nz1 answer|{kind}"), body))

    def open_stream(self, salt, what, n, size, body):
        """The whole file, or an exception if anything about it is wrong."""
        fsalt, rest = body[:16], body[16:]
        aead = ChaCha20Poly1305(derive(self.s, salt + fsalt, f"nz1 {what}|{n}|{size}"))
        total = max(1, -(-size // CHUNK))
        out, at = [], 0
        for i in range(total):
            last = i == total - 1
            length = (size - CHUNK * (total - 1) if last else CHUNK) + TAG
            out.append(aead.decrypt(i.to_bytes(11, "big") + bytes([last]), rest[at:at + length], None))
            at += length
        if at != len(rest):
            raise ValueError("more data than the file has")
        return b"".join(out)


def laptop_accept(k, salt, theirs, secret):
    """The page program's half, for the vectors only."""
    key = X25519PrivateKey.from_private_bytes(secret)
    ours = key.public_key().public_bytes(*RAW)
    shared = key.exchange(X25519PublicKey.from_public_bytes(theirs))
    s = derive(shared + k, theirs + ours, "nz1 session")
    return seal(derive(k, salt, "nz1 hello answer"), b"\x01" + ours), s


def vectors():
    key_text = "k7qm4xpt9wrd5hcv3tnk"
    phone = Phone(key_text, secret=bytes(range(1, 33)), salt=bytes(range(16)))
    laptop_secret = bytes(range(101, 133))
    hello = phone.hello()
    answer, s = laptop_accept(phone.k, phone.hello_salt, phone.public, laptop_secret)
    assert phone.take(answer) is None and phone.s == s
    ask_plain = '{"ask": "state", "have": ""}'
    ask_salt = bytes(range(50, 66))
    ask = ask_salt + seal(derive(s, ask_salt, "nz1 ask"), ask_plain.encode())
    fsalt = bytes(range(70, 86))
    plain = bytes(i % 251 for i in range(CHUNK + 5))
    aead = ChaCha20Poly1305(derive(s, ask_salt + fsalt, f"nz1 file|0|{len(plain)}"))
    wire = aead.encrypt(bytes(11) + b"\x00", plain[:CHUNK], None) + aead.encrypt((1).to_bytes(11, "big") + b"\x01", plain[CHUNK:], None)
    return {"key_text": key_text, "id": session_id(phone.k), "phone_secret": bytes(range(1, 33)).hex(),
            "phone_public": phone.public.hex(), "hello_salt": phone.hello_salt.hex(), "hello": hello.hex(),
            "laptop_secret": laptop_secret.hex(), "hello_answer": answer.hex(), "session_key": s.hex(), "sid": phone.sid,
            "ask_salt": ask_salt.hex(), "ask_plain": ask_plain, "ask": ask.hex(),
            "answer": seal(derive(s, ask_salt, "nz1 answer|state"), b'{"state":"number","number":47}').hex(),
            "fsalt": fsalt.hex(), "file_digest": derive(wire, b"", "nz1 test").hex()}


if __name__ == "__main__":
    if sys.argv[1:] == ["vectors"]:
        out = Path(__file__).resolve().parent.parent / "nizho-shell/nizho-send-page/web/vectors.json"
        out.write_text(json.dumps(vectors(), indent=1) + "\n")
        print(out)
    else:
        sys.exit(__doc__)
