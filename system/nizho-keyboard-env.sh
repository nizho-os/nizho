# Nizho: read by the login scripts that start cage, for the installer and the first setup. cage types with the keyboard
# named in XKB_DEFAULT_LAYOUT and XKB_DEFAULT_VARIANT, and with a US one when they are missing.
# keyboards.tsv (system/nizho-keyboards) says which layout belongs to a console keymap.

# nizho_keyboard KEYMAP: type with this keyboard from now on. Fails, and changes nothing, for one not in the list.
nizho_keyboard() {
  local found
  found=$(awk -F '\t' -v k="$1" '$1 == k { print $2 " " $3; exit }' "${NIZHO_KEYBOARDS:-/usr/share/nizho/keyboards.tsv}" 2>/dev/null)
  [ -n "$found" ] || return 1
  export XKB_DEFAULT_LAYOUT="${found%% *}" XKB_DEFAULT_VARIANT="${found#* }" NIZHO_KEYBOARD="$1"
}

# nizho_keyboard_of_start [CMDLINE]: the keyboard this computer asked for the disk PIN with, chosen in the installer.
nizho_keyboard_of_start() {
  local line word found=
  read -r line < "${1:-/proc/cmdline}" || [ -n "$line" ] || return 1
  for word in $line; do
    case "$word" in vconsole.keymap=*) found=${word#*=} ;; esac
  done
  nizho_keyboard "$found"
}
