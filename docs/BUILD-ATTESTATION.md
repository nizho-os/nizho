# Where an image comes from

Status on 2026-12-27: written, not yet run on GitHub. Images built before this was merged have no record, and the
commands below then end with an error.

GitHub can store a signed record of a build, called an attestation. Nizho's workflows make one for each system image that
passed the start test (`image.yml`, job `attest`) and for each installer ISO (`live-iso.yml`, job `attest`).

## Look it up

You need [GitHub's command-line tool](https://cli.github.com/) and any GitHub account (`gh auth login`).

The system image that installed computers get:

    gh attestation verify oci://ghcr.io/nizho-os/nizho:latest --repo nizho-os/nizho \
      --signer-workflow nizho-os/nizho/.github/workflows/image.yml \
      --source-ref refs/heads/main --deny-self-hosted-runners

The image this computer runs: take the line `Digest:` from `sudo bootc status` and put
`oci://ghcr.io/nizho-os/nizho@sha256:...` in the place of the address above.

The installer, when it is published:

    gh attestation verify nizho-live.iso --repo nizho-os/nizho \
      --signer-workflow nizho-os/nizho/.github/workflows/live-iso.yml \
      --source-ref refs/heads/main --deny-self-hosted-runners

Exit code 0 means that a matching record was found. To see the commit, add `--format json --jq
'.[].verificationResult.signature.certificate | .sourceRepositoryURI, .sourceRepositoryRef, .sourceRepositoryDigest'`.

Keep `--source-ref refs/heads/main`. Test branches get records too, and without that option an image from a test branch
passes as well.

## What it shows

- The file or image you have is, byte for byte, the one a run of that workflow made a record for.
- The run belonged to the repository `nizho-os/nizho`, and you see its branch and commit.
- It ran on GitHub's computers, not on somebody's own.

## What it does not show

- That the code is free of faults, or that anyone reviewed it.
- That a second build of the same commit gives the same bytes. It does not today: Fedora's packages are fetched at build
  time and change.
- That what went into the build is good: Fedora's packages, the base image, and other tools it downloads.
- That an ISO passed its install tests. The record is made before they end. For the system image, it is made only after
  the start test.
- Anything about someone who can change the workflow itself. Such a person could make a record for other bytes. The commit
  in the record then shows the changed workflow.

## How it differs from Nizho's own signature

| | Signature (`cosign.pub`) | Record (attestation) |
|---|---|---|
| Made with | Nizho's signing key | a certificate GitHub's run gets for a few minutes |
| Says | the holder of Nizho's key signed this image | this repository, workflow and commit built it |
| Installed computers | refuse an image without it | do not look at it |
| Covers | the system image | the system image and the installer ISO |

The record does not take the place of the signature, and nothing about updates depends on it. It is stored at GitHub and
not beside the image, so the registry holds nothing new.

## When the record is missing

If GitHub's service does not answer, the job `attest` fails and the run is red. The image can still be published, because
publishing does not wait for it. Open the run and choose "Re-run failed jobs": that makes the record for the same image.

The rules are tested by `scripts/test-attestation.py`.
