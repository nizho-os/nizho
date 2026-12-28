# shellcheck shell=bash
# parts.sh: sourced by the scripts that look at a test disk's partitions, for disks with sectors of 512 or of 4096
# bytes. sgdisk takes every file to have 512-byte sectors, and sfdisk cannot be told in Ubuntu 24.04; fdisk can.

sector_size() { # FILE: 4096 when the partition table is at byte 4096, else 512
  if [ "$(dd if="$1" bs=8 skip=512 count=1 status=none | tr -d '\0')" = "EFI PART" ]; then echo 4096; else echo 512; fi
}
parts4k() { fdisk -b 4096 -l -o Device,Start,End,Sectors,Type-UUID,UUID,Name "$1"; }
table_json() { # FILE: the table as sfdisk --json gives it, as far as the scripts read it
  if [ "$(sector_size "$1")" = 512 ]; then sfdisk --json "$1"; return; fi
  gpt -p "$1" | python3 -I -c 'import json, sys
rows = [l.rstrip("\n").split(None, 6) for l in sys.stdin if l.startswith(" ") and l.split()[0].isdigit()]
print(json.dumps({"partitiontable": {"sectorsize": 4096, "partitions": [
    {"start": int(r[1]), "size": int(r[3]), "type": r[4], "uuid": r[5], "name": r[6] if len(r) > 6 else None} for r in rows]}}))'
}
# sgdisk -i N FILE, -p FILE or -d N FILE; for 4096-byte sectors with the lines of sgdisk's answer that the scripts read.
gpt() {
  local f=${!#}
  if [ "$(sector_size "$f")" = 512 ]; then sgdisk "$@"; return; fi
  case $1 in
    -p) parts4k "$f" | awk -v node="$f" 'index($0, node) == 1 { $0 = " " substr($0, length(node) + 1) } { print }' ;;
    -d) printf 'd\n%s\nw\n' "$2" | fdisk -b 4096 -w never -W never "$f" ;;
    -i) parts4k "$f" | awk -v node="$f$2" -v q="'" 'index($0, node " ") == 1 {
          $0 = substr($0, length(node) + 1); name = $0; for (i = 0; i < 5; i++) sub(/^ *[^ ]+/, "", name); sub(/^ /, "", name)
          print "Partition GUID code: " $4; print "Partition unique GUID: " $5; print "First sector: " $1; print "Last sector: " $2
          print "Partition size: " $3 " sectors"; print "Partition name: " q name q; found = 1 }
          END { exit !found }' ;;
    *) echo "gpt: $1 is not known for 4096-byte sectors" >&2; return 2 ;;
  esac
}
