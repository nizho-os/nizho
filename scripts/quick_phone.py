"""A pretend Android phone for the Quick Share way of Send to phone: the tests' second opinion.

Written for these tests from the public descriptions (google/ukey2's README, NearDrop's
PROTOCOL.md, RFC 6762), with the Python package `cryptography` (OpenSSL) and every message
written and read byte by byte. It shares no code with nizho-send-quick, which uses the RustCrypto
crates and prost: where the two agree, neither misread the protocol in its own way.

Used by quick-vectors.py (known answers) and test-send-quick.py (a private network).
`Receiver` below takes a file as a phone does; what it says, and when, is up to the test.
"""
import base64
import hashlib
import hmac
import os
import socket
import struct

from cryptography.hazmat.primitives import hashes, padding
from cryptography.hazmat.primitives.asymmetric import ec
from cryptography.hazmat.primitives.ciphers import Cipher, algorithms, modes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

GROUP, PORT = "224.0.0.251", 5353
SERVICE = [b"_FC9F5ED42C8A", b"_tcp", b"local"]


def varint(n):
    n &= (1 << 64) - 1
    out = b""
    while True:
        out += bytes([n & 127 | (128 if n > 127 else 0)])
        n >>= 7
        if not n:
            return out


def number(field, value):
    return varint(field << 3) + varint(value)


def blob(field, value):
    return varint(field << 3 | 2) + varint(len(value)) + value


def hkdf(key, salt, info, length=32):
    return HKDF(algorithm=hashes.SHA256(), length=length, salt=salt, info=info).derive(key)


def java_number(n):
    """BigInteger.toByteArray(): shortest two's complement."""
    return n.to_bytes(n.bit_length() // 8 + 1, "big")


def public_key_message(private):
    numbers = private.public_key().public_numbers()
    point = blob(1, java_number(numbers.x)) + blob(2, java_number(numbers.y))
    return number(1, 1) + blob(2, point)


def ukey(kind, data):
    return number(1, kind) + blob(2, data)


def digits(auth):
    value, multiplier = 0, 1
    for byte in auth:
        signed = byte - 256 if byte > 127 else byte
        # C++ and Java cut toward zero; Python's % does not.
        value = value + signed * multiplier
        value = abs(value) % 9973 * (1 if value >= 0 else -1)
        multiplier = multiplier * 31 % 9973
    return "%04d" % abs(value)


def keys(next_secret, side):
    d2d = hkdf(next_secret, hashlib.sha256(b"D2D").digest(), side)
    salt = hashlib.sha256(b"SecureMessage").digest()
    return hkdf(d2d, salt, b"ENC:2"), hkdf(d2d, salt, b"SIG:1")


def seal(cipher_key, mac_key, message, sequence, iv):
    inner = blob(1, message) + number(2, sequence)
    padder = padding.PKCS7(128).padder()
    padded = padder.update(inner) + padder.finalize()
    encryptor = Cipher(algorithms.AES(cipher_key), modes.CBC(iv)).encryptor()
    body = encryptor.update(padded) + encryptor.finalize()
    header = number(1, 1) + number(2, 2) + blob(5, iv) + blob(6, number(1, 13) + number(2, 1))
    header_and_body = blob(1, header) + blob(2, body)
    return blob(1, header_and_body) + blob(2, hmac.new(mac_key, header_and_body, hashlib.sha256).digest())


def fields(data):
    """A protocol buffer message as {field number: [values]}; a value is a number or bytes."""
    out, at = {}, 0
    while at < len(data):
        key, shift = 0, 0
        while True:
            key |= (data[at] & 127) << shift
            at, shift = at + 1, shift + 7
            if data[at - 1] < 128:
                break
        field, kind = key >> 3, key & 7
        if kind == 0:
            value, shift = 0, 0
            while True:
                value |= (data[at] & 127) << shift
                at, shift = at + 1, shift + 7
                if data[at - 1] < 128:
                    break
        elif kind == 2:
            length, shift = 0, 0
            while True:
                length |= (data[at] & 127) << shift
                at, shift = at + 1, shift + 7
                if data[at - 1] < 128:
                    break
            value, at = data[at:at + length], at + length
            if len(value) != length:
                raise ValueError("a field runs past the message")
        else:
            raise ValueError("a kind of field these messages do not use")
        out.setdefault(field, []).append(value)
    return out


def code_values(key):
    """The mark and the name key of a code, from the bytes in its link."""
    return hkdf(key, b"", b"advertisingContext", 16), hkdf(key, b"", b"encryptionKey", 16)


def endpoint_info(key, name, hidden=False, mark=None):
    """What a phone that scanned the code announces. `mark` replaces the right one."""
    right, name_key = code_values(key)
    filler = os.urandom(16)
    if hidden:
        nonce = os.urandom(12)
        record = nonce + AESGCM(name_key).encrypt(nonce, name.encode(), right)
        return bytes([0x10 | 1 << 1]) + filler + bytes([1, len(record)]) + record
    record = right if mark is None else mark
    return bytes([1 << 1]) + filler + bytes([len(name.encode())]) + name.encode() + bytes([1, len(record)]) + record


def dns_name(labels):
    return b"".join(bytes([len(label)]) + label for label in labels) + b"\0"


def announcement(instance, host, port, address, info, ttl=120):
    """One mDNS answer packet: PTR, SRV, TXT and A, as a phone sends them together."""
    service, instance_name, host_name = dns_name(SERVICE), dns_name([instance] + SERVICE), dns_name([host, b"local"])
    txt = b"n=" + base64.urlsafe_b64encode(info).rstrip(b"=")

    def record(name, kind, data):
        return name + struct.pack(">HHIH", kind, 0x8001, ttl, len(data)) + data

    records = [
        record(service, 12, instance_name),
        record(instance_name, 33, struct.pack(">HHH", 0, 0, port) + host_name),
        record(instance_name, 16, bytes([len(txt)]) + txt),
        record(host_name, 1, socket.inet_aton(address)),
    ]
    return struct.pack(">HHHHHH", 0, 0x8400, 0, len(records), 0, 0) + b"".join(records)


def group_socket(card, source=None):
    """A socket that hears the mDNS group on one card and sends to it from `source`."""
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_BINDTODEVICE, card.encode())
    s.bind((source or GROUP, PORT))
    request = struct.pack("4s4si", socket.inet_aton(GROUP), socket.inet_aton(source or "0.0.0.0"), socket.if_nametoindex(card))
    if source is None:
        s.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, request)
    s.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_IF, request)
    s.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_TTL, 255)
    s.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_LOOP, 0)
    return s


class Session:
    """The phone's end of one connection, after its half of the key exchange."""

    def __init__(self, connection):
        self.file = connection.makefile("rwb")
        request = fields(fields(self.read_plain())[2][0])
        assert request[1] == [1], "the first frame is a connection request"
        about = fields(request[2][0])
        self.laptop_name = about[2][0].decode()
        self.laptop_info = about[6][0]
        client_init = self.read_plain()
        message = fields(client_init)
        assert message[1] == [2], "the second frame is the key exchange's first message"
        init = fields(message[2][0])
        assert init[1] == [1] and len(init[2][0]) == 32 and init[4] == [b"AES_256_CBC-HMAC_SHA256"]
        commitments = [fields(c) for c in init[3]]
        commitment = next(c[2][0] for c in commitments if c[1] == [100])

        private = ec.generate_private_key(ec.SECP256R1())
        server_init = ukey(3, number(1, 1) + blob(2, os.urandom(32)) + number(3, 100) + blob(4, public_key_message(private)))
        self.write_plain(server_init)
        finish = self.read_plain()
        assert hashlib.sha512(finish).digest() == commitment, "the third message is the one promised in the first"
        point = fields(fields(fields(fields(finish)[2][0])[1][0])[2][0])
        theirs = ec.EllipticCurvePublicNumbers(int.from_bytes(point[1][0], "big"), int.from_bytes(point[2][0], "big"), ec.SECP256R1()).public_key()
        secret = hashlib.sha256(private.exchange(ec.ECDH(), theirs)).digest()
        auth = hkdf(secret, b"UKEY2 v1 auth", client_init + server_init)
        next_secret = hkdf(secret, b"UKEY2 v1 next", client_init + server_init)
        self.digits = digits(auth)
        self.theirs, self.ours = keys(next_secret, b"client"), keys(next_secret, b"server")
        self.sent = self.received = 0
        self.write_plain(number(1, 1) + blob(2, number(1, 2) + blob(3, number(1, 0) + number(3, 1))))
        response = fields(fields(self.read_plain())[2][0])
        assert response[1] == [2] and fields(response[3][0])[3] == [1], "the laptop accepts the connection"

    def read_plain(self):
        length, = struct.unpack(">I", self.file.read(4))
        return self.file.read(length)

    def write_plain(self, frame):
        self.file.write(struct.pack(">I", len(frame)) + frame)
        self.file.flush()

    def send(self, message):
        """One sealed frame to the laptop."""
        self.sent += 1
        self.write_plain(seal(*self.ours, message, self.sent, os.urandom(16)))

    def receive(self):
        """The laptop's next frame, opened: {field: [values]} of its inner "V1 frame"."""
        outer = fields(self.read_plain())
        header_and_body, signature = outer[1][0], outer[2][0]
        assert hmac.compare_digest(hmac.new(self.theirs[1], header_and_body, hashlib.sha256).digest(), signature), "the laptop's signature"
        inner = fields(header_and_body)
        header = fields(inner[1][0])
        assert header[1] == [1] and header[2] == [2], "signed and encrypted as agreed"
        decryptor = Cipher(algorithms.AES(self.theirs[0]), modes.CBC(header[5][0])).decryptor()
        unpadder = padding.PKCS7(128).unpadder()
        plain = unpadder.update(decryptor.update(inner[2][0]) + decryptor.finalize()) + unpadder.finalize()
        message = fields(plain)
        self.received += 1
        assert message[2] == [self.received], "the laptop's frames are numbered 1, 2, 3 ..."
        return fields(fields(message[1][0])[2][0])

    def keep_alive(self, ack):
        self.send(number(1, 1) + blob(2, number(1, 5) + blob(6, number(1, int(ack)))))

    def message(self, identity, data):
        """A negotiation message, as the two frames Android sends: all of it, then an empty end."""
        for offset, body, last in ((0, data, 0), (len(data), b"", 1)):
            header = number(1, identity) + number(2, 1) + number(3, len(data))
            chunk = number(1, last) + number(2, offset) + blob(3, body)
            transfer = number(1, 1) + blob(2, header) + blob(3, chunk)
            self.send(number(1, 1) + blob(2, number(1, 3) + blob(4, transfer)))


PAIRED_KEY, PAIRED_KEY_RESULT, INTRODUCTION, RESPONSE, CANCEL = 3, 4, 1, 2, 6
ACCEPT, REJECT, NO_ROOM, UNSUPPORTED, TIMED_OUT = 1, 2, 3, 4, 5


class Receiver(Session):
    """A phone that is offered one file. `got` is every byte of contents it ever received."""

    def __init__(self, connection):
        super().__init__(connection)
        self.connection = connection
        self.got = bytearray()
        self.whole = False
        self.told = None
        self.heard = []
        self.left = False
        self.next_id = 500
        self.signature = None

    def say(self, kind, status=None):
        """One of Quick Share's own messages."""
        inner = number(1, kind) + (blob(3, number(1, status)) if status is not None else b"")
        self.next_id += 1
        self.message(self.next_id, number(1, 1) + blob(2, inner))

    def leave(self):
        self.send(number(1, 1) + blob(2, number(1, 6) + blob(7, b"")))

    def acknowledge(self, identity):
        self.send(number(1, 1) + blob(2, number(1, 3) + blob(4, number(1, 3) + blob(2, number(1, identity)))))

    def take(self):
        """The laptop's next frame. False when it has closed."""
        try:
            frame = self.receive()
        except (struct.error, KeyError, ConnectionResetError):
            return False
        kind = frame[1][0]
        if kind == 6:
            self.left = True
        elif kind == 3:
            transfer = fields(frame[4][0])
            header, chunk = fields(transfer[2][0]), fields(transfer[3][0])
            body = chunk.get(3, [b""])[0]
            if header[2] == [2]:
                assert self.told, "a file before its introduction"
                assert header[1] == [self.told["payload"]] and header[3] == [self.told["size"]], "the file that was announced"
                assert chunk.get(2, [0]) == [len(self.got)], "the pieces in order"
                self.got += body
                self.whole |= chunk.get(1) == [1]
            elif body:
                said = fields(fields(body)[2][0])
                self.heard.append(said[1][0])
                if said[1] == [INTRODUCTION]:
                    files = fields(said[2][0])[1]
                    assert len(files) == 1
                    about = fields(files[0])
                    self.told = {"name": about[1][0].decode(), "kind": about.get(2, [0])[0], "payload": about[3][0], "size": about[4][0], "mime": about[5][0].decode()}
                elif said[1] == [PAIRED_KEY]:
                    self.signature = fields(said[4][0]).get(4)
        return True

    def asks(self):
        """Up to the introduction. From here on a real phone asks and shows its digits."""
        self.say(PAIRED_KEY)
        self.say(PAIRED_KEY_RESULT)
        while not self.told:
            assert self.take(), "the laptop left before the introduction"
        assert self.heard == [PAIRED_KEY, PAIRED_KEY_RESULT, INTRODUCTION]
        assert self.signature is None, "nothing is signed: the phone has to ask"

    def takes_all(self):
        while not self.whole:
            assert self.take(), "the laptop left before the end of the file"

    def rest(self):
        while self.take():
            pass
