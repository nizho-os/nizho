//! URL-safe base64 (RFC 4648 section 5), without padding on the way out. On the way in padding is
//! allowed, as phones differ, but nothing else is: no spaces, no line breaks, no stray bits.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

pub fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = match *chunk {
            [a, b, c] => (a as u32) << 16 | (b as u32) << 8 | c as u32,
            [a, b] => (a as u32) << 16 | (b as u32) << 8,
            [a] => (a as u32) << 16,
            _ => 0,
        };
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn value(c: u8) -> Option<u32> {
    Some(match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'-' => 62,
        b'_' => 63,
        _ => return None,
    } as u32)
}

/// `None` for anything that is not base64, or that would decode to more than `most` bytes.
pub fn decode(text: &[u8], most: usize) -> Option<Vec<u8>> {
    let padding = text.iter().rev().take_while(|c| **c == b'=').count();
    let body = &text[..text.len() - padding];
    if padding > 2 || body.len() % 4 == 1 || (padding > 0 && !(body.len() + padding).is_multiple_of(4)) {
        return None;
    }
    if body.len() / 4 > most / 3 + 1 || body.len() * 3 / 4 > most {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    for chunk in body.chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= value(*c)? << (18 - 6 * i);
        }
        let bytes = chunk.len() - 1;
        // The bits that belong to no byte must be zero, so that one value has one spelling.
        if n & (0x00ff_ffff >> (8 * bytes)) != 0 {
            return None;
        }
        out.extend_from_slice(&n.to_be_bytes()[1..1 + bytes]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rfc_examples() {
        for (plain, coded) in [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("foob", "Zm9vYg"), ("fooba", "Zm9vYmE"), ("foobar", "Zm9vYmFy")] {
            assert_eq!(encode(plain.as_bytes()), coded);
            assert_eq!(decode(coded.as_bytes(), 100).as_deref(), Some(plain.as_bytes()));
        }
        assert_eq!(encode(&[0xfb, 0xff]), "-_8");
        assert_eq!(decode(b"-_8=", 10), Some(vec![0xfb, 0xff]));
        assert_eq!(decode(b"Zg==", 10), Some(b"f".to_vec()));
    }

    #[test]
    fn what_is_not_base64_is_refused() {
        for bad in ["Z", "Zg=", "Zg===", "Z g", "Zm9v\n", "Zm+v", "Zm/v", "Zh", "Zm9", "=Zg", "Zg=A", "Zm9vZ"] {
            assert_eq!(decode(bad.as_bytes(), 100), None, "{bad}");
        }
    }

    #[test]
    fn a_long_value_is_refused_before_it_is_decoded() {
        assert_eq!(decode(b"Zm9vYmFy", 5), None);
        assert_eq!(decode(b"Zm9vYmFy", 6).map(|v| v.len()), Some(6));
        assert_eq!(decode(&vec![b'A'; 1_000_000], 400), None);
    }
}
