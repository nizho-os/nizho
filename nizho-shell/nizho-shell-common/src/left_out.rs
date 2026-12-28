//! The parts of Nizho that this version comes without, because a step for them failed when its image was built.
//! The build writes the list (system/build/nizho-part, docs/LEFT-OUT-PARTS.md); the file is empty when nothing is missing.

/// What people read about the list, above it.
pub const WORDS: &str = "This version of Nizho was built without these parts, because a step for them failed. Updates still come. The parts can come back with a later update.";

#[derive(Debug, PartialEq, Eq)]
pub struct Part {
    pub id: String,
    pub name: String,
    /// What is there instead, in a sentence.
    pub instead: String,
}

/// None when a line is not as the build writes it.
fn parse(text: &str) -> Option<Vec<Part>> {
    text.lines()
        .map(|line| {
            let mut fields = line.split('\t').map(|field| field.replace('\'', "\u{2019}"));
            Some(Part { id: fields.next()?, name: fields.next()?, instead: fields.next()? })
        })
        .collect()
}

/// The missing parts, in the order the list has them. None when the list cannot be read: that is not the same as
/// nothing missing, and people are told so. NIZHO_LEFT_OUT names another list, for tests.
pub fn list() -> Option<Vec<Part>> {
    let file = std::env::var_os("NIZHO_LEFT_OUT").unwrap_or_else(|| "/usr/share/nizho/left-out.tsv".into());
    parse(&std::fs::read_to_string(file).ok()?)
}

/// Is this part known to be missing? Without a list the programs offer everything, as before.
pub fn is_out(id: &str) -> bool {
    list().is_some_and(|parts| parts.iter().any(|part| part.id == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_the_image_build_writes_is_read() {
        let parts = parse("wheel\tNizho's wheel\tRight-click a file.\terror: main.cpp:3\n");
        assert_eq!(parts, Some(vec![Part { id: "wheel".into(), name: "Nizho’s wheel".into(), instead: "Right-click a file.".into() }]));
        assert_eq!(parse(""), Some(vec![]));
    }

    #[test]
    fn a_list_that_cannot_be_read_is_not_an_empty_one() {
        assert_eq!(parse("wheel\tx\ty\tz\nhalf a line\n"), None);
    }
}
