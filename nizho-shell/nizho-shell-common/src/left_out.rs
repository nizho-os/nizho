//! The parts of Nizho that this version comes without, because they did not fit what Fedora ships in it. The image
//! build writes the list (system/build/nizho-part, docs/LEFT-OUT-PARTS.md); the file is empty when nothing is missing.

use std::path::PathBuf;

/// What people read about the list, above it.
pub const WORDS: &str = "These parts did not fit this version of Fedora or KDE. Nizho was built without them, so that updates still come. They return with a later update, once they fit again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub id: String,
    pub name: String,
    /// What is there instead, in a sentence.
    pub instead: String,
}

fn parse(text: &str) -> Vec<Part> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.split('\t').map(|field| field.replace('\'', "\u{2019}"));
            Some(Part { id: fields.next()?, name: fields.next()?, instead: fields.next()? })
        })
        .collect()
}

/// The missing parts, in the order the list has them. NIZHO_LEFT_OUT names another list, for tests.
pub fn list() -> Vec<Part> {
    let file = std::env::var_os("NIZHO_LEFT_OUT").map_or_else(|| PathBuf::from("/usr/share/nizho/left-out.tsv"), PathBuf::from);
    std::fs::read_to_string(file).map(|text| parse(&text)).unwrap_or_default()
}

pub fn is_out(id: &str) -> bool {
    list().iter().any(|part| part.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_the_image_build_writes_is_read() {
        let parts = parse("wheel\tNizho's wheel\tRight-click a file.\terror: main.cpp:3\nhalf a line\n");
        assert_eq!(parts, [Part { id: "wheel".into(), name: "Nizho’s wheel".into(), instead: "Right-click a file.".into() }]);
        assert!(parse("").is_empty());
    }

    /// Every part this and the other programs ask about is one the image build knows.
    #[test]
    fn the_names_asked_for_exist() {
        let root = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let known: Vec<String> = std::fs::read_to_string(root.join("system/build/parts.tsv")).unwrap()
            .lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').next().unwrap().to_string()).collect();
        let mut asked = 0;
        for file in ["nizho-settings/src/main.rs", "nizho-settings/src/dock.rs", "nizho-settings/src/desktop_page.rs", "nizho-settings/src/touchpad.rs", "nizho-hotkeys/src/main.rs", "nizho-oobe/src/main.rs"] {
            let text = std::fs::read_to_string(root.join("nizho-shell").join(file)).unwrap();
            for id in text.split("is_out(\"").skip(1).chain(text.split(" out(\"").skip(1)) {
                let id = id.split('"').next().unwrap();
                assert!(known.iter().any(|k| k == id), "{file}: {id}");
                asked += 1;
            }
        }
        assert_eq!(asked, 10);
    }
}
