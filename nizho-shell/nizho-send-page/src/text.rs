//! File names and types. Everything here may be given hostile text. The phone's page puts names
//! on screen as text, never as HTML.

const LONGEST: usize = 150;

/// Characters that change the direction of text or take no space, so a name could pose as another.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{feff}')
}

/// The name the phone sees and saves: no folder part, nothing hidden, no leading dot, at most 150
/// characters with the extension kept.
pub fn clean_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    let visible: String = last.chars().filter(|c| !hidden(*c)).collect();
    let trimmed = visible.trim_start_matches(['.', ' ']).trim_end();
    if trimmed.is_empty() {
        return "file".into();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= LONGEST {
        return trimmed.into();
    }
    let extension = match chars.iter().rposition(|c| *c == '.') {
        Some(dot) if chars.len() - dot <= 16 => &chars[dot..],
        _ => &chars[..0],
    };
    chars[..LONGEST - extension.len()].iter().chain(extension).collect()
}

/// A MIME type that is safe to put in a header.
pub fn clean_mime(mime: &str) -> String {
    let ok = |part: &str| {
        !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-+._".contains(&b))
    };
    match mime.split_once('/') {
        Some((a, b)) if ok(a) && ok(b) && mime.len() <= 100 => mime.into(),
        _ => "application/octet-stream".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_folders_and_hidden_characters() {
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name("..\\..\\boot.ini"), "boot.ini");
        assert_eq!(clean_name(".."), "file");
        assert_eq!(clean_name("a\r\nSet-Cookie: x\u{202e}gpj.exe"), "aSet-Cookie: xgpj.exe");
        assert_eq!(clean_name(".bashrc"), "bashrc");
        assert_eq!(clean_name("நிழல் 1.jpg"), "நிழல் 1.jpg");
    }

    #[test]
    fn long_names_keep_the_extension() {
        let long = clean_name(&format!("{}.tar.zst", "a".repeat(400)));
        assert_eq!(long.chars().count(), 150);
        assert!(long.ends_with(".zst"), "{long}");
        assert_eq!(clean_name(&"é".repeat(400)).chars().count(), 150);
    }

    #[test]
    fn a_type_cannot_carry_anything_else() {
        assert_eq!(clean_mime("text/plain\r\nX: 1"), "application/octet-stream");
        assert_eq!(clean_mime("image/svg+xml"), "image/svg+xml");
    }
}
