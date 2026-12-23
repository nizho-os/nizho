# Developer tools: VM checklist

Needs a VM running an image built from this code (distrobox, the two profile.d hooks and the udev rule come
from the image), a normal account, network, and about 15 GB free. Run everything in Konsole as that user, not
over `sudo`. Write down the output of any step that differs. A pass here is "VM-tested", not "works on hardware".

## 0. Before

- [ ] `rpm -q distrobox podman` answers; `ls /etc/profile.d/nizho-{dnf,python}.sh /usr/lib/udev/rules.d/70-nizho-serial.rules`
- [ ] `sysctl kernel.yama.ptrace_scope kernel.perf_event_paranoid` prints 1 and 2.
- [ ] `echo $PATH` contains `~/.local/bin`.

## 1. Container and languages

- [ ] `nizho-dev setup` ends with "Developer container is ready".
- [ ] For each of `c-cpp python node java rust go dotnet`: `nizho-dev lang KEY` exits 0.
- [ ] In a new terminal each answers: `gcc --version`, `node --version`, `npm --version`, `javac -version`,
      `cargo --version`, `go version`, `dotnet --info` (note whether telemetry opt-out is set), `python --version`.
- [ ] Compile and run one hello-world in C and one in Go from a folder in your home.
- [ ] `/usr/bin/python3 -c 'import sys; print(sys.prefix)'` still works and `nizho status` or any Nizho tool runs.

## 2. pip, then python

- [ ] `python -c 'import sys; print(sys.version)'` and `python3` show the same version; `pip --version` names it.
- [ ] `pip install requests` then `python -c 'import requests'` succeeds.
- [ ] `python -m venv ~/t/.venv && source ~/t/.venv/bin/activate && pip install rich && python -c 'import rich'`; `deactivate`.
- [ ] `echo 'print(1)' | python` and `python -c 'print(1)' | cat` work (no terminal error).
- [ ] `cd /tmp && python -c 'import os; print(os.getcwd())'` prints `/tmp`.
- [ ] `bash -c 'command -v python3'` prints `/usr/bin/python3`.
- [ ] `npm install -g prettier` asks for no password; `prettier --version` answers in a new terminal.

## 3. .rpm dialog and exported commands

- [ ] Download a small `.rpm` (for example `dnf download hello` inside the container), double-click it in Dolphin.
- [ ] Install: the dialog ends with "Installed"; the command runs in a terminal; an app with a window appears in the menu.
- [ ] `dnf install htop` in a terminal says it went into the container; `htop` starts; `dnf remove htop` removes it.

## 4. VS Code and Dev Containers

- [ ] `nizho-dev vscode`; VS Code opens from the menu; its terminal shows `gcc --version` and `python3 --version`.
- [ ] `nizho-dev containers`; `systemctl --user is-active podman.socket` prints `active`.
- [ ] In the VS Code terminal and in Konsole: `docker version` shows a client and a server.
- [ ] In the VS Code terminal: `docker run --rm docker.io/library/alpine true`.
- [ ] Install `ms-vscode-remote.remote-containers`. In a project folder add `.devcontainer/devcontainer.json`:

```json
{
  "image": "mcr.microsoft.com/devcontainers/base:ubuntu",
  "runArgs": ["--userns=keep-id", "--security-opt=label=disable"]
}
```

- [ ] "Reopen in Container" succeeds; a file made in the container is owned by you on the host.
- [ ] Try once without `runArgs` and record what fails (the docs say these lines are often needed).
- [ ] A compose-based Dev Container (`dockerComposeFile`) starts, or record the error.
- [ ] `ausearch -m avc -ts recent` (with sudo): record any denial.
- [ ] Restart the VM: `docker version` still answers inside the container.
- [ ] `nizho-dev containers off`; `docker version` in the container now fails; the socket is inactive.

## 5. Databases

- [ ] For `postgres`, `mariadb`, `redis`: `nizho-dev database start ENGINE` ends with "is running" (note the time).
- [ ] `ss -ltn` shows each port on 127.0.0.1 only.
- [ ] From the developer container: connect with the password (`nizho-dev add postgresql mariadb valkey`, then
      `psql`, `mariadb`, `redis-cli`) and write one row or key.
- [ ] Restart the VM, `start` again, the row or key is still there.
- [ ] `remove ENGINE`, then `start ENGINE`: the data is still there.
- [ ] `remove ENGINE --delete-data`, type something else: nothing is deleted. Type `delete`: `podman volume ls` is empty for it.

## 6. Settings > Developer tools

- [ ] Before setup the Container row says "Not set up"; after section 1 the rows say "Set up" and "Installed".
- [ ] One "Install" button opens Konsole, runs, and after the window closes the row changes.
- [ ] Keyboard only: every button is reachable with Tab. Light and Dark both readable. Screenshot both.

## 7. Serial port and limits

- [ ] Pass a USB serial adapter or board through to the VM (or note "not tested"): `getfacl /dev/ttyUSB0` shows
      `user:NAME:rw-`, and `python3 -c "open('/dev/ttyUSB0','rb')"` works on the host and in the container.
- [ ] `rpm -q brltty` (if it is installed, check that it does not take a CH340 board); watch
      `journalctl -u ModemManager` when the board is plugged in.
- [ ] `gdb ./hello` runs and stops at a breakpoint in the container; record what `sudo gdb -p PID` does.
