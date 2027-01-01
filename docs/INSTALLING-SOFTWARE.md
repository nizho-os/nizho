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
`registry.fedoraproject.org/fedora-toolbox`, with the same Fedora release as the system. Nothing in it touches the system image.

It shares your home folder and network. It is not a sandbox: programs in it, and the install scripts of
packages you add, can read and change what your account can.

`nizho-dev` stops if less than 4 GB is free. That is its own check, not a download size.

## Commands

| Command | What it does |
| --- | --- |
| `nizho-dev setup` | Makes the container if it is missing and installs `git-core`, `host-spawn` and three small graphics libraries in it. |
| `nizho-dev status --json` | Prints whether the container is there, the languages, VS Code and the exported commands. |
| `nizho-dev lang KEY` | Installs a language, see the table below. |
| `nizho-dev add PKG\|FILE.rpm...` | Installs packages or `.rpm` files into the container. |
| `nizho-dev remove PKG` | Removes a package you added. |
| `nizho-dev list` | Lists the languages and packages you added. `--json` prints the same as JSON. |
| `nizho-dev update` | Updates the packages in the container. |
| `nizho-dev vscode` | Installs VS Code in the container. |
| `nizho-dev containers [off]` | Lets the container use this computer's Podman, for `docker` and Dev Containers. |
| `nizho-dev database ACTION ENGINE` | Runs PostgreSQL, MariaDB or Redis on this computer, see Databases. |
| `nizho-dev dnf ...` | Runs a dnf command mapped onto the container, see below. |

Add `--progress` to `setup`, `lang`, `add`, `remove`, `update` and `vscode` to get `progress:` lines on
standard output. Exit codes: 0 done, 1 failed, 2 bad arguments, 3 you said no, 4 not enough disk space, 5 the download
servers could not be reached, 143 stopped.

`add` accepts plain package names, names starting with `@` for a group, `.rpm` files and the `https` address of one. A `.rpm` outside
your home folder is copied to `~/.cache/nizho-dev` first. Names with other characters are refused.

### Languages

| Key | Packages | Commands in `~/.local/bin` |
| --- | --- | --- |
| `c-cpp` | `gcc gcc-c++ make cmake gdb ninja-build` | `gcc g++ cc c++ make cmake gdb ninja` |
| `python` | `python3 python3-pip python3-devel python-unversioned-command gcc` | see Python and npm below |
| `node` | `nodejs npm` | `node npm npx` |
| `java` | `java-25-openjdk-devel maven`, else `java-21-openjdk-devel maven` | `java javac jar jshell mvn` |
| `rust` | `rust cargo rustfmt clippy` | `rustc cargo rustfmt` |
| `go` | `golang` | `go gofmt` |
| `dotnet` | `dotnet-sdk-10.0`, else `dotnet-sdk-9.0`, else `dotnet-sdk-8.0` | `dotnet` |

Java and .NET try the newer version first and fall back to the next one if Fedora does not have it.
On 22 December 2026 Fedora 44 had Java 25 and .NET 10, and no Java 21.

Settings > Developer tools shows whether the container, each language and VS Code are there, with a button
that runs the matching command in a terminal.

## Commands in `~/.local/bin`

A command is exported to `~/.local/bin` only if the host has no command of that name. `python`,
`python3`, `pip` and `pip3` are never exported, because Nizho's own tools run on the host's Python. Menu
entries of added apps are exported too. An added app does not take over a file type or a link that another app on this
computer opens already. kitty and Alacritty open with this computer's shell; all other programs run in the container.

## Python and npm in a terminal

After `nizho-dev lang python`, in an interactive bash `python`, `python3`, `pip` and `pip3` all run the
container's Python (`pip` runs as `python3 -m pip`), so what you install is what `python` finds. These are
shell functions, so the system's own programs and scripts are not affected. The system's programs are used
instead when a virtual environment is active, or when your own Python comes first on PATH (pyenv, conda, uv
and the like).

- A script started as `./script.py` uses the system's Python. Run `python script.py`, or use a virtual environment.
- `python -m venv .venv` makes the environment with the container's Python. Once activated it runs on the
  host's Python of the same version. A package that needs a library only the container has can fail to
  import there; run it from `distrobox enter nizho-dev` instead.
- Makefiles and other scripts that call `pip` or `python` get the system's programs.
- To use the system's programs: `command python3 ...`, `/usr/bin/python3 ...`, or `NIZHO_PYTHON=host` set before the shell starts.

`nizho-dev lang node` sets npm's global prefix in the container to `~/.local`, so `npm install -g NAME`
needs no password and puts the program in `~/.local/bin`. A `prefix` line in your own `~/.npmrc` wins over this.
`~/.local/bin` comes early on `PATH`, so a program installed this way runs instead of a system command of the same name.

## `dnf` in the terminal

In an interactive bash on the host, `dnf`, `dnf5` and `yum` run `nizho-dev dnf ...`. So does `sudo`
followed by one of them. It does not apply to scripts, `bash -c`, root, or a shell inside a container.
Nothing asks you to confirm.

| You type | What happens |
| --- | --- |
| `install`, `in`, `reinstall`, `localinstall` | Added to the container, like `nizho-dev add`. |
| `group install`, or a name starting with `@` | Installed into the container as a group. Not tracked for `remove`. |
| `remove`, `rm`, `erase` | Removed from the container if it is there. Otherwise a one-line explanation. |
| `upgrade`, `update`, `up` | The container is updated, if there is one; with package names, only those and what they need. The system itself updates through System Updates. |
| `search`, `info`, `list`, `provides`, `repoquery` | Run in the container if it exists, else on the host. |
| `copr enable`, `config-manager`, `builddep`, `module enable` | The container is made if needed, and the command runs there. |
| `--help`, `-h`, `--version`, `help` | The host's own dnf answers. |
| `system-upgrade`, `offline-upgrade` | One line saying the system updates as a whole image in System Updates. |
| `check-update`, `history`, `clean`, `makecache`, `leaves`, `downgrade`, `mark` and others about installed packages | Run in the container. Without one: one line, and none is made. |
| `--assumeno`, `--downloadonly`, `--destdir`, `--offline`, `--store`, `--installroot` with an install, a removal or an update | One line. Nothing is changed. Other options go to the container's dnf. |
| anything else | Runs in the container if it exists, else on the host. |

After an install you see one line, for example:

```
foo: installed in the developer container, not in the system. Commands: foo in ~/.local/bin.
```

### Commands from an app's website

Many websites tell you to add a package source and then install with `dnf`. The source file lands on this computer, in
`/etc/yum.repos.d`. When `dnf install NAME` finds nothing in the container, `nizho-dev` copies the sources added there into
the container and tries once more. It only takes files that only root can change, with plain `https` addresses, `gpgcheck=1`
and a `gpgkey`. dnf then gets that key and refuses packages that are not signed with it. If a source is not used, one line
says why.

A source that an installed package came from stays in the container, also after you remove the package, and `dnf upgrade`
asks it too. It can't replace a package that Fedora's own sources have. The other sources are taken out again.

`sudo rpm --import KEY` prints one line and does nothing. `command sudo rpm --import KEY` runs the real command.
A `.rpm` file, from an address or from your folders, is installed without a check of its signature. A line says so.

`apt`, `apt-get`, `pacman` and `yay` are not on Nizho. Typed in the same shell, also after `sudo`, each prints one line
and runs nothing:

```
apt isn't used on Nizho. Try: dnf install htop
```

A package can have another name in Fedora. Your own command, function or alias of that name is used instead of the hint.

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

## Dev Containers and docker

```
nizho-dev vscode
nizho-dev containers
```

`nizho-dev containers` does three things:

1. Turns on your user's Podman socket (`systemctl --user enable --now podman.socket`).
2. Installs `podman-remote` and `podman-compose` in the developer container, and makes `podman` and `docker`
   there talk to that socket. Containers you start run on this computer, not inside the developer container.
3. Makes `docker` in a normal terminal run `podman`, unless something else already provides `docker`.

**What this allows.** The developer container is not a sandbox to begin with. With the socket, programs in it
can start and control containers as you, including a container that reads or changes your files. Whoever can
use the socket can do what your account can. `nizho-dev containers off` turns the socket off again.
If the developer container is ever made again, run `nizho-dev containers` again.

Then install the Dev Containers extension (`ms-vscode-remote.remote-containers`) in VS Code. If it does not
find a container engine, set `dev.containers.dockerPath` to `podman`. VS Code's documentation says Podman 5 or
later is mostly compatible with Docker's commands.

With rootless Podman a project often needs these lines in `devcontainer.json`, so that the files in it
belong to you and can be read:

```json
"runArgs": ["--userns=keep-id", "--security-opt=label=disable"]
```

`label=disable` turns off SELinux separation for that one container. Docker images built for Docker do not
all run unchanged under rootless Podman.

Pages used:

- https://code.visualstudio.com/remote/advancedcontainers/docker-options
- https://docs.podman.io/en/latest/markdown/podman-system-service.1.html

## Databases

PostgreSQL, MariaDB and Redis run as containers on this computer's Podman, not inside the developer container.
Their images come from Docker Hub, chosen by version tag. Nizho does not check a signature on them.

```
nizho-dev database start postgres      # or mariadb, redis
nizho-dev database password postgres
nizho-dev database status postgres
nizho-dev database stop postgres
nizho-dev database remove postgres     # keeps the data
nizho-dev database remove postgres --delete-data
```

| Engine | Image | Port on 127.0.0.1 | User |
| --- | --- | --- | --- |
| `postgres` | `docker.io/library/postgres:18` | 5432 | `postgres` |
| `mariadb` | `docker.io/library/mariadb:12.3` | 3306 | `root` |
| `redis` | `docker.io/library/redis:8` | 6379 | `default` |

- The first start downloads the image from Docker Hub.
- The port is on 127.0.0.1 only, so other computers cannot reach it. Other programs on this computer can, and need the password.
- The password is made at the first start and kept as a Podman secret in your account.
- The data is in a named volume, `nizho-db-ENGINE`. It stays through `stop`, `remove` and removing the developer container.
  It is deleted only by `remove --delete-data`, after you type `delete`.
- A database is not started again after a restart. Run `start`.
- `--port N`, when the database is first made, uses another port.
- From the developer container, connect to `127.0.0.1`. From a Dev Container that does not work, unless its
  `runArgs` include `--network=host`.
- To copy a PostgreSQL database out: `podman exec nizho-db-postgres pg_dump -U postgres NAME > NAME.sql`.
- A new major version of an image is a new setup; data does not move to it by itself.

Why not inside the developer container: services there need a container made with `--init`, which means making
the container again, and data kept inside it is gone when the container is removed.

## Arduino, ESP32 and other serial boards

The person logged in at the computer can open USB serial ports (`/dev/ttyUSB*`, `/dev/ttyACM*`) without
joining a group, also from the developer container. It does not apply to an SSH login, or to serial ports
that are not USB. The rule is `system/udev/70-nizho-serial.rules`. It matches the port names, so it covers
boards with a CH340, CP210x or FTDI adapter chip (`ttyUSB*`) and boards with built-in USB (`ttyACM*`). No
board has been tried.

For an SSH login, add the account to the `dialout` group, then sign in again. The first line is needed
only when `grep dialout /etc/group` prints nothing:

    grep '^dialout:' /usr/lib/group | sudo tee -a /etc/group
    sudo usermod -a -G dialout NAME

## Debugging and kernel limits

These come from `system/kernel/` and apply to the whole computer:

| Setting | What you may notice |
| --- | --- |
| `kernel.yama.ptrace_scope = 1` | A debugger can start a program and follow it. Attaching to one already running needs `sudo`. |
| `kernel.perf_event_paranoid = 2` | Without `sudo`, `perf` can measure your own programs but not the kernel. |
| `kernel.kptr_restrict = 2`, `kernel.dmesg_restrict = 1` | Kernel addresses are hidden, and `dmesg` needs `sudo`. |
| `kernel.unprivileged_bpf_disabled = 1` | eBPF tools need `sudo`. |
| `lockdown=integrity` | Unsigned kernel modules, such as VirtualBox's, do not load. |
| `debugfs=off` | Tools that need `/sys/kernel/debug` do not work. |

We read these from the settings; we have not tried each tool on a running Nizho, or debugging inside the
developer container.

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

Nizho puts the compiled form of Plasma's QML files beside them (`scripts/make-qml-cache.sh`), and Qt uses that as long as
its own version is the same. So when you replace a KDE package by hand, the old
form of its QML files can stay in use, and the change has no effect. Updates of Nizho itself bring both together.

## Tested so far

Tested with stand-in distrobox, podman and dnf programs (unit tests in `scripts/test-nizho-dev.py`, `scripts/test-dnf-hook.py`, `scripts/test-python-hook.py`, `scripts/test-system-add.py`, `scripts/test-open-rpm.py` and `scripts/test-nizho-upgrade.py`).

Tried on a development computer (Arch, rootless Podman 6.1.0), not on Nizho, on 22 December 2026:

- `nizho-dev database` with the real images of MariaDB 12.3, and with the Alpine variants of PostgreSQL 18 and
  Redis 8: start, stop, start again, remove keeping the data, a port already in use, and deleting the data.
- In a Fedora 44 container: the package names, the `podman` shim talking to a Podman socket, `docker run` with a
  folder, `docker compose up`, and `npm install -g` into `~/.local`.

The steps to check the rest in a VM are in `scripts/vm/developer-tools-checklist.md`.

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
- The `python` and `pip` functions with a real container.
- `nizho-dev containers`, the Dev Containers extension, and a `devcontainer.json` on a system with SELinux.
- A database on Nizho itself.
- A serial board.
- Stopping during a download or install.
- The Java and .NET package names on Fedora 44.
- VS Code starts and sees the compilers.
- The .NET setting.
- Menu entries for added apps.
- The container surviving a system update.
