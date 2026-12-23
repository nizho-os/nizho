//! The code a phone's camera reads to join: `WIFI:T:WPA;S:<name>;P:<password>;;`.
//!
//! This is the form Android and iOS read (from ZXing): `\`, `;`, `,`, `"` and `:` get a backslash
//! in front, and a value that could be read as hexadecimal is put in double quotes. The WPA3
//! specification's percent-encoding is not used, because Android does not decode it.

use crate::secret::Password;

fn field(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    for c in value.chars() {
        if matches!(c, '\\' | ';' | ',' | '"' | ':') { out.push('\\'); }
        out.push(c);
    }
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_hexdigit()) { format!("\"{out}\"") } else { out }
}

/// The text to draw as a QR code. It contains the password: show it, never log it.
pub fn join_code(name: &str, password: &Password) -> String {
    format!("WIFI:T:WPA;S:{};P:{};;", field(name), field(password.expose()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(name: &str, password: &str) -> String { join_code(name, &Password::parse(password).unwrap()) }

    #[test]
    fn generated_values_need_no_escaping() {
        assert_eq!(code("Nizho-4821", "abcd-efgh-jkmn"), "WIFI:T:WPA;S:Nizho-4821;P:abcd-efgh-jkmn;;");
    }

    #[test]
    fn the_five_special_characters_get_a_backslash() {
        assert_eq!(code(r#"Ram's; "Wi:Fi", \o/"#, r#"p;a:s,s"w\rd"#),
                   r#"WIFI:T:WPA;S:Ram's\; \"Wi\:Fi\"\, \\o/;P:p\;a\:s\,s\"w\\rd;;"#);
    }

    #[test]
    fn a_name_cannot_end_its_field_or_add_one() {
        let c = code("x;T:nopass;P:;", "password1");
        assert_eq!(c, r"WIFI:T:WPA;S:x\;T\:nopass\;P\:\;;P:password1;;");
        // Read back the way a phone does: split at ';' that has no backslash in front.
        let mut fields = vec![String::new()];
        let mut escaped = false;
        for ch in c["WIFI:".len()..].chars() {
            if escaped { fields.last_mut().unwrap().push(ch); escaped = false; }
            else if ch == '\\' { escaped = true; }
            else if ch == ';' { fields.push(String::new()); }
            else { fields.last_mut().unwrap().push(ch); }
        }
        assert_eq!(fields, ["T:WPA", "S:x;T:nopass;P:;", "P:password1", "", ""]);
    }

    #[test]
    fn hexadecimal_looking_values_are_quoted() {
        assert_eq!(code("cafe", "12345678"), r#"WIFI:T:WPA;S:"cafe";P:"12345678";;"#);
        assert_eq!(code("DEADBEEF", "deadbeef-1"), r#"WIFI:T:WPA;S:"DEADBEEF";P:deadbeef-1;;"#);
        assert_eq!(code("café", "abcdefgh"), "WIFI:T:WPA;S:café;P:abcdefgh;;");
    }

    #[test]
    fn other_characters_pass_unchanged() {
        assert_eq!(code("வீடு 🏠 %20", "100% sure!"), "WIFI:T:WPA;S:வீடு 🏠 %20;P:100% sure!;;");
    }
}
