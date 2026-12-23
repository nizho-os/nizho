//! The hotspot password and the random source.

use crate::Error;

/// Letters and digits that are not mistaken for each other (no i, l, o, 0, 1).
const ALPHABET: &[u8; 31] = b"abcdefghjkmnpqrstuvwxyz23456789";

/// Bytes from the kernel's random source (`getrandom`), which blocks only until it is seeded.
pub fn random_bytes(buf: &mut [u8]) -> Result<(), Error> {
    let mut done = 0;
    while done < buf.len() {
        // SAFETY: the pointer and length describe the unfilled rest of `buf`.
        let n = unsafe { libc::getrandom(buf[done..].as_mut_ptr().cast(), buf.len() - done, 0) };
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted { continue; }
            return Err(Error::Random);
        }
        done += n as usize;
    }
    Ok(())
}

/// `count` values below `below`, each equally likely (bytes that would favour low values are thrown away).
fn uniform(count: usize, below: u8) -> Result<Vec<u8>, Error> {
    let limit = 256 - (256 % below as u16);
    let mut out = Vec::with_capacity(count);
    while out.len() < count {
        let mut buf = [0u8; 32];
        random_bytes(&mut buf)?;
        out.extend(buf.iter().filter(|b| (**b as u16) < limit).map(|b| b % below).take(count - out.len()));
        buf.fill(0);
    }
    Ok(out)
}

/// A WPA2 password. It has no `Display`, and `Debug` prints no part of it, so it cannot slip into a
/// log line or an error text by formatting.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    /// `abcd-efgh-jkmn`: 12 of 31 characters, about 59 bits.
    pub fn generate() -> Result<Self, Error> {
        let picks = uniform(12, ALPHABET.len() as u8)?;
        let mut text = String::with_capacity(14);
        for (i, p) in picks.iter().enumerate() {
            if i > 0 && i % 4 == 0 { text.push('-'); }
            text.push(ALPHABET[*p as usize] as char);
        }
        Ok(Password(text))
    }

    /// A password somebody typed: 8 to 63 printable ASCII characters, as WPA2 asks.
    pub fn parse(text: &str) -> Option<Self> {
        let ok = (8..=63).contains(&text.len()) && text.bytes().all(|b| (0x20..=0x7e).contains(&b));
        ok.then(|| Password(text.to_string()))
    }

    /// The password itself. Only for NetworkManager, the join code and the settings file.
    pub fn expose(&self) -> &str { &self.0 }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str("Password(hidden)") }
}

/// `Nizho-` and four random digits. Never the login or computer name.
pub fn generate_name() -> Result<String, Error> {
    let digits = uniform(4, 10)?;
    Ok(format!("Nizho-{}", digits.iter().map(|d| (b'0' + d) as char).collect::<String>()))
}

/// A random (version 4) UUID for the NetworkManager profile.
pub fn uuid() -> Result<String, Error> {
    let mut b = [0u8; 16];
    random_bytes(&mut b)?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    Ok(format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn generated_password_has_the_shape_and_alphabet() {
        let mut seen = HashSet::new();
        let mut used = HashSet::new();
        for _ in 0..500 {
            let p = Password::generate().unwrap();
            let t = p.expose();
            assert_eq!(t.len(), 14);
            for (i, c) in t.bytes().enumerate() {
                if i == 4 || i == 9 { assert_eq!(c, b'-'); } else { assert!(ALPHABET.contains(&c)); used.insert(c); }
            }
            assert!(Password::parse(t).is_some(), "a generated password is a valid WPA2 password");
            assert!(seen.insert(t.to_string()), "500 passwords, none twice");
        }
        assert_eq!(used.len(), 31, "every character of the alphabet turns up");
        for c in b"ilo01" { assert!(!ALPHABET.contains(c)); }
    }

    #[test]
    fn password_is_never_printed() {
        let p = Password::parse("correct horse battery").unwrap();
        assert_eq!(format!("{p:?}"), "Password(hidden)");
        assert!(!format!("{:#?}", Some(&p)).contains("horse"));
    }

    #[test]
    fn typed_passwords() {
        for bad in ["", "short12", &"x".repeat(64), "tab\tinside1", "line\nbreak1", "ünicode-pass", "nul\0inside1"] {
            assert!(Password::parse(bad).is_none(), "{bad:?}");
        }
        for good in ["12345678", &"x".repeat(63), r#"a;b:c,d"e\f"#, "with space "] {
            assert!(Password::parse(good).is_some(), "{good:?}");
        }
    }

    #[test]
    fn names_and_uuids() {
        let mut names = HashSet::new();
        for _ in 0..200 {
            let n = generate_name().unwrap();
            assert!(n.len() == 10 && n.starts_with("Nizho-") && n[6..].bytes().all(|b| b.is_ascii_digit()), "{n}");
            names.insert(n);
        }
        assert!(names.len() > 100);
        let u = uuid().unwrap();
        assert_eq!(u.len(), 36);
        assert_eq!(&u[14..15], "4");
        assert!(matches!(&u[19..20], "8" | "9" | "a" | "b"));
        assert_ne!(u, uuid().unwrap());
    }

    #[test]
    fn uniform_stays_below_and_is_roughly_even() {
        let v = uniform(31_000, 31).unwrap();
        let mut counts = [0u32; 31];
        for x in &v { counts[*x as usize] += 1; }
        assert!(counts.iter().all(|c| (800..1200).contains(c)), "{counts:?}");
    }
}
