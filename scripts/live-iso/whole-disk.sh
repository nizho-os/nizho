# shellcheck shell=bash
# whole-disk.sh: the layouts that erase a whole disk. run.sh sources it once the test disk is made: a disk with a
# fake Windows on it and the serial number NIZHOTEST1. Beside it stands a second disk with another system
# (other-disk.sh, NIZHOTEST2), which must stay byte for byte the same.
#   erase   the backend, encrypted, unlocked by the TPM with a PIN. Before it, what must be refused with nothing
#           written: the plan for the confirmed disk when the confirmed disk is another one, when one of its
#           partitions is mounted, and when another disk (a copy with another serial number) has been put in its
#           place; and a disk that is LVM or RAID as a whole, while a volume on it is in use. The live system must
#           not start such a volume by itself, so an old LVM disk and one disk of an old mirror are erased and
#           installed on too; and beside a Linux on LVM and RAID partitions Nizho goes into the free space only.
#   erase-plain  the backend, not encrypted; nothing before it.
#   erase-plain-4k  the same on a disk with 4096-byte sectors; the second disk has 512.
#   window  through Nizho Install's window (window.py), encrypted, unlocked by the TPM with a PIN.
# Then, for all of them: one real systemd-repart run, on the right disk; that disk has exactly the planned partitions; the
# second disk is unchanged; the installed system starts from the erased disk without the ISO, by its own firmware entry,
# and leaves the second disk unchanged too.
# shellcheck disable=SC2154,SC2034  # W, OUT, H, S and the other helpers are run.sh's; run.sh uses what is set here

disk_sum() { sha256sum < "$1" | cut -c1-64; }
same_other() { # WHEN
  local now; now=$(disk_sum "$W/other.raw")
  [ "$now" = "$OTHERSUM" ] || fail "the second disk changed $1: sha256 $OTHERSUM before, $now now"
  pass "second disk byte for byte the same $1 (sha256 $now)"
}
by_serial() { S "lsblk -dnro PATH,SERIAL" | awk -v s="$1" '$2 == s {print $1}'; }
wait_disk() { # PATH SERIAL [NODE]: the disk with this serial number is at PATH, and NODE (its first partition) is there
  for _ in $(seq 60); do
    [ "$(by_serial "$2")" = "$1" ] && S "udevadm settle; [ -b ${3:-${1}1} ]" && return 0
    sleep 1
  done
  fail "no disk $2 at $1 within a minute: $(S 'lsblk -dnro PATH,SERIAL' | tr '\n' ' ')"
}
is_same() { qemu-img compare -U -f raw -F raw "$1" "$2" > "$OUT/compare.txt" 2>&1; }
swap() { # FILE SERIAL: takes the first disk out and puts FILE in its place
  python3 "$H/qmp.py" "$W/qmp" unplug disk1 || fail "the disk in the first disk's place could not be taken out"
  python3 "$H/qmp.py" "$W/qmp" plug disk1 "$1" "virtio-blk-pci,bus=slot1,serial=$2" || fail "$2 could not be put in"
}

log "make the second disk"
bash "$H/other-disk.sh" "$W/other.raw" > "$OUT/other-disk.txt"
OTHERSUM=$(disk_sum "$W/other.raw")
OTHER=(-drive "file=$W/other.raw,format=raw,if=none,id=hd1" -device "virtio-blk-pci,drive=hd1,serial=NIZHOTEST2")
# The first disk goes into a slot that can be emptied while the machine runs.
SLOT=(-device "pcie-root-port,id=slot1,chassis=1")
DISK1=virtio-blk-pci,id=disk1,bus=slot1,drive=hd0,bootindex=1,serial=NIZHOTEST1$SECTORS
if [ "$BASE" = erase ]; then cp --sparse=always "$W/win.raw" "$W/twin.raw"; fi

log "boot the live ISO (Secure Boot $SB)"
tpm_on
live=(-drive "file=$ISO,media=cdrom,readonly=on,if=none,id=cd0" -device "ide-cd,drive=cd0,bootindex=0" "${OTHER[@]}" "${TPM_ARGS[@]}")
# Window: an absolute pointer, and the machine ends when the window's Restart restarts it.
if [ "$BASE" = window ]; then live+=(-device qemu-xhci -device usb-tablet -no-reboot); fi
vm live "${live[@]}"
wait_ssh 60 || fail "the live system did not answer over SSH within 10 minutes"
log "live system up"
S 'mokutil --sb-state; cat /proc/cmdline; ls -l /dev/tpm*; lsblk -o PATH,SIZE,SERIAL,FSTYPE,PARTLABEL; systemctl --failed --no-legend' > "$OUT/live-system.txt" 2>&1 || true
grep -q "SecureBoot $SBSTATE" "$OUT/live-system.txt" || fail "Secure Boot is not $SB in the live system"
DISK=$(by_serial NIZHOTEST1); SECOND=$(by_serial NIZHOTEST2)
[ -n "$DISK" ] && [ -n "$SECOND" ] || fail "the live system does not show both disks: $(cat "$OUT/live-system.txt")"
HEADER="LAYOUT $LAYOUT mode=erase disk=$DISK second=$SECOND sb=$SB"
S "efibootmgr -c -d $DISK -p 1 -L 'Windows Boot Manager' -l '\\EFI\\Microsoft\\Boot\\bootmgfw.efi'" > "$OUT/efibootmgr-create.txt" 2>&1 || fail "could not add the Windows Boot Manager entry: $(tail -c 300 "$OUT/efibootmgr-create.txt")"

if [ "$BASE" = window ]; then how="TPM + PIN"; ENC=yes
elif [ "$BASE" = erase-plain ]; then how="no encryption"; ENC=no; KEYARG=--no-encrypt
else how="TPM + PIN"; ENC=yes; KEYARG=--tpm
fi
if [ "$BASE" != window ]; then
  plan_disk() { # NAME [MODE]: a plan for the disk at $DISK
    S "/usr/libexec/nizho-install plan --disk $DISK --mode ${2:-erase} $KEYARG --image oci:/usr/lib/nizho-install/image --keymap us --out /run/nizho-install/$1.json" > "$OUT/$1.json"
  }
  plan_erase() { plan_disk "$1" || fail "plan: $(tail -c 600 "$OUT/$1.json")"; }
  log "plan: erase $DISK ($how)"
  plan_erase plan
  SIZE=$(S "lsblk -bdno SIZE $DISK" | tr -d '[:space:]')
  # The disk and its serial number are what this layout asked for, not what plan.json says.
  apply_erase() { # DISK SERIAL OUTPUT [PLAN [MODE]]: apply for that plan, told that this disk was confirmed; prints its exit code
    local rc=0
    printf '%s\n' "$PIN" | S "/usr/libexec/nizho-install apply --plan /run/nizho-install/${4:-plan}.json --disk $1 --size $SIZE --serial $2 --mode ${5:-erase} --encrypt $ENC" > "$OUT/$3" 2>&1 || rc=$?
    echo "$rc"
  }
fi
if [ "$BASE" = erase ]; then
  refused() { # EXIT-CODE OUTPUT WANTED-CODE WANTED-WORDS
    [ "$1" = "$3" ] || fail "apply exited $1, not $3: $(tail -c 800 "$OUT/$2")"
    grep -q "$4" "$OUT/$2" || fail "the refusal does not say '$4': $(tail -c 800 "$OUT/$2")"
    if grep -q '"step":"partition"' "$OUT/$2"; then fail "the refused apply said that it writes: $(tail -c 800 "$OUT/$2")"; fi
  }
  plan_refused() { # NAME WORDS: the disk is refused when it is picked, before a plan is made
    local rc=0
    plan_disk "$1" || rc=$?
    [ "$rc" = 3 ] && grep -q "$DISK $2in use, so it cannot be erased now" "$OUT/$1.json" || fail "the plan for a disk in use was not refused (exit $rc): $(tail -c 600 "$OUT/$1.json")"
  }
  install_on() { # NAME SERIAL [MODE and what goes with it]: carries out that plan in full
    local rc
    rc=$(apply_erase "$DISK" "$2" "apply-$1.out" "plan-$1" "${3:-erase}")
    # Its own log: the last install's log must show one install.
    S "cd /run/nizho-install && mv install.log install-$1.log && cat install-$1.log" > "$OUT/install-$1.log" 2>&1 || true
    [ "$rc" = 0 ] || fail "the install ($1) did not go as expected (exit $rc): $(tail -c 1200 "$OUT/apply-$1.out")"
    if grep -q "verify FAILED" "$OUT/install-$1.log"; then fail "the installer's own checks failed ($1): $(grep -m 3 'verify FAILED' "$OUT/install-$1.log")"; fi
    # The next disk starts as on a computer without Nizho.
    S "efibootmgr | sed -n 's/^Boot\\(....\\)\\* Nizho.*/\\1/p' | xargs -rn1 efibootmgr -q -B -b" || fail "the firmware entry could not be removed again"
  }
  parts_now() { S "udevadm settle; lsblk -nro PARTLABEL $DISK" | sed '/^$/d' | tr '\n' ' ' | sed 's/\\x20/ /g'; }
  put_in() { swap "$1" "$2"; wait_disk "$DISK" "$2" "$DISK"; }
  held() { S "ls /sys/class/block/${DISK#/dev/}/holders | grep -q ."; }
  # A disk that is LVM or RAID as a whole. As the stick finds it: nothing on it runs, and it can be erased. While
  # its volume runs: refused when it is picked and by apply, with nothing written.
  old_disk() { # LVM|RAID SERIAL MAKE START STOP
    local n=${1,,} img; img=$W/$n.raw
    log "a disk that is $1 as a whole: left alone by the live system, refused while it is in use, then erased"
    truncate -s 80G "$img"
    put_in "$img" "$2"
    S "$3 && sync" > "$OUT/$n.txt" 2>&1 || fail "$1: $(tail -c 600 "$OUT/$n.txt")"
    # Out and in again, as it is for a person: the disk is there when the stick starts.
    put_in "$img" "$2"
    for _ in $(seq 20); do
      if held; then say "INFO the live system started the old $1 disk's volume by itself"; fail "an old $1 disk could not be erased from this stick"; fi
      sleep 1
    done
    say "INFO the live system did not start the old $1 disk's volume by itself"
    plan_erase "plan-$n"
    grep -q "is part of a RAID set\|holds LVM volumes" "$OUT/plan-$n.json" || fail "the plan does not say that the disk is $1"

    S "$4" >> "$OUT/$n.txt" 2>&1 && held || fail "the $1 volume did not start: $(tail -c 600 "$OUT/$n.txt")"
    S "lsblk -o PATH,TYPE,SERIAL,FSTYPE $DISK; sleep 2; sync; blockdev --flushbufs $DISK" >> "$OUT/$n.txt" 2>&1
    cp --sparse=always "$img" "$W/before.raw"
    plan_refused "plan-$n-used" "holds $1 volumes that are "
    refused "$(apply_erase "$DISK" "$2" "apply-refused-$n.out" "plan-$n")" "apply-refused-$n.out" 1 "$DISK holds $1 volumes that are in use, so nothing was written"
    S "sync; blockdev --flushbufs $DISK"
    is_same "$img" "$W/before.raw" || fail "a refusal wrote to the $1 disk: $(cat "$OUT/compare.txt")"
    rm -f "$W/before.raw"
    pass "plan and apply refused a disk that is $1 as a whole, with a volume in use; byte for byte the same"

    S "$5" >> "$OUT/$n.txt" 2>&1 || fail "the $1 volume could not be stopped: $(tail -c 600 "$OUT/$n.txt")"
    install_on "$n" "$2"
    [ "$(parts_now)" = "EFI System Partition nizho-boot nizho-root " ] || fail "the erased $1 disk has other partitions: $(parts_now)"
    if S "pvs --noheadings -o pv_name 2>/dev/null | grep -q $DISK || mdadm --examine $DISK 2>/dev/null | grep -q 'Raid Level'"; then fail "the erased disk is still $1"; fi
    pass "an old $1 disk was erased and installed on; nothing of $1 is left on it"
    rm -f "$img"  # the machine still has it open until the next disk goes in
  }
  log "the confirmed disk is not the plan's: must be refused"
  refused "$(apply_erase "$DISK" NIZHOTEST3 apply-refused-serial.out)" apply-refused-serial.out 3 "is not the disk that was confirmed"
  refused "$(apply_erase "$SECOND" NIZHOTEST2 apply-refused-disk.out)" apply-refused-disk.out 3 "and the disk that was confirmed is $SECOND"
  pass "apply refused the plan when the confirmed disk was another one (serial number; $SECOND)"

  log "a partition of the disk is mounted: must be refused"
  S "mkdir -p /run/held && mount -o ro ${DISK}1 /run/held" || fail "${DISK}1 could not be mounted"
  plan_refused plan-mounted "is "
  refused "$(apply_erase "$DISK" NIZHOTEST1 apply-refused-mounted.out)" apply-refused-mounted.out 1 "$DISK is in use, so nothing was written. Restart from the stick"
  # The disk has its partitions back, so the next plan still says what would be lost.
  parts=$(S "umount /run/held; lsblk -nro NAME,TYPE $DISK" | grep -c ' part$' || true)
  [ "$parts" = 4 ] || fail "after the refusal the system has $parts of the disk's 4 partitions"
  plan_erase plan-again
  grep -q "Windows is on this disk" "$OUT/plan-again.json" || fail "after the refusal the plan does not name Windows"
  S "sync; blockdev --flushbufs $DISK"
  is_same "$W/win.raw" "$W/twin.raw" || fail "the refused apply wrote to the disk in use: $(cat "$OUT/compare.txt")"
  pass "plan and apply refused a disk with a mounted partition; byte for byte the same, its 4 partitions back, the next plan names Windows"

  KEYARG=--no-encrypt; ENC=no
  old_disk LVM NIZHOTEST4 \
    "vgcreate -y held $DISK && lvcreate -y -n files -L 1G held && mkfs.ext4 -q /dev/held/files && vgchange -an held && rm -f /etc/lvm/devices/system.devices" \
    "vgchange -ay held" "vgchange -an held"
  # One disk of a mirror whose other disk is gone.
  old_disk RAID NIZHOTEST5 \
    "mdadm --create /dev/md/old --run --level=1 --raid-devices=2 --metadata=1.2 $DISK missing && mkfs.ext4 -q /dev/md/old 1G && mdadm --stop /dev/md/old" \
    "mdadm --assemble --run /dev/md/old $DISK" "mdadm --stop /dev/md/old"

  log "beside a Linux on LVM and RAID: named, and only the free space is used"
  truncate -s 80G "$W/linux.raw"
  put_in "$W/linux.raw" NIZHOTEST6
  S "printf 'label: gpt\nsize=600M, type=U\nsize=3G, type=E6D6D379-F507-44C2-A23C-238F2A3DF928\nsize=3G, type=A19D880F-05FC-4D3B-A006-743F0F84911E\nstart=163577856, size=1G, type=S\n' | sfdisk -q $DISK && udevadm settle && mkfs.vfat -F 32 ${DISK}1 \
    && vgcreate -y theirs ${DISK}2 && lvcreate -y -n root -L 1G theirs && mkfs.ext4 -q /dev/theirs/root && vgchange -an theirs && rm -f /etc/lvm/devices/system.devices \
    && mdadm --create /dev/md/home --run --level=1 --raid-devices=2 --metadata=1.2 ${DISK}3 missing && mkfs.ext4 -q /dev/md/home 1G && mdadm --stop /dev/md/home && sync" > "$OUT/linux.txt" 2>&1 \
    || fail "the other Linux: $(tail -c 600 "$OUT/linux.txt")"
  put_in "$W/linux.raw" NIZHOTEST6
  theirs() { S "sync; blockdev --flushbufs $DISK; for p in 2 3; do sha256sum < $DISK\$p; done; sfdisk -d $DISK | sed -n 's/, uuid=.*//; /${DISK##*/}[1234] :/p'"; }
  before=$(theirs)
  plan_disk plan-linux free || fail "plan: $(tail -c 600 "$OUT/plan-linux.json")"
  python3 -I - "$OUT/plan-linux.json" "$DISK" <<'PY' || fail "the plan beside another Linux is not as expected"
import json, sys
p, disk = json.load(open(sys.argv[1])), sys.argv[2]
assert p["disk"]["other_linux"] == [disk + n for n in "234"], p["disk"]["other_linux"]
assert any(w.startswith("Another Linux system is on this disk") for w in p["warnings"]), p["warnings"]
kept = sorted((k["start"] * 512, (k["start"] + k["size"]) * 512) for k in p["kept"])
made = [(r["offset"], r["offset"] + r["raw_size"]) for r in p["rows"] if r["activity"] == "create"]
assert len(kept) == 4 and made and all(kept[2][1] <= a < b <= kept[3][0] for a, b in made), (kept, made)
PY
  install_on linux NIZHOTEST6 "free --shares ${DISK}1"
  [ "$(theirs)" = "$before" ] || fail "the other Linux's partitions are not as they were: $before; now $(theirs)"
  pass "beside a Linux on LVM and RAID: the plan names it, the install went into the free space, its LVM and RAID partitions are byte for byte the same"
  KEYARG=--tpm; ENC=yes

  log "another disk in the confirmed disk's place: a copy, only its serial number differs"
  swap "$W/twin.raw" NIZHOTEST3
  rm -f "$W/linux.raw"
  wait_disk "$DISK" NIZHOTEST3
  refused "$(apply_erase "$DISK" NIZHOTEST1 apply-refused-swap.out)" apply-refused-swap.out 1 "$DISK is no longer the disk that was planned"
  # Not even its partitions were touched: the kernel was told nothing about it.
  last=$(S "tac /run/nizho-install/install.log | sed '/^== check/q'")
  if grep -q '^\$ partx' <<< "$last"; then fail "apply told the kernel to drop the partitions of the wrong disk"; fi
  swap "$W/win.raw" NIZHOTEST1
  is_same "$W/win.raw" "$W/twin.raw" || fail "a refused apply wrote to a disk: $(cat "$OUT/compare.txt")"
  rm -f "$W/twin.raw"
  pass "apply refused another disk in the confirmed disk's place (NIZHOTEST3 at $DISK); both disks byte for byte the same"
  wait_disk "$DISK" NIZHOTEST1
fi
if [ "$BASE" != window ]; then
  log "apply"
  rc=$(apply_erase "$DISK" NIZHOTEST1 apply.out)
  if [ "$BASE" = erase ]; then
    # As window.py does it: the recovery key goes to this file and is taken out of what is kept.
    python3 -I - "$OUT/apply.out" "$W/recovery-key" <<'PY'
import json, re, sys
text = open(sys.argv[1]).read()
keys = {json.loads(l)["key"] for l in text.splitlines() if l.startswith('{"event":"recovery_key"')}
for k in keys:
    text = text.replace(k, "RECOVERY-KEY")
open(sys.argv[1], "w").write(text)
open(sys.argv[2], "w").write("\n".join(keys))
PY
  fi
  shot live-after-apply
else
  log "install through the window"
  export -f S; export W
  # From here window.py takes the pictures: it leaves out the recovery key.
  shot() { :; }
  rc=0
  python3 -I "$H/window.py" install "$W/qmp" "$OUT" "$W" "$DISK" "$SECOND" "$PIN" > "$W/window.out" 2> "$OUT/window.err" || rc=$?
  cat "$W/window.out"; cat "$W/window.out" >> "$LINES"
fi
S 'cat /run/nizho-install/install.log' > "$OUT/install.log" 2>&1 || true
S 'efibootmgr -v' > "$OUT/efibootmgr-live.txt" 2>&1 || true
if [ "$ENC" = yes ]; then
  if grep -rqF -e "$PIN" "$OUT/install.log"; then fail "the PIN is in the install log"; fi
  if [ -s "$W/recovery-key" ] && grep -rqF -f "$W/recovery-key" "$OUT"; then fail "the recovery key is in a log"; fi
fi
[ "$rc" = 0 ] || fail "the install did not go as expected (exit $rc): $(tail -c 1500 "$OUT/$([ "$BASE" = window ] && echo window.err || echo apply.out)")"
if [ "$ENC" = yes ]; then
  grep -q 'added a TPM key that needs the PIN' "$OUT/install.log" || fail "no TPM key with a PIN was added"
  [ -s "$W/recovery-key" ] || fail "no recovery key was given"
  pass "install log: $(grep -m 1 'added a TPM key that needs the PIN' "$OUT/install.log")"
fi
if grep -q "verify FAILED" "$OUT/install.log"; then fail "the installer's own checks failed: $(grep 'verify FAILED' "$OUT/install.log" | head -3)"; fi

# What ran, from the installer's log: every write of a partition table, and on which disk.
grep -E '^\$ systemd-repart .*--dry-run=no' "$OUT/install.log" > "$OUT/repart-runs.txt" || true
[ "$(wc -l < "$OUT/repart-runs.txt")" = 1 ] && grep -q -- "--empty=force .* $DISK\$" "$OUT/repart-runs.txt" \
  || fail "expected one real systemd-repart run, erasing $DISK: $(cat "$OUT/repart-runs.txt")"
pass "install log: one real systemd-repart run, erasing $DISK"

if [ "$BASE" = window ]; then
  python3 -I "$H/window.py" restart "$W/qmp" "$OUT" "$W" 2>> "$OUT/window.err" || fail "Restart: $(tail -c 800 "$OUT/window.err")"
  for _ in $(seq 60); do vm_gone && break; sleep 2; done
  vm_gone || fail "the machine did not restart within 2 minutes after Restart"
  shot() { python3 "$H/qmp.py" "$W/qmp" shot "$OUT/$1.png" || true; }
  pass "window: the machine ended after Restart"
else
  stop_vm
fi

log "check both disks"
gpt -p "$W/win.raw" > "$OUT/gpt-after.txt"
table_json "$W/win.raw" > "$OUT/gpt-after.json"
made=$(python3 -I - "$OUT/plan.json" "$OUT/gpt-after.json" "$W/gpt-before" <<'PY'
import json, re, sys
plan, table = (json.load(open(p)) for p in sys.argv[1:3])
want = sorted((r["offset"], r["raw_size"], r["label"]) for r in plan["rows"] if r["activity"] == "create")
parts, ss = table["partitiontable"]["partitions"], table["partitiontable"].get("sectorsize", 512)
assert ss == plan["disk"]["sector"], f"sectors of {ss} bytes, the plan says {plan['disk']['sector']}"
got = sorted((p["start"] * ss, p["size"] * ss, p.get("name")) for p in parts)
assert want == got, f"planned {want}, on the disk {got}"
assert [w[2] for w in want] == ["EFI System Partition", "nizho-boot", "nizho-root"], f"unexpected partitions {want}"
old = {g.lower() for g in re.findall(r"unique GUID: (\S+)", open(sys.argv[3]).read())}
assert len(old) == 4 and not old & {p["uuid"].lower() for p in parts}, "a partition of the old system is still in the table"
print(parts[0]["uuid"].lower())
PY
) || fail "the erased disk does not have the planned partitions: $made"
ESPUUID=$made
pass "the erased disk has exactly the three planned partitions; the old system's four are gone"
same_other "after the install"
ENTRY=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["entry_label"])' "$OUT/plan.json")
grep -qi "$ENTRY.*HD(1,GPT,$ESPUUID" "$OUT/efibootmgr-live.txt" || fail "no \"$ENTRY\" entry on ${DISK}1 ($ESPUUID): $(cat "$OUT/efibootmgr-live.txt")"
pass "firmware: \"$ENTRY\" -> $ESPUUID"

log "boot the installed disk, without the ISO"
tpm_on
vm installed "${OTHER[@]}" "${TPM_ARGS[@]}"
if [ "$ENC" = yes ]; then
  SECRET_NOW=$PIN
  unlock installed "PIN"
else
  wait_ssh 30 || fail "the installed system did not answer"
fi
log "installed system up"
S 'timeout 180 systemctl is-system-running --wait' > "$OUT/running.txt" 2>&1 || true
shot installed-running
S 'bootc status; echo; cat /proc/cmdline; echo; efibootmgr -v; echo; mokutil --sb-state; echo; lsblk -o PATH,SIZE,TYPE,SERIAL,FSTYPE,PARTLABEL,MOUNTPOINTS; bootupctl status; echo "root-disk: $(lsblk -snro TYPE,SERIAL "$(findmnt -vno SOURCE /sysroot)" | awk "\$1 == \"disk\" {print \$2}")"; echo "root-crypt: $(lsblk -snro TYPE "$(findmnt -vno SOURCE /sysroot)" | grep -c crypt)"' \
  > "$OUT/installed-system.txt" 2>&1 || true
awk '/^  booted:/{b=1} /^  rollback:/{b=0} b && /imageDigest: sha256:/{f=1} END{exit !f}' "$OUT/installed-system.txt" || fail "bootc status did not report a booted image"
grep -q "^Component EFI" "$OUT/installed-system.txt" || fail "bootupctl status shows no EFI component"
grep -qx "root-disk: NIZHOTEST1" "$OUT/installed-system.txt" || fail "the system does not run from the erased disk: $(grep root-disk "$OUT/installed-system.txt")"
grep -qx "root-crypt: $([ "$ENC" = yes ] && echo 1 || echo 0)" "$OUT/installed-system.txt" || fail "encryption is not as chosen: $(grep root-crypt "$OUT/installed-system.txt")"
grep -q "SecureBoot $SBSTATE" "$OUT/installed-system.txt" || fail "Secure Boot is not $SB in the installed system"
cur=$(awk '/^BootCurrent:/ {print $2}' "$OUT/installed-system.txt")
grep -qi "^Boot$cur\* $ENTRY.*HD(1,GPT,$ESPUUID" "$OUT/installed-system.txt" || fail "it did not start by the \"$ENTRY\" entry (BootCurrent $cur)"
pass "installed boots ($how) from NIZHOTEST1 by its firmware entry, without the ISO, Secure Boot $SB"
stop_vm
same_other "after the installed system ran"

need "install log: one real" "the erased disk has" "second disk byte for byte the same after the install" "firmware:" "installed boots" \
     "second disk byte for byte the same after the installed" || { finish; exit 1; }
if [ "$BASE" = window ]; then
  need "window: two older plans" "window: apply runs the plan" "window: the last page" "window: killed while" "window: the machine ended" || { finish; exit 1; }
elif [ "$BASE" = erase ]; then
  need "apply refused the plan" "plan and apply refused a disk with a mounted" "plan and apply refused a disk that is LVM" "an old LVM disk was erased" \
       "plan and apply refused a disk that is RAID" "an old RAID disk was erased" "beside a Linux on LVM and RAID" "apply refused another disk" || { finish; exit 1; }
fi
if [ "$ENC" = yes ]; then need "install log: added a TPM key" "installed boots (TPM + PIN)" || { finish; exit 1; }; fi
finish
chmod -R a+rX "$OUT"
log "PASS"
