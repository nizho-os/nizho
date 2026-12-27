# shellcheck shell=bash
# Shared by kmod-prepare.sh, kmod-sign.sh, check-image.sh and ci/check-module-key.sh (sourced,
# never run by itself). There are two module keys, and a build uses exactly one of them:
#   release  keys/nizho-kmod.der       the key people enrol; only the environment nvidia-release
#                                      (main) holds its private half
#   test     keys/nizho-kmod-test.der  for test/** builds; its private half is in nvidia-candidate,
#                                      which builds from branches nobody has reviewed
# The two certificates have different names, so a build can tell which one it was given.
MODULE_CN_RELEASE="Nizho kernel module signing key"
MODULE_CN_TEST="Nizho TEST kernel module signing key"

# module_key_kind KIND: stop unless KIND is "release" or "test".
module_key_kind() {
    case "${1:-}" in
        release | test) ;;
        *) echo "module key: MODULE_KEY must be 'release' or 'test', not '${1:-}'" >&2; return 1 ;;
    esac
}

# module_cert_file KIND: the certificate's file name under keys/.
module_cert_file() {
    if [ "$1" = test ]; then echo nizho-kmod-test.der; else echo nizho-kmod.der; fi
}

# module_cert_subject CERT_DER: "CN=..." of a certificate, empty when it cannot be read.
module_cert_subject() {
    openssl x509 -inform DER -in "$1" -noout -subject -nameopt RFC2253 2>/dev/null | sed 's/^subject=//'
}

# module_public_key_hash: SHA-256 of a public key, from a certificate (cert FILE) or from a
# private key (key FILE, "-" for standard input). Empty when it cannot be read.
module_public_key_hash() {
    local der
    case "$1" in
        cert) der=$(openssl x509 -inform DER -in "$2" -noout -pubkey 2>/dev/null |
                    openssl pkey -pubin -outform DER 2>/dev/null | sha256sum) ;;
        key)  if [ "$2" = - ]; then
                  der=$(openssl pkey -pubout -outform DER 2>/dev/null | sha256sum)
              else
                  der=$(openssl pkey -in "$2" -pubout -outform DER 2>/dev/null | sha256sum)
              fi ;;
    esac
    # The hash of nothing means openssl could not read it.
    [ "${der%% *}" != e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 ] || return 1
    echo "${der%% *}"
}

# module_cert_is KIND CERT_DER: the certificate carries the name of this kind of key, and not
# the other one's.
module_cert_is() {
    local want=$MODULE_CN_RELEASE subject
    [ "$1" != test ] || want=$MODULE_CN_TEST
    subject=$(module_cert_subject "$2")
    if [ "$subject" != "CN=$want" ]; then
        echo "module key: a $1 build needs the certificate CN=$want, but $2 is '${subject:-not a certificate}'" >&2
        return 1
    fi
}
