# Kernel module certificates

There are two module keys, and so two certificates here:

| File | Name inside it | Used for |
|---|---|---|
| `nizho-kmod.der` | Nizho kernel module signing key | Releases built from `main`. This is the one people enrol. |
| `nizho-kmod-test.der` | Nizho TEST kernel module signing key | Test builds from `test/**` branches. For test computers only. |

`nizho-kmod.der` is the public certificate of the key that signs the NVIDIA kernel module in the
released NVIDIA image. The default image carries a copy (`/usr/share/nizho/keys/`), so that
`nizho gpu on` can ask the computer to trust it. Both image builds fail while this file is
missing. The test certificate is never copied into the default image, and a release build of the
NVIDIA image fails if it contains it or is signed with it.

Why two: a test build starts from an image that a test branch built, and that image supplies the
tools that handle the key during the build. Someone who can push a test branch could change those
tools and copy the key. So test builds get their own key, which `nizho gpu on` enrols only when it
is run with the hidden test option `--test-key`.

## What the key can do

A computer that has enrolled one of these certificates accepts any kernel module signed with
its private key. A kernel module has full control of the computer. A leaked key cannot be
withdrawn remotely: each owner has to remove it (`sudo nizho gpu off` offers to, or
`sudo mokutil --delete /usr/share/nizho/keys/nizho-kmod.der`). The same goes for the test key on
a test computer.

The last part of `extendedKeyUsage` below tells shim not to accept the key for boot loaders.
The kernel does not apply this limit: its check of a kernel loaded with kexec also accepts
keys from the same keyring.

Each certificate is valid for about 10 years. Its end date does not remove an enrolled key,
and Nizho has not tested whether the kernel still accepts modules signed with an expired
certificate. Treat the date as a reminder to replace the key, not as a limit on it.

## Making the pairs

The private halves are never committed. Make each pair once, on your own computer, from the top
of the repository (`ls keys/README.md` must print that name). Neither command replaces a file
that is already there: making a key again after people have enrolled its certificate would lose
the key they trust. Without a `keys` folder they stop before making anything.

The release pair:

```sh
if [ ! -d keys ]; then
  echo "Stopped: there is no keys folder here. Go to the top folder of the Nizho repository first. Nothing was made."
elif [ -e ~/.config/nizho-signing/nizho-kmod.priv ] || [ -e keys/nizho-kmod.der ]; then
  echo "Stopped: a file of the release pair is already there. Nothing was made or changed."
elif mkdir -p -m 700 ~/.config/nizho-signing &&
  (umask 077; openssl req -new -x509 -newkey rsa:4096 -nodes -sha256 -days 3650 \
    -subj "/CN=Nizho kernel module signing key/" \
    -addext "basicConstraints=critical,CA:FALSE" \
    -addext "keyUsage=digitalSignature" \
    -addext "extendedKeyUsage=codeSigning,1.3.6.1.4.1.2312.16.1.2" \
    -keyout ~/.config/nizho-signing/nizho-kmod.priv -outform DER -out keys/nizho-kmod.der) &&
  chmod 644 keys/nizho-kmod.der; then
  echo "Made the release pair: keys/nizho-kmod.der and ~/.config/nizho-signing/nizho-kmod.priv"
else
  echo "Not finished. Check that you are in the right folder, and look at which files exist before you try again."
fi
```

The test pair:

```sh
if [ ! -d keys ]; then
  echo "Stopped: there is no keys folder here. Go to the top folder of the Nizho repository first. Nothing was made."
elif [ -e ~/.config/nizho-signing/nizho-kmod-test.priv ] || [ -e keys/nizho-kmod-test.der ]; then
  echo "Stopped: a file of the test pair is already there. Nothing was made or changed."
elif mkdir -p -m 700 ~/.config/nizho-signing &&
  (umask 077; openssl req -new -x509 -newkey rsa:4096 -nodes -sha256 -days 3650 \
    -subj "/CN=Nizho TEST kernel module signing key/" \
    -addext "basicConstraints=critical,CA:FALSE" \
    -addext "keyUsage=digitalSignature" \
    -addext "extendedKeyUsage=codeSigning,1.3.6.1.4.1.2312.16.1.2" \
    -keyout ~/.config/nizho-signing/nizho-kmod-test.priv -outform DER -out keys/nizho-kmod-test.der) &&
  chmod 644 keys/nizho-kmod-test.der; then
  echo "Made the test pair: keys/nizho-kmod-test.der and ~/.config/nizho-signing/nizho-kmod-test.priv"
else
  echo "Not finished. Check that you are in the right folder, and look at which files exist before you try again."
fi
```

The keys have no passphrase, because the build uses them unattended. Keep an encrypted copy of
the release key outside this computer, never the plain file:
`gpg --symmetric --cipher-algo AES256 -o ~/nizho-kmod.priv.gpg ~/.config/nizho-signing/nizho-kmod.priv`. Commit both `.der` files and nothing else.

## Where the private keys may go

Each one into exactly one GitHub environment, as the secret `MODSIGN_KEY`:

| Environment | Branches | `MODSIGN_KEY` | Also |
|---|---|---|---|
| `nvidia-release` | `main` | `nizho-kmod.priv`, the release key | the production image key (`SIGNING_SECRET`, `SIGNING_PASSWORD`) |
| `nvidia-candidate` | `test/**` | `nizho-kmod-test.priv`, the test key | the test image key (`SIGNING_SECRET`, `SIGNING_PASSWORD`) |

Each must be set up with a required reviewer and without administrator bypass. Never put the
release key into `nvidia-candidate`. The workflow stops a run whose key is not the one of its
environment, but by then a test branch could already have read it.

Never put a `MODSIGN_KEY` into the `candidate` or `release` environments or into a repository
secret. Neither has a reviewer. A key in `candidate`, or in a repository secret, could be read by
anyone who can push a `test/` branch.

What the reviewer step does not cover: on `main` the build trusts the default image built from
`main`, and one person who can both push and approve, or a stolen token that can do both, gets
past it. Read the whole commit before approving a run, including `Containerfile`.

Steps: [docs/NVIDIA-GPU.md](../docs/NVIDIA-GPU.md#for-maintainers).
