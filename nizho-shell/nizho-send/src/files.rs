//! The file to send: opened once, read-only, and the words for it.

use std::fs::File;
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

/// Opened without blocking, so that a FIFO cannot hold the window up, and accepted only if it is a
/// regular file. A link the user clicked is followed.
pub fn open(path: &Path) -> io::Result<(File, u64)> {
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY).open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file"));
    }
    Ok((file, meta.len()))
}

/// The name as shown: no control or text-direction characters, so it cannot pose as another name.
pub fn shown_name(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
    name.chars()
        .filter(|c| !c.is_control() && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{061c}'))
        .collect()
}

fn unit(bytes: u64) -> (f64, &'static str) {
    const UNITS: [&str; 4] = ["KiB", "MiB", "GiB", "TiB"];
    if bytes < 1024 {
        return (1.0, "B");
    }
    let mut at = 0;
    let mut one = 1024.0;
    while bytes as f64 / one >= 1024.0 && at < UNITS.len() - 1 {
        one *= 1024.0;
        at += 1;
    }
    (one, UNITS[at])
}

fn number(bytes: u64, one: f64) -> String {
    if one == 1.0 || bytes == 0 {
        bytes.to_string()
    } else {
        format!("{:.1}", bytes as f64 / one)
    }
}

/// "617.9 KiB".
pub fn size_text(bytes: u64) -> String {
    let (one, name) = unit(bytes);
    format!("{} {name}", number(bytes, one))
}

/// "84.2 of 214.6 MiB": both in the unit of the whole.
pub fn of_text(done: u64, total: u64) -> String {
    let (one, name) = unit(total);
    format!("{} of {} {name}", number(done, one), number(total, one))
}

/// The row icon for a MIME type.
pub fn row_icon(mime: &str) -> &'static str {
    match mime {
        "application/pdf" => "file-pdf",
        "application/zip" => "file-zip",
        m if m.starts_with("image/") => "image",
        m if m.starts_with("video/") => "film-strip",
        _ => "files",
    }
}

/// The large icon shown when there is no preview.
pub fn type_icon(mime: &str) -> &'static str {
    match mime {
        "application/pdf" => "file-pdf-light",
        "application/zip" => "file-zip-light",
        "application/x-7z-compressed" | "application/vnd.rar" | "application/x-rar" | "application/x-tar"
        | "application/x-compressed-tar" | "application/x-xz-compressed-tar" | "application/x-iso9660-image"
        | "application/x-cd-image" => "file-archive-light",
        m if m.starts_with("video/") => "film-strip-light",
        m => row_icon(m),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_drawn() {
        assert_eq!(size_text(632_730), "617.9 KiB");
        assert_eq!(size_text(225_024_410), "214.6 MiB");
        assert_eq!(of_text(0, 632_730), "0 of 617.9 KiB");
        assert_eq!(of_text(88_290_099, 225_024_410), "84.2 of 214.6 MiB");
        assert_eq!(size_text(0), "0 B");
        assert_eq!(size_text(1023), "1023 B");
        assert_eq!(size_text(1024), "1.0 KiB");
    }

    #[test]
    fn a_name_cannot_turn_itself_round() {
        assert_eq!(shown_name(Path::new("/x/inv\u{202e}gpj.exe\n")), "invgpj.exe");
        assert_eq!(shown_name(Path::new("/x/படம்.jpg")), "படம்.jpg");
    }

    #[test]
    fn only_regular_files_open_and_a_fifo_does_not_block() {
        let dir = std::env::temp_dir().join(format!("nizho-send-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("fifo");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        // SAFETY: a valid path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        assert!(open(&fifo).is_err());
        assert!(open(&dir).is_err());
        let file = dir.join("f");
        std::fs::write(&file, b"abc").unwrap();
        assert_eq!(open(&file).unwrap().1, 3);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
