#!/usr/bin/env python3
"""Known answers for nizho-send-quick, worked out a second time with other code.

    python3 -I scripts/quick-vectors.py          check src/tests/vectors.txt against this script
    python3 -I scripts/quick-vectors.py write    write it again

The Rust crate uses the RustCrypto crates and prost. This script uses quick_phone.py: the Python
package `cryptography` (OpenSSL), and every protocol message written byte by byte from the public
descriptions (google/ukey2's README, NearDrop's PROTOCOL.md, Chromium's rule for the four
digits). If both arrive at the same bytes, neither misread them in its own way.
Nothing here is random: the "random" values are fixed, so the file never changes.
"""
import base64
import hashlib
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from cryptography.hazmat.primitives.asymmetric import ec  # noqa: E402
from cryptography.hazmat.primitives.ciphers.aead import AESGCM  # noqa: E402
from cryptography.hazmat.primitives.serialization import Encoding, PublicFormat  # noqa: E402
from quick_phone import blob, digits, hkdf, keys, number, public_key_message, seal, ukey  # noqa: E402

OUT = Path(__file__).resolve().parent.parent / "nizho-shell/nizho-send-quick/src/tests/vectors.txt"


def scalar_where(test, start):
    """The first private number from `start` whose public point passes `test`."""
    n = start
    while True:
        private = ec.derive_private_key(n, ec.SECP256R1())
        if test(private.public_key().public_numbers()):
            return n, private
        n += 1


def exchange(name, client_n, server_n, lines):
    client = ec.derive_private_key(client_n, ec.SECP256R1())
    server = ec.derive_private_key(server_n, ec.SECP256R1())
    client_random = hashlib.sha256(b"client random " + name.encode()).digest()
    server_random = hashlib.sha256(b"server random " + name.encode()).digest()
    finish = ukey(4, blob(1, public_key_message(client)))
    commitment = number(1, 100) + blob(2, hashlib.sha512(finish).digest())
    init = ukey(2, number(1, 1) + blob(2, client_random) + blob(3, commitment) + blob(4, b"AES_256_CBC-HMAC_SHA256"))
    server_init = ukey(3, number(1, 1) + blob(2, server_random) + number(3, 100) + blob(4, public_key_message(server)))
    shared = client.exchange(ec.ECDH(), server.public_key())
    assert shared == server.exchange(ec.ECDH(), client.public_key())
    secret = hashlib.sha256(shared).digest()
    auth = hkdf(secret, b"UKEY2 v1 auth", init + server_init)
    next_secret = hkdf(secret, b"UKEY2 v1 next", init + server_init)
    ours, theirs = keys(next_secret, b"client"), keys(next_secret, b"server")
    keep_alive = number(1, 1) + blob(2, number(1, 5) + blob(6, number(1, 0)))
    iv = hashlib.sha256(b"iv " + name.encode()).digest()[:16]
    lines += [
        (f"{name}.client_scalar", client_n.to_bytes(32, "big")),
        (f"{name}.client_random", client_random),
        (f"{name}.client_init", init),
        (f"{name}.client_finish", finish),
        (f"{name}.server_init", server_init),
        (f"{name}.shared_x", shared),
        (f"{name}.digits", digits(auth).encode()),
        (f"{name}.message", keep_alive),
        (f"{name}.iv", iv),
        (f"{name}.sealed_by_us_1", seal(*ours, keep_alive, 1, iv)),
        (f"{name}.sealed_by_us_2", seal(*ours, b"", 2, iv)),
        (f"{name}.sealed_by_phone_1", seal(*theirs, keep_alive, 1, iv)),
        (f"{name}.sealed_by_phone_2", seal(*theirs, keep_alive, 2, iv[::-1])),
    ]


def build():
    lines = []
    # The code on the screen.
    for name, n in (("code_a", 0x1F00D), ("code_b", 0xB0A7)):
        private = ec.derive_private_key(n, ec.SECP256R1())
        key = b"\x00\x00" + private.public_key().public_bytes(Encoding.X962, PublicFormat.CompressedPoint)
        mark = hkdf(key, b"", b"advertisingContext", 16)
        name_key = hkdf(key, b"", b"encryptionKey", 16)
        nonce = hashlib.sha256(b"nonce " + name.encode()).digest()[:12]
        phone = "Asha's phone" if name == "code_a" else "நிழல்"
        lines += [
            (f"{name}.key", key),
            (f"{name}.link", ("https://quickshare.google/qrcode#key=" + base64.urlsafe_b64encode(key).decode().rstrip("=")).encode()),
            (f"{name}.mark", mark),
            (f"{name}.hidden_name", phone.encode()),
            (f"{name}.hidden_record", nonce + AESGCM(name_key).encrypt(nonce, phone.encode(), mark)),
        ]
    # The key exchange. One plain pair of keys, and pairs whose coordinates are awkward to write:
    # a first byte of zero (Java leaves it out) and a first bit of one (Java puts a zero in front).
    exchange("plain", 0xC0FFEE, 0xBEEF, lines)
    short_n, _ = scalar_where(lambda p: p.x >> 248 == 0 and p.y >> 255 == 1, 1000)
    high_n, _ = scalar_where(lambda p: p.x >> 255 == 1 and p.y >> 248 == 0, 5000)
    exchange("awkward", short_n, high_n, lines)
    exchange("awkward_back", high_n, short_n, lines)
    # The four digits alone.
    for i, auth in enumerate([bytes(32), bytes([255]) * 32, bytes(range(32)), bytes(range(224, 256)), hashlib.sha256(b"digits").digest()]):
        lines += [(f"digits_{i}.auth", auth), (f"digits_{i}.digits", digits(auth).encode())]
    return "".join(f"{name} = {value.hex()}\n" for name, value in lines)


if __name__ == "__main__":
    text = build()
    if sys.argv[1:] == ["write"]:
        OUT.write_text(text)
    elif OUT.read_text() != text:
        sys.exit(f"{OUT} is not what this script works out. Run it with: write")
    print(f"{len(text.splitlines())} known answers")
