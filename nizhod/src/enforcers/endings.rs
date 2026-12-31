//! Whether a domain is a public ending: one under which anybody can have a name of their own, such as `com` or
//! `co.in`. The list is Mozilla's Public Suffix List, as the package publicsuffix-list-dafsa installs it for libpsl
//! (curl and other programs use it too). Only its first part counts: the endings of registries. The second part has
//! companies that give away names, such as `blob.core.windows.net`, and a VPN of theirs may well claim those.

use std::path::Path;

pub(super) const LIST: &str = "/usr/share/publicsuffix/public_suffix_list.dafsa";
const HEAD: &[u8] = b".DAFSA@PSL_0   \n";
/// What the list says about an entry.
const EXCEPTION: u8 = 1;
const WILDCARD: u8 = 2;
const REGISTRY: u8 = 4;

/// The list. None when it is not there or in a form this does not know.
pub(super) fn list(file: &Path) -> Option<Vec<u8>> {
    std::fs::read(file).ok()?.strip_prefix(HEAD).map(<[u8]>::to_vec)
}

/// `domain` in lower case and without a dot at the end. True also when that cannot be told: without a list, or for
/// something that is no domain.
pub(super) fn is_public(list: Option<&[u8]>, domain: &str) -> bool {
    let Some(list) = list else { return true };
    if domain.split('.').any(|label| label.is_empty() || label.bytes().any(|b| b <= b' ')) { return true; }
    let own = entry(list, domain).unwrap_or(0);
    if own & EXCEPTION != 0 { return false; }
    let above = domain.split_once('.').and_then(|(_, rest)| entry(list, rest)).unwrap_or(0);
    own & REGISTRY != 0 || above & (REGISTRY | WILDCARD) == (REGISTRY | WILDCARD)
}

/// The value of `name` in the list, as lookup_string_in_fixed_set.c of libpsl finds it. From each place there are
/// some ways on, each to a run of bytes: all but the last byte of a run have the high bit clear, and a value is
/// 0x80 to 0x8f. A list that is cut or wrong gives None and nothing worse: every step goes forward and is checked.
fn entry(list: &[u8], name: &str) -> Option<u8> {
    let mut key = Vec::with_capacity(name.len() + 8);
    for c in name.chars() {
        let mut bytes = [0; 4];
        let bytes = c.encode_utf8(&mut bytes).as_bytes();
        if let [one] = bytes { key.push(*one); continue; }
        key.extend([0x1f, bytes[0] ^ 0x80]);
        key.extend(bytes[1..].iter().map(|b| b ^ 0xc0));
    }
    let (mut at, mut from, mut done) = (0, 0, 0);
    'ways: loop {
        let head = *list.get(at)?;
        let next = |i: usize| list.get(at + i).map(|b| *b as usize);
        let (step, size) = match head & 0x60 {
            0x60 => (((head & 0x1f) as usize) << 16 | next(1)? << 8 | next(2)?, 3),
            0x40 => (((head & 0x1f) as usize) << 8 | next(1)?, 2),
            _ => ((head & 0x3f) as usize, 1),
        };
        from += step;
        let (mut here, mut matched) = (from, done);
        loop {
            let byte = *list.get(here)?;
            match key.get(matched) {
                None if byte & 0xf0 == 0x80 => return Some(byte & 0x0f),
                Some(k) if byte == *k => (here, matched) = (here + 1, matched + 1),
                // The last byte of the run: the ways on from there follow it.
                Some(k) if byte == *k | 0x80 => {
                    (at, from, done) = (here + 1, here + 1, matched + 1);
                    continue 'ways;
                }
                // Two ways never start with the same byte.
                _ if matched > done => return None,
                _ => break,
            }
        }
        if head & 0x80 != 0 { return None; }
        at += size;
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// Made with libpsl's psl-make-dafsa from: com, in, co.in, jp, *.kawasaki.jp, !city.kawasaki.jp, arpa,
    /// in-addr.arpa, भारत, cn, 公司.cn as endings of registries, and github.io in the second part.
    pub const SHORT: &[u8] = b".DAFSA@PSL_0   \n\x08\x1c\x17\x0c\x03\x0a\x05\x8a\x9f\x02\x88eEl\x1feO\xf8\xa6`dm\x1f`d~\x1f`dp\x1f`d\xe4\xc0Mxn-\xad\x02\x88h2brj9\xe3\xbe55qx5d.\xe3\xb4kawasaki.jp\x86j\xf0\xa6i\xee\x02\xa1-addr.arp\xe1\x97github.io\x88\xe3\x03\x07\x82\xef\x02\x82\xed\x84.in\x84ity.kawasaki.jp\x85\x01";

    fn check(list: &[u8], public: &[&str], not: &[&str]) {
        for d in public { assert!(is_public(Some(list), d), "{d}"); }
        for d in not { assert!(!is_public(Some(list), d), "{d}"); }
    }

    #[test]
    fn an_ending_of_a_registry_is_told_from_a_companys_domain() {
        check(SHORT.strip_prefix(HEAD).unwrap(),
            &["com", "in", "co.in", "jp", "kawasaki.jp", "shop.kawasaki.jp", "arpa", "in-addr.arpa", "भारत", "xn--h2brj9c", "公司.cn", "xn--55qx5d.cn", "", ".", "corp..com", "a b.com"],
            &["corp.example", "acme.com", "mail.acme.com", "co.im", "acme.co.in", "city.kawasaki.jp", "a.shop.kawasaki.jp", "github.io", "10.in-addr.arpa", "acme.भारत", "nas", "comm", "co", "công-ty.com"]);
    }

    #[test]
    fn without_a_list_everything_counts_as_public() {
        for d in ["com", "corp.example"] { assert!(is_public(None, d)); }
        assert!(list(Path::new("/nonexistent")).is_none());
        // Cut at any place, or with any byte changed: no crash and no endless search.
        let good = SHORT.strip_prefix(HEAD).unwrap();
        for i in 0..good.len() {
            for d in ["co.in", "city.kawasaki.jp", "公司.cn", "corp.example"] {
                is_public(Some(&good[..i]), d);
                for b in [0x00, 0x1f, 0x3f, 0x60, 0x7f, 0x80, 0xff] {
                    let mut bad = good.to_vec();
                    bad[i] = b;
                    is_public(Some(&bad), d);
                }
            }
        }
    }

    /// The list of this computer, where it has one (the image does; the machine of the checks need not).
    #[test]
    fn the_installed_list_is_understood() {
        let Some(list) = list(Path::new(&std::env::var("NIZHO_TEST_ENDINGS").unwrap_or(LIST.into()))) else { return };
        check(&list, &["com", "org", "net", "in", "co.in", "org.in", "co.uk", "com.au", "de", "tokyo.jp", "gov.in", "in-addr.arpa", "ip6.arpa", "公司.cn", "xn--55qx5d.cn"],
            &["acme.com", "acme.co.in", "corp.acme.co.uk", "city.kawasaki.jp", "blob.core.windows.net", "10.in-addr.arpa", "ts.net", "acme.local"]);
    }
}
