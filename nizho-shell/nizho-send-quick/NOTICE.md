# nizho-send-quick: where its parts come from

Nizho's own code here is GPL-3.0-only, like the rest of the repository. Two parts come from
other people. Their licence texts are in `THIRD-PARTY-LICENSES.txt` in this folder.

## quickie-core (MIT)

From https://github.com/aarmn/quickie, commit `ebe60cbc2792f82ee8c2ef8f36fbbe036dab2e89`
(20 Dec 2026), Copyright (c) 2026 aarmn. The project offers MIT or Apache-2.0; Nizho takes it
under MIT. Only the sending half was looked at; nothing of its receiving half, its discovery,
its Bluetooth part or its programs is here.

| In this crate | Ported from | What changed |
|---|---|---|
| `src/channel.rs`: `Hello` (our half of UKEY2), the key derivation in `Session::from_shared` and `Keys`, `seal_with`, `unseal`, `digits_of`, `number`, `coordinate`, `encode_key`, `decode_key` | `crates/quickie-core/src/crypto.rs`: `Ukey2Client`, `SessionKeys::derive`, `Sealer`, `Opener`, `pin_from_auth_string`, `signed_be`, `coord32`, `encode_public_key`, `decode_public_key` | See the list below |
| `src/channel.rs`: `connect_by` (the order of the first messages), `payload` (joining a message's pieces), `message`, `file_chunk`, `keep_alive`, `disconnect` | `src/outbound.rs`: `send_to`, `await_connection_response`; `src/transport.rs`: `decode_offline`, `SecureWriter` | Blocking, no tokio; limits and the gate added |
| `src/wire.rs`: `read_frame`, `write_frame` | `src/transport.rs`: the same names | Blocking; a limit and a deadline for each call |
| `src/send.rs`: the order of the messages after the key exchange; `src/share.rs`: the made-up "paired key" messages and the fields of the introduction | `src/outbound.rs`: `send_to`, `run_session`; `src/transport.rs`: `paired_key_encryption`, `paired_key_result` | One file only. The number is chosen before the phone's answer is waited for. The end is new: see 14 |
| `src/talk.rs`: a sign of life every 10 seconds, and answers to the phone's | `src/outbound.rs`: `next_sharing`, `handle_common` | Written again around `poll`; only the idea and the 10 seconds are from there |

Changes made while porting, each after reading the original line by line:

1. **Newer cryptography crates** (p256 0.14, aes 0.9, cbc 0.2, hmac 0.13, hkdf 0.13, sha2 0.11)
   and random bytes straight from the kernel (`getrandom`) instead of the `rand` crate.
2. **No `expect` or index on anything a stranger sent.** The original's `signed_be` indexes
   `bytes[0]`; ours takes any length.
3. **Coordinates.** The original's `coord32` keeps the last 32 bytes of any longer value and
   ignores the rest. Ours accepts 1 to 32 bytes, or 33 with a zero in front, and refuses anything
   else. Ours also writes the shortest form, as Java does; the original keeps leading zeros.
4. **The key type is checked** (`EC_P256`); the original takes any message with the field set.
5. **Opening a frame** also checks what the original does not: the signature scheme
   (HMAC-SHA256), the encryption scheme (AES-256-CBC; a signed but unencrypted frame is refused)
   and the message kind. The signature is still checked first, in constant time.
6. **Sequence numbers** cannot wrap: the session ends first.
7. **After any error the session is dead**: nothing more is opened or sealed. The original's
   reader stops, but its writer can go on.
8. **Limits.** 64 KiB for a frame before encryption and 1 MiB after (the original: 5 MiB for
   both); a negotiation message of at most 64 KiB, at most 4 of them unfinished at once (the
   original: any number of unfinished messages of 5 MiB each); 200 frames a minute, and 2 more for each piece of the file; every read
   and write ends at a deadline; at most 4 unexpected frames are skipped while waiting for the
   connection response (the original skips without end until its timeout).
9. **A message's pieces** must fit the announced size; the original checks only where a piece
   starts.
10. **A file from the phone ends the session.** This program only sends.
11. **Keys are wiped** when the session ends (`zeroize`).
12. **The four digits are not a `String`** that can be printed or logged by accident.
13. **New, not in the original:** the gate (`src/gate.rs`) that refuses file pieces until the
    right number was chosen on this computer and the phone accepted; a limit of 64 KiB for all
    our messages before that; the code on the screen and
    its mark (`src/key.rs`); finding the phone (`src/find.rs`, `src/dns.rs`).
14. **An honest end.** The original says "completed" even if the phone never closed or closed too
    early. Ours needs every byte acknowledged and the phone's own encrypted word after it.

## Google's protocol definitions (Apache-2.0)

`src/proto.rs` follows `ukey.proto`, `securemessage.proto`, `securegcm.proto`,
`device_to_device_messages.proto` and `offline_wire_formats.proto`, Copyright 2020 Google LLC,
and `wire_format.proto`, Copyright 2023 Google LLC, as found in quickie-core at the commit above. Changes are stated at the top of `src/proto.rs`:
written by hand as prost structures, cut to the messages and fields this program uses.

## Read, not copied

- NearDrop's `PROTOCOL.md` (https://github.com/grishka/NearDrop): the description that
  `src/key.rs` was written from (the code's link, the mark, the hidden name).
- MultiDrop 0.3.1 (GPL-3.0): read to understand what a real phone accepted, and run locally as
  the other side in tests that are not in this repository. No code of it is in this repository.

- Google's own implementation (https://github.com/google/nearby, Apache-2.0): read to learn what a
  receiving phone does when it is done, when it cancels, and which acknowledgements it sends. No
  code of it is here.

## Names

Quick Share is Google's name for its sharing feature. It is used here only to say what this
program talks to.
