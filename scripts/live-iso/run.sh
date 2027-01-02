#!/bin/bash
# run.sh ISO OUT LAYOUT: the live ISO's end-to-end test for one disk layout (run as root, needs KVM and
# vsock). LAYOUT is one of hp100 hp100-endgap win260 win512 win-last small100-room two-esp win260-4k (see scripts/esp/layouts.sh;
# -4k = a disk with 4096-byte sectors), optionally with -sboff appended (Secure Boot off); or erase, erase-plain, erase-plain-4k or window, which erase a whole disk (whole-disk.sh:
# steps 2 to 5 are for the others).
#  1. builds the layout (windows-disk.sh) with a fake Windows (the UEFI Shell, signed with a throwaway db
#     key that sign-fake-windows.sh put into the Secure Boot variables), boots the live ISO with Secure Boot
#     on and a software TPM 2.0, and registers "Windows Boot Manager" in the firmware like Windows does;
#  2. over SSH (vsock) runs Nizho Install's backend as the screens do: probe, plan next to Windows, apply
#     (hp100: encrypted, TPM + PIN; the others: passphrase). hp100-endgap must be refused ("elsewhere");
#  3. checks the Windows partitions, the EFI partitions and the firmware entries (check-windows.sh);
#  4. boots the installed disk, reaches Windows through the firmware entry and through the GRUB entry,
#     (hp100: the recovery key boot; a root-only deletion, informational);
#  5. deletes Nizho's boot (and system) partition and boots with no input: Windows must start by itself,
#     and the freed space must begin right after the partition before it.
# Results: OUT/summary.txt (PASS / INFO / FAIL lines), screenshots, serial logs. Exits non-zero on a FAIL
# or a missing PASS.
# OVMF_CODE: Fedora's Secure Boot firmware code (OVMF_CODE_4M.secboot.qcow2).
# FAKE_WINDOWS_DIR: the folder made by scripts/esp/fake-windows.sh and sign-fake-windows.sh.
set -euo pipefail
ISO=$(realpath "$1"); OUT=$(realpath -m "$2"); LAYOUT=${3:?usage: run.sh ISO OUT LAYOUT}
H=$(cd "$(dirname "$0")" && pwd)
. "$H/parts.sh"
FW=$(realpath "${FAKE_WINDOWS_DIR:?set FAKE_WINDOWS_DIR}")
W=$(mktemp -d); mkdir -p "$OUT"
PIN="246810"
PASSPHRASE="nizhotestpass2468"
log() { echo "== $(date -u +%T) $*" | tee -a "$OUT/steps.txt"; }

# A layout name ending in -sboff runs the same test with Secure Boot switched off in the firmware
# (keys still enrolled, as when the switch is turned off in a laptop's setup).
SB=on; BASE=$LAYOUT
case "$LAYOUT" in *-sboff) SB=off; BASE=${LAYOUT%-sboff} ;; esac
SBSTATE=$([ "$SB" = on ] && echo enabled || echo disabled)
# ── the layout ────────────────────────────────────────────────────────────────────────────────
hp_disk=$((100 + 16 + 24576 + 61440 + 1024 + 2))
case "$BASE" in
  hp100)         KNOBS=(DISK_SIZE=${hp_disk}M ESP_MB=100 HP_FILES=1 ESP_FREE_KB=4664 GAP=middle); MODE=new; NPARTS=4; PBEFORE=3 ;;
  hp100-endgap)  KNOBS=(DISK_SIZE=$((hp_disk + 2048))M ESP_MB=100 HP_FILES=1 ESP_FREE_KB=4664 GAP=middle END_GAP_MB=2048); MODE=refused; NPARTS=4; PBEFORE=3 ;;
  small100-room) KNOBS=(DISK_SIZE=80G ESP_MB=100 ESP_FREE_KB=62000); MODE=shared; NPARTS=4; PBEFORE=3 ;;
  win260)        KNOBS=(DISK_SIZE=80G ESP_MB=260); MODE=shared; NPARTS=4; PBEFORE=3 ;;
  win260-4k)     KNOBS=(DISK_SIZE=80G ESP_MB=260 SECTOR=4096); MODE=shared; NPARTS=4; PBEFORE=3 ;;
  win512)        KNOBS=(DISK_SIZE=80G ESP_MB=512); MODE=shared; NPARTS=4; PBEFORE=3 ;;
  win-last)      KNOBS=(DISK_SIZE=80G ESP_MB=260 GAP=last); MODE=shared; NPARTS=3; PBEFORE=3 ;;
  two-esp)       KNOBS=(DISK_SIZE=80G ESP_MB=100 HP_FILES=1 ESP_FREE_KB=4664 SECOND_ESP_MB=260 SECOND_ESP_NAME=); MODE=new; NPARTS=5; PBEFORE=5 ;;
  erase-plain-4k) BASE=erase-plain
                 KNOBS=(DISK_SIZE=80G ESP_MB=260 SECTOR=4096); MODE=erase; NPARTS=4 ;;
  erase|erase-plain|window)
                 KNOBS=(DISK_SIZE=80G ESP_MB=260); MODE=erase; NPARTS=4 ;;
  *) echo "unknown layout $LAYOUT" >&2; exit 2 ;;
esac
# hp100 is the layout that also tests the TPM with a PIN and the recovery key; the others use a passphrase.
if [ "$BASE" = hp100 ]; then TPMPIN=1; SECRET=$PIN; TPMARG=(--tpm); KEYS="recovery tpm2 "; else TPMPIN=0; SECRET=$PASSPHRASE; TPMARG=(); KEYS="password recovery "; fi

# ── results ───────────────────────────────────────────────────────────────────────────────────
LINES="$W/lines"; : > "$LINES"; HEADER="LAYOUT $LAYOUT mode=$MODE esp=? sb=$SB"
say() { echo "$*" >> "$LINES"; echo "$*"; }
pass() { say "PASS $*"; }
finish() { { echo "$HEADER"; cat "$LINES"; } > "$OUT/summary.txt"; }
need() { # every PASS the layout must have
  local missing=0 pat
  for pat in "$@"; do grep -q "^PASS $pat" "$LINES" || { say "FAIL missing: PASS $pat"; missing=1; }; done
  return $missing
}

ssh-keygen -q -t ed25519 -N '' -f "$W/key"
cred=$(printf 'd /root/.ssh 0700 root root -\nf+ /root/.ssh/authorized_keys 0600 root root - %s\n' "$(cat "$W/key.pub")" | base64 -w0)
cp "$FW/vars-secboot.fd" "$W/vars.fd"
if [ "$SB" = off ]; then
  "$FW/venv/bin/virt-fw-vars" -i "$W/vars.fd" -o "$W/vars-off.fd" --set-false SecureBootEnable >/dev/null 2>&1
  mv "$W/vars-off.fd" "$W/vars.fd"
fi
env "${KNOBS[@]}" FAKE_WINDOWS="$FW" FAKE_WINDOWS_ONLY_BOOTMGFW=1 bash "$H/windows-disk.sh" "$W/win.raw" > "$OUT/windows-disk.txt"
SS=$(sector_size "$W/win.raw")
bash "$H/check-windows.sh" snapshot "$W/win.raw" "$W/gpt-before" "$NPARTS"
cp "$W/win.raw.sums" "$OUT/windows-sums.txt"
WINUUID=$(gpt -i 1 "$W/win.raw" | awk '/unique GUID/ {print tolower($4)}')

# The TPM state and socket stay under /tmp: Ubuntu's AppArmor profile for swtpm refuses other
# places such as /mnt, where the workflow puts TMPDIR.
TP=$(TMPDIR=/tmp mktemp -d)
mkdir -p "$TP/tpm"
swtpm_setup --tpm2 --tpmstate "$TP/tpm" --createek --create-ek-cert --create-platform-cert --overwrite > "$OUT/swtpm-setup.txt" 2>&1
# The machine's TPM: its state lives in $TP/tpm across boots. swtpm ends with each VM.
TPM_ARGS=(-chardev socket,id=chrtpm,path="$TP/tpm.sock" -tpmdev emulator,id=tpm0,chardev=chrtpm -device tpm-tis,tpmdev=tpm0)
tpm_on() {
  rm -f "$TP/tpm.sock"
  swtpm socket --tpm2 --tpmstate dir="$TP/tpm" --ctrl type=unixio,path="$TP/tpm.sock" --daemon
  for _ in $(seq 20); do [ -S "$TP/tpm.sock" ] && return 0; sleep 0.5; done; return 1
}

SECTORS=""; [ "$SS" = 512 ] || SECTORS=,logical_block_size=$SS,physical_block_size=$SS
SLOT=(); DISK1=virtio-blk-pci,drive=hd0,bootindex=1,serial=NIZHOTEST1$SECTORS; EMPTY4K=()
if [ "$SS" = 4096 ] && [ "$MODE" != erase ]; then
  truncate -s 80G "$W/empty.raw"
  EMPTY4K=(-drive "file=$W/empty.raw,format=raw,if=none,id=hd1" -device "virtio-blk-pci,drive=hd1,serial=NIZHOTEST2$SECTORS")
fi
vm() { # NAME [extra qemu args]
  local name=$1; shift
  rm -f "$W/qmp" "$W/pid"
  qemu-system-x86_64 -enable-kvm -m 6144 -cpu host -smp 4 -machine q35,smm=on \
    -global driver=cfi.pflash01,property=secure,value=on \
    -drive if=pflash,format=qcow2,readonly=on,file="$OVMF_CODE" \
    -drive if=pflash,format=raw,file="$W/vars.fd" \
    "${SLOT[@]}" -drive file="$W/win.raw",format=raw,if=none,id=hd0 -device "$DISK1" \
    "$@" \
    -device virtio-vga -display none -device vhost-vsock-pci,guest-cid=42 \
    -smbios type=11,value=io.systemd.credential.binary:tmpfiles.extra="$cred" \
    -netdev user,id=n0 -device virtio-net-pci,netdev=n0 \
    -qmp unix:"$W/qmp",server,nowait -serial file:"$OUT/$name-serial.log" \
    -daemonize -pidfile "$W/pid"
}
S() { ssh -q -i "$W/key" -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o ConnectTimeout=5 \
        -o ProxyCommand="socat - VSOCK-CONNECT:42:22" root@vm "$@"; }
shot() { python3 "$H/qmp.py" "$W/qmp" shot "$OUT/$1.png" || true; }
wait_ssh() { # TRIES
  for _ in $(seq "$1"); do S true 2>/dev/null && return 0; sleep 10; done; return 1
}
# Our own qemu only, by its pid file, which qemu removes when it ends.
vm_gone() { [ ! -f "$W/pid" ] || ! kill -0 "$(cat "$W/pid" 2>/dev/null)" 2>/dev/null; }
kill_vm() { [ -f "$W/pid" ] && kill "$(cat "$W/pid")" 2>/dev/null || true; for _ in $(seq 10); do vm_gone && return 0; sleep 1; done; }
stop_vm() {
  [ -f "$W/pid" ] || return 0
  S 'systemctl poweroff' 2>/dev/null || true
  for _ in $(seq 30); do vm_gone && return 0; sleep 2; done
  python3 "$H/qmp.py" "$W/qmp" quit 2>/dev/null || true; sleep 2
  kill_vm
}
fail() { log "FAIL: $*"; say "FAIL $*"; shot fail; stop_vm; finish; chmod -R a+rX "$OUT"; exit 1; }
MARK='NIZHO-FAKE-WINDOWS-BOOTED path=microsoft'
marker_wait() { # SERIAL-LOG SECONDS: prints the seconds it took
  local t0=$SECONDS
  while [ $((SECONDS - t0)) -lt "$2" ]; do
    grep -aq "$MARK" "$1" 2>/dev/null && { echo $((SECONDS - t0)); return 0; }
    sleep 2
  done
  return 1
}
unlock() { # NAME WHAT
  for attempt in 1 2; do
    sleep 60; shot "$1-$attempt-prompt"
    python3 "$H/qmp.py" "$W/qmp" type "$SECRET_NOW"
    wait_ssh 30 && return 0
  done
  fail "the installed system did not answer after the $2"
}
pnum() { gpt -p "$W/win.raw" | awk -v n="$1" '$NF==n {print $1}'; }

if [ "$MODE" = erase ]; then . "$H/whole-disk.sh"; exit 0; fi

# ── 1. the live system ────────────────────────────────────────────────────────────────────────
log "boot the live ISO (Secure Boot $SB)"
tpm_on
vm live -drive file="$ISO",media=cdrom,readonly=on,if=none,id=cd0 -device ide-cd,drive=cd0,bootindex=0 "${EMPTY4K[@]}" "${TPM_ARGS[@]}"
sleep 45; shot live-0-boot
wait_ssh 60 || fail "the live system did not answer over SSH within 10 minutes"
log "live system up"
sleep 20; shot live-1-installer
S 'mokutil --sb-state; cat /proc/cmdline; findmnt /; ls -l /dev/tpm*; cat /sys/class/tpm/tpm0/tpm_version_major; systemctl --failed --no-legend' > "$OUT/live-system.txt" 2>&1 || true
grep -q "SecureBoot $SBSTATE" "$OUT/live-system.txt" || fail "Secure Boot is not $SB in the live system"
# Windows registers itself in the firmware: the install must keep this entry.
S "efibootmgr -c -d /dev/vda -p 1 -L 'Windows Boot Manager' -l '\\EFI\\Microsoft\\Boot\\bootmgfw.efi'" > "$OUT/efibootmgr-create.txt" 2>&1 || fail "could not add the Windows Boot Manager entry: $(tail -c 300 "$OUT/efibootmgr-create.txt")"

# ── 2. probe, plan ────────────────────────────────────────────────────────────────────────────
log "probe"
S '/usr/libexec/nizho-install probe' > "$OUT/probe.json" || fail "probe"
if [ "$SS" = 4096 ]; then
  python3 -I - "$OUT/probe.json" <<'PY' || fail "probe does not say 4096-byte sectors for both disks"
import json, sys
d = {x["serial"]: x for x in json.load(open(sys.argv[1])) if x.get("serial")}
assert d["NIZHOTEST1"]["sector"] == d["NIZHOTEST2"]["sector"] == 4096 and d["NIZHOTEST1"]["path"] == "/dev/vda", d
PY
  log "plan for an empty disk with 4096-byte sectors"
  S 'mkdir -p /run/nizho-install && /usr/libexec/nizho-install plan --disk "$(lsblk -dnro PATH,SERIAL | sed -n "s/ NIZHOTEST2$//p")" --mode empty --no-encrypt --image oci:/usr/lib/nizho-install/image --keymap us --out /run/nizho-install/plan-empty.json' \
    > "$OUT/plan-empty.json" || fail "plan for the empty disk: $(tail -c 600 "$OUT/plan-empty.json")"
  pass "probe says 4096-byte sectors; an empty disk with them has a plan"
fi
log "plan next to Windows"
rc=0
S "mkdir -p /run/nizho-install && /usr/libexec/nizho-install plan --disk /dev/vda --mode free ${TPMARG[*]:-} --image oci:/usr/lib/nizho-install/image --keymap us --out /run/nizho-install/plan.json" \
  > "$OUT/plan.json" || rc=$?
if [ "$MODE" = refused ]; then
  [ "$rc" = 3 ] || fail "plan exited $rc, not 3 (refused): $(tail -c 600 "$OUT/plan.json")"
  grep -q elsewhere "$OUT/plan.json" || fail "the refusal does not say 'elsewhere': $(tail -c 600 "$OUT/plan.json")"
  msg=$(python3 -c 'import json,sys
for l in open(sys.argv[1]):
    try: print(json.loads(l)["message"])
    except Exception: pass' "$OUT/plan.json")
  pass "plan refused: $msg"
  stop_vm; finish; chmod -R a+rX "$OUT"; log "PASS"; exit 0
fi
[ "$rc" = 0 ] || fail "plan: $(tail -c 600 "$OUT/plan.json")"
planinfo=$(python3 - "$OUT/plan.json" "$MODE" <<'PY'
import json, sys
p = json.load(open(sys.argv[1])); mode = sys.argv[2]
kind = next(iter(p["esp_choice"]))
rows = sorted([r for r in p["rows"] if r.get("file") and r["activity"] == "create"], key=lambda r: r["offset"])
labels = [r["label"] for r in rows]
want = ["nizho-boot", "nizho-root"] + (["nizho-esp"] if mode == "new" else [])
assert kind.lower() == mode, f"esp_choice is {kind}, expected {mode}"
assert labels == want, f"created partitions in order {labels}, expected {want}"
print("\t".join([kind, ",".join(l.replace("nizho-", "") for l in labels), p["efi_vendor"], p["entry_label"], p.get("esp_node") or ""]))
PY
) || fail "the plan is not what this layout needs: $planinfo"
IFS=$'\t' read -r KIND ORDER VENDOR ENTRY ESPNODE <<< "$planinfo"
pass "plan esp_choice=$KIND order=$ORDER"

# What apply is told was confirmed (it refuses a plan that differs): what this layout asked for above, the
# disk, free space, encryption and whether Windows' EFI partition (the first) is shared, and the size and
# serial number that lsblk gives in the machine. Nothing here is read from plan.json. One quoted string for S.
apply_words() { # SIZE SERIAL MODE
  local words=(/usr/libexec/nizho-install apply --plan /run/nizho-install/plan.json --disk /dev/vda --size "$1" --mode free --encrypt yes)
  if [ -n "$2" ]; then words+=(--serial "$2"); fi
  if [ "$3" = shared ]; then words+=(--shares /dev/vda1); fi
  printf '%q ' "${words[@]}"
}

# ── 3. apply ──────────────────────────────────────────────────────────────────────────────────
DISKSIZE=$(S 'lsblk -bdno SIZE /dev/vda' | tr -d '[:space:]') || fail "lsblk gave no size for /dev/vda"
[[ $DISKSIZE =~ ^[0-9]+$ ]] || fail "lsblk gave no size for /dev/vda: '$DISKSIZE'"
SERIAL=$(S 'lsblk -dno SERIAL /dev/vda' | sed 's/^[[:space:]]*//; s/[[:space:]]*$//') || fail "lsblk failed for /dev/vda"
log "apply for a disk of another size: must be refused with nothing written"
table=$(S 'sfdisk --dump /dev/vda') || fail "sfdisk could not read /dev/vda"
call=$(apply_words $((DISKSIZE + 512)) "$SERIAL" "$MODE")
rc=0
S "$call" < /dev/null > "$OUT/apply-refused.out" 2>&1 || rc=$?
[ "$rc" = 3 ] || fail "apply for a disk of another size exited $rc, not 3: $(tail -c 800 "$OUT/apply-refused.out")"
[ "$(S 'sfdisk --dump /dev/vda')" = "$table" ] || fail "the refused apply changed the partition table"
pass "apply refused a disk of another size; partition table the same"
log "apply"
call=$(apply_words "$DISKSIZE" "$SERIAL" "$MODE")
rc=0
printf '%s\n' "$SECRET" | S "$call" > "$OUT/apply.out" 2> "$OUT/apply.err" || rc=$?
S 'cat /run/nizho-install/install.log' > "$OUT/install.log" 2>&1 || true
S 'efibootmgr -v' > "$OUT/efibootmgr-live.txt" 2>&1 || true
shot live-2-after-apply
[ "$rc" = 0 ] || fail "apply exited $rc: $(tail -c 800 "$OUT/apply.out")"
RK=$(python3 -c 'import json,sys
for l in open(sys.argv[1]):
    try: e = json.loads(l)
    except ValueError: continue
    if e.get("event") == "done": print(e["result"].get("recovery_key") or "")' "$OUT/apply.out")
[ -n "$RK" ] || fail "apply showed no recovery key"
if grep -qF "$SECRET" "$OUT/install.log" "$OUT/apply.out" "$OUT/apply.err"; then fail "the PIN or passphrase is in a log"; fi
if grep -qF "$RK" "$OUT/install.log" "$OUT/apply.err"; then fail "the recovery key is in a log"; fi
# Only the screen gets the key: keep it out of the uploaded results.
sed -i "s/$RK/RECOVERY-KEY/" "$OUT/apply.out"
grep -q "verify FAILED" "$OUT/install.log" && fail "the installer's own checks failed: $(grep 'verify FAILED' "$OUT/install.log" | head -3)"
pass "apply exit 0; secret in no log"
stop_vm

# ── 4. what the install left ──────────────────────────────────────────────────────────────────
log "check Windows, the EFI partitions and the firmware entries"
gpt -p "$W/win.raw" > "$OUT/gpt-after.txt"
bash "$H/check-windows.sh" verify "$W/win.raw" "$W/gpt-before" "$MODE" "$NPARTS" "$VENDOR" | tee "$OUT/windows-check.txt" || fail "Windows or an EFI partition changed: $(cat "$OUT/windows-check.txt")"
pass "$(grep '^kept partitions identical' "$OUT/windows-check.txt")"
pass "$(grep -E '^(other ESPs byte-identical|shared ESP: only)' "$OUT/windows-check.txt")"
BOOTN=$(pnum nizho-boot); ROOTN=$(pnum nizho-root)
if [ "$MODE" = new ]; then
  ESPN=$(pnum nizho-esp); ESPNODE=/dev/vda$ESPN
else
  ESPN=1; ESPNODE=/dev/vda1
fi
ESPUUID=$(gpt -i "$ESPN" "$W/win.raw" | awk '/unique GUID/ {print tolower($4)}')
HEADER="LAYOUT $LAYOUT mode=$MODE esp=$ESPNODE sb=$SB"
grep -qi "Windows Boot Manager.*HD(1,GPT,$WINUUID" "$OUT/efibootmgr-live.txt" || fail "the Windows Boot Manager firmware entry is gone or changed: $(cat "$OUT/efibootmgr-live.txt")"
grep -qi "$ENTRY.*HD($ESPN,GPT,$ESPUUID" "$OUT/efibootmgr-live.txt" || fail "no \"$ENTRY\" entry on $ESPNODE ($ESPUUID): $(cat "$OUT/efibootmgr-live.txt")"
pass "firmware: \"Windows Boot Manager\" kept; \"$ENTRY\" -> $ESPUUID"
# bootuuid.cfg on the EFI partition Nizho uses: the Windows fallback must be in it.
estart=$(gpt -i "$ESPN" "$W/win.raw" | awk '/First sector/ {print $3}')
mtype -i "$W/win.raw@@$((estart * SS))" "::EFI/$VENDOR/bootuuid.cfg" > "$OUT/bootuuid.cfg" 2>/dev/null || fail "no EFI/$VENDOR/bootuuid.cfg on $ESPNODE"
grep -q '^# nizho-install: Windows fallback begin' "$OUT/bootuuid.cfg" && grep -q '^# nizho-install: Windows fallback end' "$OUT/bootuuid.cfg" || fail "bootuuid.cfg has no Windows fallback: $(cat "$OUT/bootuuid.cfg")"
BUSUM=$(sha256sum < "$OUT/bootuuid.cfg" | cut -c1-64)
pass "bootuuid.cfg fallback present sha256=$BUSUM"

# ── 5. the installed system ───────────────────────────────────────────────────────────────────
SECRET_NOW=$SECRET
log "boot the installed disk"
tpm_on
vm installed "${TPM_ARGS[@]}"
unlock installed "secret"
log "installed system up"
sleep 30; shot installed-3-running
S 'bootc status; echo; cat /proc/cmdline; echo; findmnt /sysroot; echo; efibootmgr -v; echo; cat /boot/grub2/custom.cfg; echo; mokutil --sb-state; systemctl is-system-running; echo; systemd-cryptenroll "$(blkid -t TYPE=crypto_LUKS -o device)"; echo "efi-mount: $(findmnt -n -o SOURCE /boot/efi)"; bootupctl status; ls -Z /boot/bootupd-state.json' \
  > "$OUT/installed-system.txt" 2>&1 || true
# bootupd must know its EFI component (its updates rely on that state), and with its own EFI
# partition Nizho keeps that partition at /boot/efi: bootupd's updates use a mounted ESP and would
# otherwise write to every EFI partition on the disk, Windows' one included.
grep -q "^Component EFI" "$OUT/installed-system.txt" || fail "bootupctl status shows no EFI component"
if [ "$MODE" = new ]; then
  grep -qx "efi-mount: $ESPNODE" "$OUT/installed-system.txt" || fail "/boot/efi is not Nizho's own EFI partition $ESPNODE: $(grep efi-mount "$OUT/installed-system.txt")"
  pass "/boot/efi is Nizho's own EFI partition ($ESPNODE)"
fi
awk '/^  booted:/{b=1} /^  rollback:/{b=0} b && /imageDigest: sha256:/{f=1} END{exit !f}' "$OUT/installed-system.txt" || fail "bootc status did not report a booted image"
grep -q "Windows" "$OUT/installed-system.txt" || fail "no Windows entry in custom.cfg"
# The disk's keys: the TPM one (hp100) or the passphrase, and the recovery key; no other (the one-time key is gone).
keys=$(awk '/^SLOT/{k=1; next} /^efi-mount:/{k=0} k && NF==2{print $2}' "$OUT/installed-system.txt" | sort | tr '\n' ' ')
[ "$keys" = "$KEYS" ] || fail "the disk's keys are '$keys', not '$KEYS'"
how="$([ "$TPMPIN" = 1 ] && echo 'TPM + PIN' || echo passphrase)"

# 7. Windows through the firmware entry: BootNext, then reboot.
WINNUM=$(S efibootmgr | awk '/Windows Boot Manager/ {print substr($1, 5, 4); exit}')
[ -n "$WINNUM" ] || fail "no Windows Boot Manager entry in the installed system's firmware list"
S "efibootmgr -n $WINNUM" > "$OUT/efibootmgr-next.txt" 2>&1 || fail "efibootmgr -n failed"
S 'systemctl reboot' 2>/dev/null || true
t=$(marker_wait "$OUT/installed-serial.log" 180) || fail "Windows did not start through the firmware entry (Boot$WINNUM) within 180 s"
pass "Windows via firmware entry, Secure Boot $SB (Boot$WINNUM, $t s)"
for _ in $(seq 30); do vm_gone && break; sleep 2; done; kill_vm

# 8. Windows through the GRUB entry, picked on the menu as a person would. grub2-reboot cannot do
# this: the static GRUB config bootupd installs does not read next_entry.
log "boot the installed disk again, for the GRUB entry"
tpm_on
vm installed2 "${TPM_ARGS[@]}"
# The menu stays 5 s and when it appears cannot be seen from here, so press End once a second while
# the firmware and GRUB start. The first press GRUB reads stops the countdown and selects the last
# entry, "UEFI Firmware Settings" (this firmware has it); the firmware ignores the key. Windows is
# two above it, directly after the Nizho entries: "Basic graphics" is between them (12_nizho_menu.cfg).
for _ in $(seq 20); do python3 "$H/qmp.py" "$W/qmp" key end || true; done
for _ in 1 2; do python3 "$H/qmp.py" "$W/qmp" key up || true; done
shot grub-menu
python3 "$H/qmp.py" "$W/qmp" key ret || true
t=$(marker_wait "$OUT/installed2-serial.log" 120) || fail "Windows did not start through the GRUB entry"
pass "Windows via GRUB entry, Secure Boot $SB ($t s)"
for _ in $(seq 30); do vm_gone && break; sleep 2; done; kill_vm

# 9. hp100: the recovery key, without the TPM.
if [ "$BASE" = hp100 ]; then
  log "boot the installed disk without a TPM: the recovery key"
  vm recovery
  SECRET_NOW=$RK
  unlock recovery "recovery key"
  log "installed system up (recovery key)"
  stop_vm
  pass "installed boots ($how); recovery key boot (hp100)"
else
  pass "installed boots ($how)"
fi

# 10. hp100: only Nizho's system partition deleted. What happens is not decided: recorded, not judged.
if [ "$BASE" = hp100 ]; then
  log "delete only the system partition ($ROOTN); boot with no keys for 240 s (information only)"
  gpt -d "$ROOTN" "$W/win.raw" > /dev/null
  tpm_on
  vm rootonly "${TPM_ARGS[@]}"
  sleep 240; shot rootonly
  kill_vm
  last=$(strings -a "$OUT/rootonly-serial.log" | grep -v '^\s*$' | tail -5 | tr '\n' '|')
  if grep -aq "$MARK" "$OUT/rootonly-serial.log"; then last="$last (Windows started by itself)"; else last="$last (Windows did not start)"; fi
  say "INFO root-only deletion: $last"
fi

# 11. the deletion test: boot (and system) partition gone, nobody touches the keyboard.
log "delete Nizho's boot partition ($BOOTN) and system partition ($ROOTN); boot with no input"
gpt -d "$BOOTN" "$W/win.raw" > /dev/null
gpt -d "$ROOTN" "$W/win.raw" > /dev/null 2>&1 || true
tpm_on
t0=$SECONDS
vm deleted "${TPM_ARGS[@]}"
t=$(marker_wait "$OUT/deleted-serial.log" 180) || { shot deleted; fail "Windows did not start by itself within 180 s after the deletion"; }
t=$((SECONDS - t0))
shot deleted
for _ in $(seq 30); do vm_gone && break; sleep 2; done; kill_vm
pass "deletion: boot+root removed -> Windows in $t s, no keypress"
pend=$(gpt -i "$PBEFORE" "$W/win.raw" | awk '/Last sector/ {print $3}')
if [ "$SS" = 512 ]; then sfdisk -F "$W/win.raw"; else printf 'F\nq\n' | fdisk -b 4096 "$W/win.raw"; fi > "$OUT/free-after-deletion.txt" 2>&1 || true
awk -v want=$((pend + 1)) '$1 ~ /^[0-9]+$/ && $1 == want {f=1} END {exit !f}' "$OUT/free-after-deletion.txt" \
  || fail "no free area starts at $((pend + 1)) (the end of partition $PBEFORE + 1): $(cat "$OUT/free-after-deletion.txt")"
pass "freed space starts at $((pend + 1)) = end of partition $PBEFORE + 1"
bash "$H/check-windows.sh" verify "$W/win.raw" "$W/gpt-before" "$MODE" "$NPARTS" "$VENDOR" | tee "$OUT/windows-check-after-deletion.txt" || fail "after the deletion, Windows or an EFI partition changed"
gpt -p "$W/win.raw" > "$OUT/gpt-after-deletion.txt"

need "plan esp_choice" "apply refused a disk" "apply exit 0" "kept partitions" "firmware:" "bootuuid.cfg fallback" "installed boots" \
     "Windows via firmware entry" "Windows via GRUB entry" "deletion:" "freed space starts" || { finish; exit 1; }
finish
chmod -R a+rX "$OUT"
log "PASS"
