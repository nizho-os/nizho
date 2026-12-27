//! The two ways to a phone, and the one this person chose last.
//!
//! The browser page works on every kind of phone and is the way unless the person chose the other one.
//! Quick Share is for Android phones and only on networks marked as home: this computer has to hear the
//! phone's answer, which its firewall lets in nowhere else.

use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Way {
    #[default]
    Browser,
    QuickShare,
}

/// Whether this window was built with the second way at all.
pub const OFFERED: bool = cfg!(feature = "quick-share");

impl Way {
    fn word(self) -> &'static str {
        match self {
            Way::Browser => "browser",
            Way::QuickShare => "quick-share",
        }
    }
}

/// `~/.config/nizho/phone-transfer`: one word.
fn file() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let config = set("XDG_CONFIG_HOME").or_else(|| Some(set("HOME")?.join(".config")))?;
    Some(config.join("nizho/phone-transfer"))
}

/// The way chosen last. No file, one that cannot be read and anything but the exact word: the browser page.
pub fn remembered() -> Way {
    if !OFFERED {
        return Way::Browser;
    }
    file().map_or(Way::Browser, |path| read(&path))
}

pub fn remember(way: Way) {
    if let Some(Err(why)) = file().map(|path| write(&path, way)) {
        // The choice still counts for this window.
        eprintln!("nizho-send: the chosen way could not be saved: {why}");
    }
}

fn read(path: &Path) -> Way {
    // A FIFO in its place must not hold the window up.
    let mut text = Vec::new();
    let read = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .and_then(|file| file.take(64).read_to_end(&mut text));
    match read {
        Ok(_) if text.trim_ascii() == Way::QuickShare.word().as_bytes() => Way::QuickShare,
        _ => Way::Browser,
    }
}

/// Written beside it and moved into its place, so that it is never half there.
fn write(path: &Path, way: Way) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = path.with_extension(format!("{}.new", std::process::id()));
    let done = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&new)
        .and_then(|mut file| writeln!(file, "{}", way.word()))
        .and_then(|()| std::fs::rename(&new, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let folder = std::env::temp_dir().join(format!("nizho-send-way-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Folder(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_choice_comes_back() {
        let folder = Folder::new("back");
        let path = folder.0.join("not/there/yet/phone-transfer");
        assert_eq!(read(&path), Way::Browser, "the first time");
        for way in [Way::QuickShare, Way::Browser, Way::QuickShare] {
            write(&path, way).unwrap();
            assert_eq!(read(&path), way);
        }
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "nothing left beside it");
    }

    #[test]
    fn a_damaged_file_is_the_browser_page() {
        let folder = Folder::new("damaged");
        let path = folder.0.join("phone-transfer");
        let long = format!("{}quick-share", " ".repeat(60));
        for text in ["", "\n", "quick", "quick-share now", "Quick-Share", "quick-share\0", "browser", "\u{feff}quick-share", "\n\nquick-share\nx", &long] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(read(&path), Way::Browser, "{text:?}");
        }
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(read(&path), Way::Browser);
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(read(&path), Way::Browser, "a folder");
        assert!(write(&path, Way::QuickShare).is_err());
        assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 1, "nothing left beside it");
        std::fs::remove_dir(&path).unwrap();
        let name = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a C string.
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert_eq!(read(&path), Way::Browser, "a FIFO, and no waiting");
    }
}
