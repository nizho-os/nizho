#!/bin/bash
# vm-switch-snapshot.sh: record what must not change when an ArkaOS computer is
# switched to Nizho and back. Run in the test VM as root, three times: before the
# switch, on Nizho, and after going back to ArkaOS. Then compare:
#
#   vm-switch-compare.py before.txt after.txt rollback.txt
#
# Output: one "key<TAB>value" line per fact. Values are sha256 for files and
# folders, and the normalized output (one line, the lines of output joined by single spaces) for
# commands. Password hashes are never printed, only their sha256. A command that
# is missing or fails gives the value "unavailable", so a missing tool shows up
# as the same value in all three runs instead of stopping the snapshot.
#
#   usage: vm-switch-snapshot.sh <user> [out-file]
# The full list of changed paths in the user's home goes to <out-file>.paths
# (path<TAB>sha256), when an out-file is given.
#
# VM only. It reads; it changes nothing. Test overrides (never needed in the VM):
# SNAPSHOT_HOME is the home folder to read when the user's own is not wanted.
set -u
user=${1:?usage: vm-switch-snapshot.sh <user> [out-file]}
out=${2:-}
home=${SNAPSHOT_HOME:-$(getent passwd "$user" | cut -d: -f6)}
[ -n "$home" ] || { echo "no home folder for $user" >&2; exit 2; }
[ "$home" = "${home#/}" ] && { echo "home must be an absolute path" >&2; exit 2; }
[ -d "$home" ] || [ -d "/var$home" ] || { echo "no home folder at $home" >&2; exit 2; }
[ -d "$home" ] || home=/var$home

emit() { printf '%s\t%s\n' "$1" "$2"; }
flat() { tr '\n\t' '  ' | sed -e 's/  */ /g' -e 's/^ //' -e 's/ $//'; }
# Sorted names: the entries of a folder, or the given files that exist.
names() {
    local item
    for item in "$@"; do
        if [ -d "$item" ]; then find "$item" -mindepth 1 -maxdepth 1 -printf '%f\n'
        elif [ -e "$item" ]; then printf '%s\n' "$item"; fi
    done | LC_ALL=C sort
}
sum_file() { if [ -e "$1" ]; then sha256sum "$1" | cut -d' ' -f1; else echo absent; fi; }
# Digest of every regular file below $1 (path relative to $1, sha256, mode), skipping "-path" patterns given after it.
sum_tree() {
    local dir=$1; shift
    [ -d "$dir" ] || { echo absent; return; }
    local args=() pat
    for pat in "$@"; do args+=(-not -path "$pat"); done
    (cd "$dir" && find . -type f "${args[@]}" -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum | sha256sum | cut -d' ' -f1)
}
cmd() {  # cmd KEY command... : the command's normalized output, or "unavailable"
    local key=$1; shift
    local text
    if text=$("$@" 2>&1); then emit "$key" "$(printf '%s' "$text" | flat)"; else emit "$key" "unavailable"; fi
}
as_user() {  # run a command as the user (runuser when root)
    if [ "$(id -u)" = 0 ] && command -v runuser >/dev/null 2>&1; then
        runuser -u "$user" -- env HOME="$home" "$@"
    else
        env HOME="$home" "$@"
    fi
}
label() {  # the SELinux label of a file (ls -Z is the readable form of it)
    # shellcheck disable=SC2012
    ls -Z "$1" 2>/dev/null | awk '{print $1}' | flat
}
id_drift() {  # kind:name:image-number:system-number for every account or group whose number differs from the image's list
    local kind file name num sys
    for kind in passwd group; do
        for file in "/usr/etc/$kind" "/usr/lib/$kind"; do
            [ -r "$file" ] || continue
            while IFS=: read -r name _ num _; do
                [ -n "$name" ] || continue
                sys=$(getent "$kind" "$name" | cut -d: -f3)
                if [ -n "$sys" ] && [ "$sys" != "$num" ]; then printf '%s:%s:%s:%s\n' "$kind" "$name" "$num" "$sys"; fi
            done < "$file"
        done
    done | LC_ALL=C sort -u
}
usr_owner_drift() {  # the /usr paths owned by a drifted image number
    local n
    for n in $(id_drift | cut -d: -f3 | LC_ALL=C sort -u); do
        find /usr -xdev \( -uid "$n" -o -gid "$n" \) 2>/dev/null
    done | LC_ALL=C sort -u
}
ucmd() { local key=$1; shift; local text; if text=$(as_user "$@" 2>&1); then emit "$key" "$(printf '%s' "$text" | flat)"; else emit "$key" "unavailable"; fi; }

snapshot() {
    # 1. System identity (K)
    emit identity.machine-id "$(sum_file /etc/machine-id)"
    emit identity.hostname "$(cat /etc/hostname 2>/dev/null || hostname 2>/dev/null || echo unavailable)"
    cmd identity.timezone timedatectl show -p Timezone --value
    cmd identity.localectl localectl status
    emit identity.vconsole "$(sum_file /etc/vconsole.conf)"
    emit identity.xkb "$(sum_file /etc/X11/xorg.conf.d/00-keyboard.conf)"
    emit identity.ssh-host-keys "$(cat /etc/ssh/ssh_host_*_key.pub 2>/dev/null | sha256sum | cut -d' ' -f1)"
    # 2. Accounts
    emit accounts.passwd "$(getent passwd "$user" | sha256sum | cut -d' ' -f1)"
    cmd accounts.id id "$user"
    emit accounts.shadow-line "$(grep "^$user:" /etc/shadow 2>/dev/null | sha256sum | cut -d' ' -f1)"
    emit accounts.gshadow-line "$(grep "^$user:" /etc/gshadow 2>/dev/null | sha256sum | cut -d' ' -f1)"
    emit accounts.subuid "$(grep "^$user:" /etc/subuid 2>/dev/null | flat)"
    emit accounts.subgid "$(grep "^$user:" /etc/subgid 2>/dev/null | flat)"
    emit setup.arkasetup-passwd "$(getent passwd arkasetup | cut -d: -f1,3,6,7 | flat)"
    emit setup.arkasetup-status "$(passwd -S arkasetup 2>/dev/null | cut -d' ' -f1-2 | flat)"
    emit setup.arkasetup-sudo "$(sudo -l -U arkasetup 2>&1 | grep -c NOPASSWD)"
    emit setup.nizhosetup-passwd "$(getent passwd nizhosetup | cut -d: -f1,3,6,7 | flat)"
    emit setup.sudoers-d "$(names /etc/sudoers.d | flat)"
    emit setup.sudoers-contents "$(sum_tree /etc/sudoers.d)"
    emit selinux.shadow "$(label /etc/shadow)"
    emit selinux.passwd "$(label /etc/passwd)"
    emit selinux.group "$(label /etc/group)"
    emit selinux.gshadow "$(label /etc/gshadow)"
    emit selinux.nizhod-toml "$(label /etc/nizhod/nizhod.toml)"
    cmd selinux.mode getenforce
    emit selinux.firewalld-conf "$(label /etc/firewalld/firewalld.conf)"
    emit selinux.sddm-kde-settings "$(label /etc/sddm.conf.d/kde_settings.conf)"
    emit accounts.id-drift "$(id_drift | flat)"
    emit accounts.usr-owner-drift "$(usr_owner_drift | flat)"
    emit identity.accountsservice "$(sum_tree /var/lib/AccountsService)"
    emit identity.fprint "$(sum_tree /var/lib/fprint)"
    emit identity.hosts "$(sum_file /etc/hosts)"
    emit identity.polkit-rules "$(sum_tree /etc/polkit-1/rules.d)"
    emit identity.libvirt "$(sum_tree /var/lib/libvirt)"
    emit setup.sddm-hide "$(cat /etc/sddm.conf.d/*.conf 2>/dev/null | grep -h '^HideUsers' | flat)"
    emit setup.sddm-theme "$(cat /etc/sddm.conf.d/*.conf 2>/dev/null | grep -h '^Current=' | flat)"
    emit setup.firstboot-stamps "$(names /var/lib/nizho-firstboot-done /var/lib/arkaos-firstboot-done | flat)"
    # 3. Disk and boot
    emit disk.crypttab "$(sum_file /etc/crypttab)"
    emit disk.fstab "$(sum_file /etc/fstab)"
    emit disk.luks-tokens "$(for d in $(lsblk -nrpo NAME,FSTYPE 2>/dev/null | awk '$2=="crypto_LUKS"{print $1}'); do cryptsetup luksDump "$d" 2>/dev/null | grep -E 'tpm2|Tokens|systemd-tpm2' | flat; done)"
    cmd disk.swap swapon --show=NAME,TYPE,SIZE --noheadings
    emit disk.zram "$(cat /sys/block/zram0/disksize 2>/dev/null || echo unavailable)"
    cmd disk.lsblk lsblk -no NAME,FSTYPE,UUID
    emit disk.cmdline "$(sed -e 's/BOOT_IMAGE=[^ ]*//' -e 's/ostree=[^ ]*//' /proc/cmdline | flat)"
    emit disk.kargs "$(cat /usr/lib/bootc/kargs.d/*.toml 2>/dev/null | flat)"
    cmd disk.pcr7 tpm2_pcrread sha256:7
    emit boot.entries "$(grep -h '^title' /boot/loader/entries/*.conf 2>/dev/null | flat)"
    emit boot.grub-custom "$(cat /boot/grub2/custom.cfg /boot/efi/EFI/*/custom.cfg 2>/dev/null | sha256sum | cut -d' ' -f1)"
    emit boot.grub-theme "$(sum_tree /boot/grub2/themes)"
    emit boot.efibootmgr "$(efibootmgr -v 2>/dev/null | grep -E '^(Boot[0-9A-F]{4}|BootOrder|BootCurrent)' | sed -e 's/\(\.efi\).*/\1/' | flat)"
    emit boot.esp "$(sum_tree /boot/efi)"
    cmd boot.sb-state mokutil --sb-state
    emit boot.mok-enrolled "$(mokutil --list-enrolled 2>/dev/null | sha256sum | cut -d' ' -f1)"
    # 4. Devices and networks
    emit net.bluetooth "$(sum_tree /var/lib/bluetooth)"
    local f
    for f in /etc/NetworkManager/system-connections/*; do
        [ -e "$f" ] && emit "net.connection.$(basename "$f")" "$(sum_file "$f")"
    done
    emit net.cups "$(sum_tree /etc/cups)"
    emit net.mac-policy "$(for f in /etc/NetworkManager/system-connections/*; do [ -e "$f" ] && grep -H 'cloned-mac-address' "$f"; done | flat)"
    emit net.nm-secret-key "$(sum_file /var/lib/NetworkManager/secret_key)"
    emit net.nm-conf-files "$(names /etc/NetworkManager/conf.d | flat)"
    emit net.nm-connectivity "$(sum_file /etc/NetworkManager/conf.d/90-arkaos-connectivity-check.conf)"
    cmd net.default-zone firewall-cmd --get-default-zone
    emit net.zone-open "$(for z in arkaos nizho; do firewall-cmd --permanent --zone=$z --list-services 2>/dev/null; firewall-cmd --permanent --zone=$z --list-ports 2>/dev/null; done | tr ' ' '\n' | grep -v -e '^$' -e dhcpv6-client | LC_ALL=C sort -u | flat)"
    local zs zp
    if zs=$(firewall-cmd --permanent --zone=nizho --list-services 2>/dev/null) && zp=$(firewall-cmd --permanent --zone=nizho --list-ports 2>/dev/null); then
        emit net.nizho-zone-open "$(printf '%s %s\n' "$zs" "$zp" | tr ' ' '\n' | grep -v -e '^$' -e dhcpv6-client | LC_ALL=C sort -u | flat)"
    else
        emit net.nizho-zone-open unavailable
    fi
    emit net.zone-mdns "$(for z in arkaos nizho; do firewall-cmd --permanent --zone=$z --list-services 2>/dev/null; done | tr ' ' '\n' | grep -c '^mdns$')"
    emit net.arkad-leftovers "$(names /etc/systemd/resolved.conf.d/99-arkad-dot.conf /etc/sysctl.d/99-arkad-ipv6-privacy.conf /etc/NetworkManager/conf.d/00-arkaos-mac-random.conf | flat)"
    # 5. User session (take this after logging out, so session files are not counted)
    local c="$home/.config" s="$home/.local/share"
    for f in kglobalshortcutsrc mimeapps.list powerdevilrc kwalletrc; do emit "session.$f" "$(sum_file "$c/$f")"; done
    emit session.kwin-nightcolor "$(sed -n '/^\[NightColor\]/,/^\[/p' "$c/kwinrc" 2>/dev/null | sha256sum | cut -d' ' -f1)"
    emit session.fcitx5 "$(sum_tree "$c/fcitx5")"
    emit session.fonts "$(sum_tree "$s/fonts")"
    emit session.kscreen "$(sum_tree "$s/kscreen")"
    emit session.wireplumber "$(sum_tree "$home/.local/state/wireplumber")"
    emit session.klipper "$(sum_tree "$s/klipper")"
    emit session.autostart "$(names "$c/autostart" | flat)"
    ucmd session.user-units systemctl --user list-unit-files --state=enabled --no-legend
    for f in kdeglobals plasma-org.kde.plasma.desktop-appletsrc plasmashellrc kscreenlockerrc; do emit "look.$f" "$(sum_file "$c/$f")"; done
    emit look.crystal-dock "$(sum_tree "$c/crystal-dock")"
    emit look.saved-copy "$(sum_tree "$s/nizho/from-arkaos/config")"
    # 6. Apps and developer tools
    emit apps.flatpak-overrides "$(sum_tree /var/lib/flatpak/overrides)"
    emit apps.flatpak-user-overrides "$(sum_tree "$s/flatpak/overrides")"
    cmd apps.flatpak-remotes flatpak remotes --columns=name,options
    cmd apps.flatpak-list flatpak list --app --columns=application,origin
    # These tools create their folders on first use, so ask them only when the folder is already there.
    if [ -d "$s/flatpak" ]; then
        ucmd apps.flatpak-user-remotes flatpak --user remotes --columns=name,options
        ucmd apps.flatpak-user-list flatpak --user list --app --columns=application,origin
    else
        emit apps.flatpak-user-remotes absent
        emit apps.flatpak-user-list absent
    fi
    emit apps.var-app "$(sum_tree "$home/.var/app" '*/cache/*' '*/.cache/*')"
    if [ -d "$s/containers" ]; then
        ucmd apps.podman-images podman images -q
        ucmd apps.toolbox-list toolbox list
    else
        emit apps.podman-images absent
        emit apps.toolbox-list absent
    fi
    ucmd apps.crontab crontab -l
    emit apps.firefox-arka "$(sum_tree "$s/arka-firefox")"
    emit apps.firefox-nizho "$(sum_tree "$s/nizho/firefox-profile")"
    # 7. Personal files (the strict check)
    local d
    for d in "$home"/*/; do
        [ -d "$d" ] && emit "files.$(basename "$d")" "$(sum_tree "$d")"
    done
    emit files.ssh "$(sum_tree "$home/.ssh")"
    emit files.gnupg "$(sum_tree "$home/.gnupg")"
    emit files.keyrings "$(sum_tree "$s/keyrings")"
    emit files.kwalletd "$(sum_tree "$s/kwalletd")"
    emit files.containers "$(sum_tree "$s/containers/storage")"
    # 8. Privacy and updates
    emit update.image "$(bootc status --json 2>/dev/null | python3 -c 'import json,sys; print(json.load(sys.stdin)["status"]["booted"]["image"]["image"]["image"])' 2>/dev/null || echo unavailable)"
    emit update.policy "$(python3 -c 'import json; d=json.load(open("/etc/containers/policy.json"))["transports"]["docker"]; print(sorted((k, v[0]["type"]) for k, v in d.items()))' 2>/dev/null || echo unavailable)"
    emit update.greenboot-required "$(names /usr/lib/greenboot/check/required.d | flat)"
    cmd update.grubenv grub2-editenv list
    local failed errs
    if failed=$(systemctl --failed --no-legend --plain 2>/dev/null); then emit update.failed-units "$(printf '%s\n' "$failed" | flat)"; else emit update.failed-units unavailable; fi
    if errs=$(journalctl -b -p err --no-pager -q 2>/dev/null); then emit update.journal-errors "$(printf '%s\n' "$errs" | grep -c .)"; else emit update.journal-errors unavailable; fi
    emit update.nizhod-enforcers "$(busctl --system tree org.nizho.nizhod 2>/dev/null | wc -l)"
    # The privacy daemon's own properties (not just that it is on the bus). Firewall may read "Needs attention" when a port was opened.
    emit update.nizhod-properties "$(for obj in $(busctl --system tree org.nizho.nizhod --list 2>/dev/null | grep '^/'); do
        for prop in MacRandomization DnsStatus HostnamePrivacy Ipv6Privacy Firewall BrowserSandbox; do
            printf '%s.%s=%s;' "$obj" "$prop" "$(busctl --system get-property org.nizho.nizhod "$obj" org.nizho.nizhod "$prop" 2>/dev/null | flat)"
        done; done)"
    # 9. Resources (recorded; not equal by design)
    emit resources.free "$(free -m | awk '/^Mem:/{print $3}')"
    emit resources.df "$(df -m --output=target,used /sysroot /var /boot 2>/dev/null | flat)"
    emit resources.ostree-repo "$(du -sm /ostree/repo 2>/dev/null | cut -f1)"
}

paths_list() {
    # Every regular file in the home folder with its sha256, except big caches.
    (cd "$home" && find . -type f -not -path './.cache/*' -not -path './.local/share/containers/*' -not -path './.var/app/*/cache/*' -print0 \
        | LC_ALL=C sort -z | xargs -0 -r sha256sum | awk '{h=$1; $1=""; sub(/^ /,""); printf "%s\t%s\n", $0, h}')
}

if [ -n "$out" ]; then
    snapshot | LC_ALL=C sort > "$out"
    paths_list > "$out.paths"
else
    snapshot | LC_ALL=C sort
fi
