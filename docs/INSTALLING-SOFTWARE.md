# Installing software on Nizho

## Why `dnf install` cannot change the system

Nizho's system is a read-only image. An update replaces the whole image at once, and the next restart
uses the new one. A package installed into the running system would not survive that, so `dnf` cannot
change it. System updates come through System Updates.

## Which way to install what

- Apps with a window: App Library, or `nizho install NAME` in a terminal.
- Compilers, languages and command-line tools: the developer container, described below.
- Toolbx is still in the image. It gives you a Fedora container too. It is separate from the developer container.

## The developer container

`nizho-dev` makes one distrobox container named `nizho-dev`, in your account, from
`registry.fedoraproject.org/fedora-toolbox:44`. Nothing in it touches the system image.

It shares your home folder and network. It is not a sandbox: programs in it, and the install scripts of
packages you add, can read and change what your account can.

`nizho-dev` stops if less than 4 GB is free. That is its own check, not a download size.

## Commands

| Command | What it does |
| --- | --- |
| `nizho-dev setup` | Makes the container if it is missing and installs `git-core` in it. |
| `nizho-dev status --json` | Prints whether the container is there, the languages, VS Code and the exported commands. |
| `nizho-dev lang KEY` | Installs a language, see the table below. |
| `nizho-dev add PKG\|FILE.rpm...` | Installs packages or `.rpm` files into the container. |
| `nizho-dev remove PKG` | Removes a package you added. |
| `nizho-dev list` | Lists the languages and packages you added. `--json` prints the same as JSON. |
| `nizho-dev update` | Updates the packages in the container. |
| `nizho-dev vscode` | Installs VS Code in the container. |
| `nizho-dev dnf ...` | Runs a dnf command mapped onto the container, see below. |

Add `--progress` to `setup`, `lang`, `add`, `remove`, `update` and `vscode` to get `progress:` lines on
standard output. Exit codes: 0 done, 1 failed, 2 bad arguments, 143 stopped.

`add` accepts plain package names, names starting with `@` for a group, and `.rpm` files. A `.rpm` outside
your home folder is copied to `~/.cache/nizho-dev` first. Names with other characters are refused.

### Languages

| Key | Packages | Commands in `~/.local/bin` |
| --- | --- | --- |
| `c-cpp` | `gcc gcc-c++ make cmake gdb ninja-build` | `gcc g++ cc c++ make cmake gdb ninja` |
| `python` | `python3 python3-pip python3-devel gcc` | `pip pip3` |
| `node` | `nodejs npm` | `node npm npx` |
| `java` | `java-25-openjdk-devel maven`, else `java-21-openjdk-devel maven` | `java javac jar jshell mvn` |
| `rust` | `rust cargo rustfmt clippy` | `rustc cargo rustfmt` |
| `go` | `golang` | `go gofmt` |
| `dotnet` | `dotnet-sdk-10.0`, else `dotnet-sdk-9.0`, else `dotnet-sdk-8.0` | `dotnet` |

Java and .NET try the newer version first and fall back to the next one if Fedora does not have it.

## Commands in `~/.local/bin`

A command is exported to `~/.local/bin` only if the host has no command of that name. `python` and
`python3` are never exported, because Nizho's own tools run on the host's Python. Menu entries of added
apps are exported too.

## `dnf` in the terminal

In an interactive bash on the host, `dnf`, `dnf5` and `yum` run `nizho-dev dnf ...`. So does `sudo`
followed by one of them. It does not apply to scripts, `bash -c`, root, or a shell inside a container.
Nothing asks you to confirm.

| You type | What happens |
| --- | --- |
| `install`, `in`, `reinstall`, `localinstall` | Added to the container, like `nizho-dev add`. |
| `group install`, or a name starting with `@` | Installed into the container as a group. Not tracked for `remove`. |
| `remove`, `rm`, `erase` | Removed from the container if it is there. Otherwise a one-line explanation. |
| `upgrade`, `update`, `up` | The container is updated. The system itself updates through System Updates. |
| `search`, `info`, `list`, `provides`, `repoquery` | Run in the container if it exists, else on the host. |
| `copr`, `config-manager` | The container is made if needed, and the command runs there. |
| `system-upgrade`, `offline-upgrade` | One line saying the system updates as a whole image in System Updates. |
| anything else | Runs in the container. |

After an install you see one line, for example:

```
foo went into your developer container, because Nizho's system is read-only. Commands: foo in ~/.local/bin. To add it to the system itself: nizho-dev system-add foo.
```

## Reaching the real `dnf`

Any of these runs the host's own dnf:

- `command dnf ...`
- `env dnf ...`
- `/usr/bin/dnf ...`
- `NIZHO_DNF=host`, set before the shell starts
- `unset -f dnf dnf5 yum sudo`, to remove the functions in the current shell

`\dnf` does not work. A backslash skips aliases, not shell functions.

`sudo -E dnf` goes to the real sudo, because the hook does not read sudo's options. zsh is not covered. It is
not in the image.

## VS Code

`nizho-dev vscode` adds Microsoft's package source inside the container, installs `code` there and adds it
to the menu. It runs in the container, so it sees the compilers installed there. Microsoft's build sends
usage data to Microsoft unless you turn it off in its settings (`telemetry.telemetryLevel`).

## .NET

`nizho-dev lang dotnet` writes `/etc/profile.d/nizho-dotnet.sh` inside the container. It sets
`DOTNET_CLI_TELEMETRY_OPTOUT=1`. We have not yet checked that `dotnet` started from `~/.local/bin` sees it.

## Adding to the system image

`nizho-dev system-add NAME|FILE.rpm...` adds packages to Nizho's system image itself, not to the container.
It is never done for you: no other `nizho-dev` command calls it. It prints this warning first:

> Adds X to Nizho's system image. Updates then run through rpm-ostree and need a restart to apply. A package that
> conflicts with a future Nizho update can stop updates until it is removed (nizho-dev system-remove).

It then asks for an administrator password every time, through pkexec and the policy `org.nizho.system-add`. A
refusal ends with "Not added: permission was not given." The change is staged and applies after a restart.

`nizho-dev system-remove NAME` stages the removal, which also applies after a restart. `nizho-dev status --json`
has a `system` entry: `packages` (what the system will have), `after_restart` (names being added or removed at the
next restart) and `source` (`rpm-ostree`, or `record` if rpm-ostree could not be asked).

While packages are added, `bootc upgrade` refuses to run. `nizho-upgrade` is what the update timer and the Updates
app run: it uses `rpm-ostree upgrade` if the booted or staged deployment has added packages, else `bootc upgrade`.

## Tested so far

Tested with stand-in distrobox, podman and dnf programs (unit tests in `scripts/test-nizho-dev.py`, `scripts/test-dnf-hook.py`, `scripts/test-system-add.py`, `scripts/test-open-rpm.py` and `scripts/test-nizho-upgrade.py`).

Tested in a VM, on a Nizho candidate image (10f7f21) with the files from commit df24df5 copied in, run as root over SSH:

- `nizho-system-add install htop` staged htop and its dependency hwloc-libs.
- `nizho-dev status --json` then showed `system` with `packages: [htop]`, `after_restart: [htop]` and `source: rpm-ostree`.
- `bootc upgrade --check` then failed with "Deployment contains local rpm-ostree modifications; cannot upgrade via bootc."
- `nizho-upgrade check` used rpm-ostree and found the same update, from the same image reference.
- With a wrong key in `/etc/pki/containers/nizho.pub`, the rpm-ostree route failed with "cryptographic signature verification failed". With the real key it worked.
- After a restart, htop was installed, `after_restart` was empty, greenboot was active and no unit had failed.
- The update timer's ExecStart was `nizho-upgrade upgrade --quiet`.
- `uninstall htop` staged the removal. After a restart htop was gone and `bootc upgrade --check` worked again.

Not tested:

- A real `nizho-upgrade upgrade` download (about 5.2 GB, there was no room).
- The pkexec prompts (the helper was run as root directly) and the KDE polkit dialog.
- The `.rpm` dialog.
- The Updates app's own buttons (its binary was not in the VM).
- A package that conflicts with a Nizho update.
- Everything that needs the container: distrobox is not in that candidate image.

Not yet checked in any VM, built image or hardware:

- A real container is made and starts.
- Commands in `~/.local/bin` run from a normal terminal, and `~/.local/bin` is on PATH for a new account.
- Stopping during a download or install.
- The Java and .NET package names on Fedora 44.
- VS Code starts and sees the compilers.
- The .NET setting.
- Menu entries for added apps.
- The container surviving a system update.
