#!/bin/bash
# other-disk.sh FILE: a sparse 44 GiB disk that holds another system: an EFI partition with that system's loader
# and one ext4 partition with 16 files of random data. The `erase` and `window` tests put it beside the disk that
# is erased, and compare its sha256 afterwards.
set -euo pipefail
f=$1
rm -f "$f"; truncate -s 44G "$f"
sgdisk -n 1:2048:+100M -t 1:EF00 -c 1:"EFI System Partition" -n 2:0:0 -t 2:8300 -c 2:"other-system" "$f" > /dev/null
mkfs.fat --offset 2048 -F 32 -s 1 -n OTHER "$f" $((100 * 1024)) > /dev/null
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
head -c 1500000 /dev/urandom > "$d/loader"
mmd -i "$f@@1M" ::EFI ::EFI/other
mcopy -i "$f@@1M" "$d/loader" ::EFI/other/shimx64.efi
mkdir -p "$d/root/home"
for i in $(seq 16); do head -c 1048576 /dev/urandom > "$d/root/home/file-$i"; done
start=$(sgdisk -i 2 "$f" | awk '/First sector/ {print $3}'); size=$(sgdisk -i 2 "$f" | awk '/Partition size/ {print $3}')
mkfs.ext4 -q -F -E offset=$((start * 512)),lazy_itable_init=1,lazy_journal_init=1 -d "$d/root" "$f" "$((size / 2))k"
sgdisk -p "$f" | tail -3
