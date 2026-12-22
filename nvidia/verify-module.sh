# shellcheck shell=bash
# Shared by kmod-sign.sh and check-image.sh (sourced, never run by itself). Reads the signature
# the kernel's sign-file appends to a module and checks it against one certificate.
# Layout of a signed module: module, PKCS#7 signature, 12 bytes of struct module_signature
# (the last 4: signature length, big-endian), then the 28 bytes "~Module signature appended~\n".

module_is_signed() {
    [ "$(tail -c 28 "$1" | tr -d '\0')" = "~Module signature appended~" ]
}

# Length of the signature in a signed module.
module_sig_len() {
    local hex
    hex=$(tail -c 32 "$1" | head -c 4 | od -An -tx1 | tr -d ' \n')
    echo $((16#$hex))
}

# The only kernel modules the NVIDIA image adds. Anything else that comes out of the module build
# is refused, not signed (allowed_module_path).
NVIDIA_MODULES="nvidia nvidia-modeset nvidia-drm nvidia-uvm nvidia-peermem"

# allowed_module_path REL KVER: REL (a path below lib/modules/) is one of the five NVIDIA modules
# of this kernel, in extra/ or one folder below it.
allowed_module_path() {
    local rel=$1 kver=$2 rest name
    rest=${rel#"$kver/extra/"}
    [ "$rest" != "$rel" ] || return 1
    case "$rest" in */*/*) return 1 ;; esac
    rest=${rest##*/}
    for name in $NVIDIA_MODULES; do
        case "$rest" in "$name.ko" | "$name.ko.xz" | "$name.ko.zst") return 0 ;; esac
    done
    return 1
}

# Remove every appended signature, so that a module is signed exactly once.
strip_module_signatures() {
    local size
    while module_is_signed "$1"; do
        size=$(stat -c %s "$1")
        truncate -s $((size - 28 - 12 - $(module_sig_len "$1"))) "$1"
    done
}

# verify_module_signature MODULE CERT_DER: the signature must have been made by the private key
# of this certificate, over exactly these bytes. A matching signer name alone proves nothing.
verify_module_signature() {
    local module=$1 cert=$2 work len size data rc=0
    module_is_signed "$module" || return 1
    work=$(mktemp -d)
    len=$(module_sig_len "$module")
    size=$(stat -c %s "$module")
    data=$((size - 28 - 12 - len))
    head -c "$data" "$module" > "$work/data"
    tail -c +$((data + 1)) "$module" | head -c "$len" > "$work/sig"
    openssl x509 -inform DER -in "$cert" -out "$work/cert.pem" &&
        openssl cms -verify -binary -inform DER -in "$work/sig" -content "$work/data" \
            -certfile "$work/cert.pem" -nointern -noverify -out /dev/null 2>/dev/null || rc=1
    rm -rf "$work"
    return "$rc"
}

# check_module FILE CERT_DER KVER: FILE is a module as shipped (.ko, .ko.xz or .ko.zst). It must
# carry our signature, have the licence of NVIDIA's open module, and be built for KVER.
check_module() {
    local file=$1 cert=$2 kver=$3 work plain name licence want vermagic rc=0
    work=$(mktemp -d)
    name=${file##*/}
    name=${name%%.ko*}
    plain=$work/$name.ko
    case "$file" in
        *.ko.xz) xz -d -c "$file" > "$plain" || rc=1 ;;
        *.ko.zst) zstd -d -q -c "$file" > "$plain" || rc=1 ;;
        *) cp "$file" "$plain" ;;
    esac
    # nvidia-peermem is the one module of the open driver with a BSD/GPL licence line.
    want="Dual MIT/GPL"
    [ "$name" != nvidia-peermem ] || want="Dual BSD/GPL"
    licence=$(modinfo -F license "$plain") || rc=1
    vermagic=$(modinfo -F vermagic "$plain") || rc=1
    if [ "$rc" != 0 ]; then
        echo "nvidia: $file cannot be read as a kernel module" >&2
    elif ! verify_module_signature "$plain" "$cert"; then
        echo "nvidia: $file is not signed with the key of $cert" >&2; rc=1
    elif [ "$licence" != "$want" ]; then
        echo "nvidia: $file has licence '$licence', expected '$want'" >&2; rc=1
    elif [ "${vermagic%% *}" != "$kver" ]; then
        echo "nvidia: $file was built for '${vermagic%% *}', not for $kver" >&2; rc=1
    fi
    rm -rf "$work"
    return "$rc"
}
