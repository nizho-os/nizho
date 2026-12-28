//! One entry for each setting and place: what Nizho recommends, what is in use, and whether
//! somebody chose it. Read from the system at every check, never from a file, and published on
//! D-Bus as `Settings`, a list of text maps, so a field can be added without breaking a reader.
//! For now only DNS has entries, one for each network in use.

use std::collections::{BTreeMap, HashMap};

/// What the value in use is, seen from the person.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Is {
    /// The recommended value, and nobody chose another.
    Right,
    /// Another value that somebody chose, and it is in use.
    Changed,
    /// Somebody chose a value and it is not the one in use.
    Attention,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The control's name, as in `AsyncEnforcer::name`.
    pub id: &'static str,
    /// The place it is for: a network's UUID. Not published, like `label`: every account on this
    /// computer can read the property, and none needs to learn from it where the computer is.
    /// "dev" in `more` says which network card it is about.
    pub scope: String,
    /// The place's name for a person. Chosen outside nizhod, so already cleaned and cut.
    pub label: String,
    /// The recommended value.
    pub default: String,
    /// Read from the running system. Empty when it is not known.
    pub in_use: String,
    pub chosen: bool,
    pub state: Is,
    /// What only this setting has.
    pub more: BTreeMap<&'static str, String>,
}

impl Entry {
    pub fn map(&self) -> HashMap<String, String> {
        let state = match self.state { Is::Right => "right", Is::Changed => "changed", Is::Attention => "attention" };
        let mut out: HashMap<String, String> = [
            ("id", self.id), ("default", &self.default),
            ("in_use", &self.in_use), ("chosen", if self.chosen { "yes" } else { "no" }),
            // A choice for a network is read from that network's saved connection. Who wrote it
            // there, Settings or another program, cannot be told.
            ("origin", if self.chosen { "network" } else { "nizho" }), ("state", state),
        ].map(|(k, v)| (k.to_string(), v.to_string())).into();
        out.extend(self.more.iter().map(|(k, v)| (k.to_string(), v.clone())));
        out
    }
}
