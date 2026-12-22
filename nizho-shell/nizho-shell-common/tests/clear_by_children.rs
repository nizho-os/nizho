//! Source check for every app in this workspace: a container may be emptied with
//! `while let Some(child) = x.first_child() { x.remove(&child) }` only when `x.remove` takes that
//! child, which holds for a plain ListBox, Box or FlowBox. A libadwaita group or page reports an
//! internal box as its first child and refuses to remove it (it logs a critical and returns), so
//! the loop never ends, the window stops answering and the loop writes that message without end.
//! That happened in the Bluetooth app.

use std::fs;
use std::path::{Path, PathBuf};

/// Containers whose own `remove` takes what `first_child` returns.
const SAFE: [&str; 3] = ["gtk4::ListBox", "gtk4::Box", "gtk4::FlowBox"];

fn is_ident(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Byte offsets where `name` stands as a whole word in `line`.
fn word_positions(line: &str, name: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(i) = line[from..].find(name) {
        let at = from + i;
        let before = line[..at].chars().next_back();
        let after = line[at + name.len()..].chars().next();
        if !before.is_some_and(|c| is_ident(c) || c == '.') && !after.is_some_and(is_ident) {
            found.push(at);
        }
        from = at + name.len();
    }
    found
}

/// A type path such as `gtk4::ListBox` at the start of `s`; a constructor after it
/// (`gtk4::ListBox::new()`, `gtk4::ListBox::builder()`) is dropped.
fn type_path(s: &str) -> Option<String> {
    let s = s.trim_start().trim_start_matches('&').trim_start();
    let end = s.find(|c: char| !(is_ident(c) || c == ':')).unwrap_or(s.len());
    let mut parts: Vec<&str> = s[..end].split("::").filter(|p| !p.is_empty()).collect();
    while parts.last().is_some_and(|l| l.starts_with(char::is_lowercase)) && parts.len() > 1 {
        parts.pop();
    }
    (parts.len() > 1 && parts.last()?.starts_with(char::is_uppercase)).then(|| parts.join("::"))
}

/// The elements of a `(a, b, c)` list at the start of `s`.
fn tuple(s: &str) -> Option<Vec<String>> {
    let s = s.trim_start().strip_prefix('(')?;
    let mut depth = 0;
    let mut parts = vec![String::new()];
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(parts.iter().map(|p| p.trim().to_string()).collect()),
            ')' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(String::new());
                continue;
            }
            _ => {}
        }
        parts.last_mut().unwrap().push(c);
    }
    None
}

/// What a `let` right-hand side says about the type: a constructor, or another name it clones.
fn from_value(value: &str, lines: &[&str], at: usize, depth: u8) -> Option<String> {
    let value = value.trim();
    if let Some(t) = type_path(value) {
        return Some(t);
    }
    let other = value.strip_suffix(';').unwrap_or(value).trim().strip_suffix(".clone()")?;
    other.chars().all(is_ident).then(|| type_of(other, lines, at, depth + 1)).flatten()
}

/// The declared type of `name`, read from the nearest declaration above line `at`, else anywhere
/// in the file (a struct field is declared apart from its use).
fn type_of(name: &str, lines: &[&str], at: usize, depth: u8) -> Option<String> {
    if depth > 4 {
        return None;
    }
    let order = (0..at).rev().chain(at..lines.len());
    for i in order {
        let line = lines[i];
        for pos in word_positions(line, name) {
            let rest = line[pos + name.len()..].trim_start();
            // `name: &gtk4::Box` in a signature or a struct.
            if let Some(t) = rest.strip_prefix(':').and_then(type_path) {
                return Some(t);
            }
            let head = line[..pos].trim_end();
            // `let name = ...`
            if head.ends_with("let") || head.ends_with("let mut") {
                if let Some(value) = rest.strip_prefix('=') {
                    if let Some(t) = from_value(value, lines, i, depth) {
                        return Some(t);
                    }
                }
            }
        }
        // `let (a, name, c) = (x.clone(), y.clone(), z.clone());`
        if let Some(p) = line.find("let (") {
            let names = tuple(&line[p + 4..]);
            let values = line[p..].find("= (").and_then(|q| tuple(&line[p + q + 2..]));
            if let (Some(names), Some(values)) = (names, values) {
                if let Some(k) = names.iter().position(|n| n == name) {
                    if let Some(t) = values.get(k).and_then(|v| from_value(v, lines, i, depth)) {
                        return Some(t);
                    }
                }
            }
        }
    }
    None
}

/// Every loop of the pattern in `src` whose container is not known to be safe: (line, container, type found).
fn unsafe_loops(src: &str) -> Vec<(usize, String, String)> {
    let lines: Vec<&str> = src.lines().collect();
    let mut bad = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(w) = line.find("while let Some(") else { continue };
        let Some(end) = line[w..].find(".first_child()") else { continue };
        let Some(eq) = line[w..w + end].rfind('=') else { continue };
        let receiver = line[w + eq + 1..w + end].trim();
        let name = receiver.rsplit('.').next().unwrap_or(receiver);
        let ty = type_of(name, &lines, i, 0).unwrap_or_else(|| "unknown".into());
        if !SAFE.contains(&ty.as_str()) {
            bad.push((i + 1, receiver.to_string(), ty));
        }
    }
    bad
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|n| n != "target") {
                rust_files(&path, out);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

#[test]
fn no_app_empties_a_libadwaita_container_by_its_children() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut files = Vec::new();
    for entry in fs::read_dir(workspace).unwrap().flatten() {
        let src = entry.path().join("src");
        if src.is_dir() {
            rust_files(&src, &mut files);
        }
    }
    assert!(files.len() > 20, "the workspace sources were not found");
    let mut loops = 0;
    let mut bad = Vec::new();
    for file in &files {
        let src = fs::read_to_string(file).unwrap();
        loops += src.lines().filter(|l| l.contains("while let Some(") && l.contains(".first_child()")).count();
        for (line, receiver, ty) in unsafe_loops(&src) {
            bad.push(format!("{}:{line}: `{receiver}` is {ty}", file.strip_prefix(workspace).unwrap().display()));
        }
    }
    // The check must be looking at real loops: the workspace had fifteen when this was written.
    assert!(loops >= 10, "only {loops} loops found; has the pattern this test reads changed?");
    assert!(
        bad.is_empty(),
        "these loops empty a container that is not a plain ListBox, Box or FlowBox; \
         put the rows in a gtk4::ListBox of their own and empty that:\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_loop_that_hung_the_bluetooth_window_is_caught() {
    let old = "fn populate(group: &adw::PreferencesGroup) {}\n\
               fn build() {\n    let paired_group = adw::PreferencesGroup::new();\n    let group_ref = paired_group.clone();\n    \
               let group2 = group_ref.clone();\n    while let Some(child) = group2.first_child() {\n        group2.remove(&child);\n    }\n}\n\
               fn refresh(group: &adw::PreferencesGroup) {\n    while let Some(child) = group.first_child() { group.remove(&child); }\n}\n";
    let bad = unsafe_loops(old);
    assert_eq!(bad.len(), 2, "{bad:?}");
    assert!(bad.iter().all(|(_, _, ty)| ty == "adw::PreferencesGroup"), "{bad:?}");
}

#[test]
fn plain_containers_pass_and_unknown_ones_do_not() {
    let ok = "struct Corner { row: gtk4::Box }\n\
              fn a(list: &gtk4::ListBox) { while let Some(c) = list.first_child() { list.remove(&c); } }\n\
              fn b() {\n    let flow = gtk4::FlowBox::builder().build();\n    let (f, n) = (flow.clone(), 1);\n    \
              while let Some(c) = f.first_child() { f.remove(&c); }\n}\n\
              fn c(c: &Corner) { while let Some(child) = c.row.first_child() { c.row.remove(&child); } }\n";
    assert!(unsafe_loops(ok).is_empty(), "{:?}", unsafe_loops(ok));
    let unknown = "fn a() { while let Some(c) = made_elsewhere().first_child() {} }\n\
                   fn b(page: &adw::PreferencesPage) { while let Some(c) = page.first_child() { page.remove(&c); } }\n";
    let bad = unsafe_loops(unknown);
    assert_eq!(bad.len(), 2, "{bad:?}");
    assert_eq!(bad[0].2, "unknown");
    assert_eq!(bad[1].2, "adw::PreferencesPage");
}
