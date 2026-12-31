pub mod dns;
mod endings;
pub mod hostname;
pub mod ipv6;
pub mod firewall;
pub mod mac;
pub mod sandbox;

use crate::error::NizhodError;
use crate::state::SharedState;

/// Writes a settings file so that it is there whole or as it was: after a power cut in the middle of a
/// plain write it can be empty, and an empty file of nizhod's also hides the image's one of the same name.
pub(crate) fn write_whole(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let name = path.file_name().ok_or(std::io::ErrorKind::InvalidInput)?.to_string_lossy();
    // Neither the resolver, NetworkManager nor sysctl reads a name that does not end in ".conf".
    let new = path.with_file_name(format!(".{name}.new"));
    let _ = std::fs::remove_file(&new);
    let written = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o644).open(&new)
        .and_then(|mut f| { f.write_all(text.as_bytes())?; f.sync_all() })
        .and_then(|()| std::fs::rename(&new, path));
    if written.is_err() { let _ = std::fs::remove_file(&new); }
    written
}

#[async_trait::async_trait]
pub trait AsyncEnforcer: Send + Sync {
    fn name(&self) -> &'static str;
    async fn enforce(&self) -> Result<(), NizhodError>;
    async fn update_state(&self, state: &SharedState);
    /// Undoes a choice the person made here, because they asked for it. Refused where there is none
    /// that is undone this way.
    async fn put_back(&self) -> Result<(), NizhodError> {
        Err(NizhodError::Enforce("nothing to put back".into()))
    }
    /// Makes a choice again that is missing after going back a version (record.rs), because the person
    /// asked for it. For a network's choice Settings asks NetworkManager.
    async fn use_again(&self) -> Result<(), NizhodError> {
        Err(NizhodError::Enforce("nothing to use again".into()))
    }
    /// Closes the ports this setting shows as open, because the person asked for it.
    async fn close_ports(&self) -> Result<(), NizhodError> {
        Err(NizhodError::Enforce("no ports here".into()))
    }
    /// Opens the ports whose switch is on where somebody closed them, because the person asked for it.
    async fn open_ports(&self) -> Result<(), NizhodError> {
        Err(NizhodError::Enforce("no ports here".into()))
    }
    /// Leaves these open ports, as published, open without asking again, because the person said so.
    async fn keep_open(&self, _ports: &[String]) -> Result<(), NizhodError> {
        Err(NizhodError::Enforce("no ports here".into()))
    }
    /// What the last check saw, as text that only changes when the situation does: a repair that did
    /// not help is held back while it stays the same. None when the check got no answer, or still
    /// sees something that enforce() puts right by itself, so somebody else undid it: then the repair
    /// is never held back.
    fn finding(&self) -> Option<String> { Some(String::new()) }
    /// Whether a good check proves everything enforce() sets. If not, enforce() also runs when
    /// nizhod starts and the check is good.
    fn check_covers_repair(&self) -> bool { false }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_settings_file_is_replaced_whole_and_a_failed_write_leaves_the_old_one() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = std::env::temp_dir().join(format!("nizhod-write-whole-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("99-x.conf");
        write_whole(&file, "one\n").unwrap();
        let before = std::fs::metadata(&file).unwrap().ino();
        // Left behind by a write that a power cut ended.
        std::fs::write(dir.join(".99-x.conf.new"), "ha").unwrap();
        write_whole(&file, "two\n").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "two\n");
        let now = std::fs::metadata(&file).unwrap();
        assert_ne!(now.ino(), before, "written beside it and put in its place, not written into");
        assert_eq!(now.permissions().mode() & 0o444, 0o444, "the resolver does not run as root");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing is left beside it");
        assert!(write_whole(&dir.join("gone/99-x.conf"), "x").is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Before nizhod's first check the image's own files decide. They say what nizhod would write.
    #[test]
    fn the_image_starts_with_what_nizhod_sets() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |p: &str| std::fs::read_to_string(here.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
        let cfg = crate::config::Config::default();
        assert_eq!(read("99-nizhod-dot.conf"), dns::DnsEnforcer::new(&cfg).conf_content(false));
        assert_eq!(read("00-nizho-ipv6-privacy.conf"), ipv6::SYSCTL_CONTENT);
        let image = read("../Containerfile");
        for line in ["COPY nizhod/99-nizhod-dot.conf /usr/lib/systemd/resolved.conf.d/99-nizhod-dot.conf",
                     "COPY nizhod/00-nizho-ipv6-privacy.conf /usr/lib/sysctl.d/00-nizho-ipv6-privacy.conf"] {
            assert!(image.lines().any(|l| l == line), "{line}");
        }
        // The same name in /etc replaces the one in /usr/lib; under another name both would count.
        assert_eq!(Path::new(dns::RESOLVED_CONF).file_name().unwrap(), "99-nizhod-dot.conf");
        let mac = mac::NM_CONF_CONTENT.replace('\n', "\\n");
        assert!(image.contains(&format!("printf '{mac}'")), "the MAC file in the image is another one");
    }
}
