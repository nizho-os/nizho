# The image signing key: how it is, and how to change it

Status on 2026-12-23. "How it is" describes what is in use. **Everything under "Planned" has not been done:** there is one
key, and computers trust only that one. What was tried is listed under "Tried so far".

## How it is

- One key signs every published image. Its public half is `cosign.pub`, copied into the image as
  `/etc/pki/containers/nizho.pub` (Containerfile).
- The image's `/etc/containers/policy.json` accepts `ghcr.io/nizho-os/nizho` only when signed with that key.
  `system/containers/nizho.yaml` tells the tools to look for the signature in the registry. `nizho-update-trust` adds the
  rule on a computer that lacks it, and knows one key ([UPDATE-SIGNATURES.md](UPDATE-SIGNATURES.md)).
- The private half is the secret `SIGNING_SECRET` in the GitHub environment `release`, which only main can use.
  `image.yml` passes its passphrase from a second secret, `SIGNING_PASSWORD`. The copy that every branch could reach was
  deleted on 23 December 2026, and a build after that passed.
- Test branches sign with another key, in the environment `candidate`. Installed computers refuse it.
- Before that change, branches other than main could use the key, and it signed a test image on 19 December 2026. There is
  no sign that it was copied, but that cannot be proven. It is one more reason for the change planned below.

What follows from having one key:

- If it is lost, no new image can be signed. Installed computers refuse every later update.
- If it is copied, someone else can sign an image that computers accept. They would also need to write to the registry or
  sit in the connection.
- A computer checks a new image with the rule it already has. A new key reaches it only inside an update signed with a key
  it trusts already.

## Tried so far

On 23 December 2026, with three throwaway keys, skopeo 1.24.0 on a laptop, and folders instead of a registry:

| Image signed with | Rule with the old key only | Rule with old and new (`keyPaths`) |
|---|---|---|
| old key | accepted | accepted |
| new key | **refused** | accepted |
| both keys | accepted | accepted |
| a stranger's key | refused | refused |
| not signed | refused | refused |

The image has skopeo 1.22.4. **Not tried yet:** the same with that version, with a registry, and on an installed computer.

The rule with two keys:

    {
        "type": "sigstoreSigned",
        "keyPaths": ["/etc/pki/containers/nizho.pub", "/etc/pki/containers/nizho-backup.pub"],
        "signedIdentity": {"type": "matchRepository"}
    }

`keyPaths` replaces `keyPath`; both together are an error. Any one of the keys is enough. Do not add a second entry to the
list instead: all entries must hold, so that would ask for both signatures
([containers-policy.json(5)](https://github.com/containers/container-libs/blob/main/image/docs/containers-policy.json.5.md)).

## Planned: three keys, before the first download

1. Make two new keys on a computer that is not GitHub's, each with its own passphrase: **release-2** for GitHub, and
   **backup**, which never goes there.
2. Keep the backup key and its passphrase apart, in two places, the passphrases on paper. Keep a copy of the release key the
   same way. Open every copy once, on another computer: a backup that was never opened is not a backup.
3. Publish an image signed with the **old** key whose rule trusts old, release-2 and backup. Update every computer to it.
4. **Sign the current `latest`, and each version you may want to put back, with release-2 as well.** Do this before
   `cosign.pub` changes. The start test, "Put a version back" and the alarm check with the one `cosign.pub` in the
   repository. Without the second signature the start test cannot check the version people have, so nothing is published
   any more, and older versions cannot be put back.
5. Put release-2 into the environment `release`. For a time, sign each image with both keys. A computer with the old rule
   accepts it through the old signature.
6. The published installer trusts release-2 and backup only.
7. Later: stop signing with the old key, then publish a rule without it.

The order matters. Signing with only the new key first locks out every computer that has not learned it. That happened to
Universal Blue in July 2024: people with older images had to run a repair command by hand
([their post](https://universal-blue.discourse.group/t/important-announcement-regarding-system-updates-action-needed/2689)).

We cannot see how many computers took step 3. Choose a period and write it in the release notes.

Files that change: the rule and the key in the `Containerfile`, new public keys, `system/nizho-update-trust` (one key today),
`scripts/test-signing.py` and `scripts/test-update-trust.py` (they ask for `keyPath`), the signing steps of `image.yml`,
the check in `disk.yml`, `cosign.pub`, and the rule of the NVIDIA image, if there is one by then.

## If it happens

Until the plan above is done there is no backup key that computers trust. A lost key without a copy, or a stolen key, then
means a repair by hand on every computer. With the plan done:

| | Lost, and nobody else has it | Stolen or copied |
|---|---|---|
| Danger | No new updates | Someone could sign a false image |
| First | Nothing urgent | Change the GitHub password, end all sessions and tokens, remove other accounts, delete the secret, switch the Image workflow off. Compare `latest` with the log of the last run |
| Then | Use the copy of the release key. If that is gone too, make a new key, and sign one image with the **backup key** whose rule trusts the new key | The same, and the new rule **drops** the stolen key |
| Tell people | Only if updates pause | At once, with the date and what to check |

Whoever holds a stolen key can still offer images to computers that have not updated since.

**Signing by hand.** Use cosign 2.x; `image.yml` uses v2.4.1. Do not use cosign 3 with its defaults: it stores signatures in
a newer form, and nobody has tried whether our computers accept that. Try the signed image in a virtual machine before
publishing it.

## Who stays behind

- Computers that were off during the whole change, or went back to a version from before step 3.
- Installs from an old ISO.
- Computers where someone edited `/etc/containers/policy.json`. Changes in `/etc` are kept across updates.

They need a repair by hand: get the new public key, compare its fingerprint with one published in a second place, put it in
`/etc/pki/containers/`, and name it in the rule. **That page does not exist yet.** Write and test it before the change, not on
the day.

A mistake in the rule itself makes computers refuse every update, or accept anything. Test the exact file first.

## Before any of this is used

- Repeat the table above in a virtual machine with the image's own tools and a test registry: a computer with the old rule,
  one with two keys, and one that went back.
- Write and test the repair page.
- Decide the waiting time, and who keeps the copies.
