//! The hotspot's name, password and auto-off choice, kept in the user's own settings
//! (`~/.config/nizho/hotspot.conf`, readable by that user only). NetworkManager gets a profile
//! that lives only while the hotspot is on, so this file is the one place they are stored.

use crate::secret::{generate_name, Password};
use crate::Error;
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Turn the hotspot off after this long with no device joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoOff { Never, Minutes(u32) }

impl AutoOff {
    pub const CHOICES: [u32; 4] = [5, 10, 30, 60];
    pub const DEFAULT: AutoOff = AutoOff::Minutes(10);

    /// 0 is never; 5, 10, 30 and 60 are the only other choices.
    pub fn from_minutes(minutes: u32) -> Option<Self> {
        if minutes == 0 { Some(AutoOff::Never) }
        else if Self::CHOICES.contains(&minutes) { Some(AutoOff::Minutes(minutes)) }
        else { None }
    }
    pub fn minutes(self) -> u32 { match self { AutoOff::Never => 0, AutoOff::Minutes(m) => m } }
    pub fn limit(self) -> Option<std::time::Duration> {
        match self { AutoOff::Never => None, AutoOff::Minutes(m) => Some(std::time::Duration::from_secs(m as u64 * 60)) }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub name: String,
    pub password: Password,
    pub auto_off: AutoOff,
}

/// A network name NetworkManager and phones accept: 1 to 32 bytes, no control characters, and no
/// space at either end (phones show it, people cannot see it).
pub fn valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len()) && !name.chars().any(char::is_control) && name.trim() == name
}

pub fn default_path() -> Option<PathBuf> {
    let base = match std::env::var_os("XDG_CONFIG_HOME") {
        Some(x) if Path::new(&x).is_absolute() => PathBuf::from(x),
        _ => PathBuf::from(std::env::var_os("HOME").filter(|h| Path::new(h).is_absolute())?).join(".config"),
    };
    Some(base.join("nizho").join("hotspot.conf"))
}

impl Config {
    pub fn generate() -> Result<Self, Error> {
        Ok(Config { name: generate_name()?, password: Password::generate()?, auto_off: AutoOff::DEFAULT })
    }

    fn parse(text: &str) -> (Option<String>, Option<Password>, Option<AutoOff>) {
        let (mut name, mut password, mut auto_off) = (None, None, None);
        for line in text.split('\n') {
            if let Some(v) = line.strip_prefix("name=") { name = valid_name(v).then(|| v.to_string()); }
            else if let Some(v) = line.strip_prefix("password=") { password = Password::parse(v); }
            else if let Some(v) = line.strip_prefix("auto_off=") { auto_off = v.parse().ok().and_then(AutoOff::from_minutes); }
        }
        (name, password, auto_off)
    }

    /// The stored settings. A missing file, or a missing or unusable value in it, is replaced by a
    /// newly generated one and saved, so the name and password stay the same from then on.
    pub fn load_or_create(path: &Path) -> Result<Self, Error> {
        let mut text = String::new();
        let opened = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path);
        let found = match opened {
            Ok(f) => {
                let meta = f.metadata().map_err(|_| Error::Settings("read"))?;
                let regular = meta.is_file();
                // It holds the password: close it to other accounts if it was left open to them.
                if regular && meta.permissions().mode() & 0o077 != 0 {
                    let _ = f.set_permissions(std::fs::Permissions::from_mode(0o600));
                }
                if !regular || f.take(4096).read_to_string(&mut text).is_err() { return Err(Error::Settings("read")); }
                true
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
            Err(_) => return Err(Error::Settings("read")),
        };
        let (name, password, auto_off) = Self::parse(&text);
        let complete = found && name.is_some() && password.is_some() && auto_off.is_some();
        let config = Config {
            name: match name { Some(n) => n, None => generate_name()? },
            password: match password { Some(p) => p, None => Password::generate()? },
            auto_off: auto_off.unwrap_or(AutoOff::DEFAULT),
        };
        if !complete { config.save(path)?; }
        Ok(config)
    }

    /// Write the file in one step (a new file beside it, then a rename), readable by the user only.
    pub fn save(&self, path: &Path) -> Result<(), Error> {
        let failed = Error::Settings("saved");
        if !valid_name(&self.name) { return Err(failed); }
        let folder = path.parent().ok_or(failed.clone())?;
        std::fs::create_dir_all(folder).map_err(|_| failed.clone())?;
        // Left by a kill between writing and renaming; each holds a password.
        if let Ok(entries) = std::fs::read_dir(folder) {
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with(".hotspot.conf.") { let _ = std::fs::remove_file(e.path()); }
            }
        }
        let mut tag = [0u8; 8];
        crate::secret::random_bytes(&mut tag)?;
        let tmp = folder.join(format!(".hotspot.conf.{}", tag.iter().map(|b| format!("{b:02x}")).collect::<String>()));
        let text = format!("name={}\npassword={}\nauto_off={}\n", self.name, self.password.expose(), self.auto_off.minutes());
        let write = || -> std::io::Result<()> {
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600)
                .custom_flags(libc::O_NOFOLLOW).open(&tmp)?;
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            std::fs::rename(&tmp, path)
        };
        write().map_err(|_| { let _ = std::fs::remove_file(&tmp); failed })
    }

    pub fn join_code(&self) -> String { crate::code::join_code(&self.name, &self.password) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nizho-hotspot-config-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn first_use_generates_and_keeps() {
        let d = folder("first");
        let path = d.join("nizho/hotspot.conf");
        let a = Config::load_or_create(&path).unwrap();
        assert!(a.name.starts_with("Nizho-"));
        assert_eq!(a.auto_off, AutoOff::Minutes(10));
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let b = Config::load_or_create(&path).unwrap();
        assert_eq!(a, b, "the same name and password the second time");
        assert_eq!(std::fs::read_dir(path.parent().unwrap()).unwrap().count(), 1, "no temporary file left");
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn unusable_values_are_replaced_and_good_ones_kept() {
        let d = folder("bad");
        let path = d.join("hotspot.conf");
        std::fs::write(&path, "name=Cafe; \"x\"\npassword=short\nauto_off=7\nother=1\n").unwrap();
        let c = Config::load_or_create(&path).unwrap();
        assert_eq!(c.name, "Cafe; \"x\"");
        assert_eq!(c.password.expose().len(), 14);
        assert_eq!(c.auto_off, AutoOff::Minutes(10));
        assert_eq!(Config::load_or_create(&path).unwrap(), c);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_link_is_not_followed() {
        let d = folder("link");
        std::fs::write(d.join("elsewhere"), "name=Other\npassword=other-password\nauto_off=5\n").unwrap();
        std::os::unix::fs::symlink(d.join("elsewhere"), d.join("hotspot.conf")).unwrap();
        assert_eq!(Config::load_or_create(&d.join("hotspot.conf")), Err(Error::Settings("read")));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_file_open_to_others_is_closed_and_old_temporary_files_go() {
        let d = folder("perm");
        let path = d.join("hotspot.conf");
        std::fs::write(&path, "name=Nizho-4821\npassword=abcd-efgh-jkmn\nauto_off=10\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::write(d.join(".hotspot.conf.0011223344556677"), "password=left-behind\n").unwrap();
        let c = Config::load_or_create(&path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        c.save(&path).unwrap();
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn auto_off_choices() {
        for m in [0, 5, 10, 30, 60] { assert_eq!(AutoOff::from_minutes(m).unwrap().minutes(), m); }
        for m in [1, 6, 15, 61, u32::MAX] { assert!(AutoOff::from_minutes(m).is_none()); }
        assert_eq!(AutoOff::Never.limit(), None);
        assert_eq!(AutoOff::Minutes(30).limit(), Some(std::time::Duration::from_secs(1800)));
    }

    #[test]
    fn names() {
        for bad in ["", " lead", "trail ", "a\nb", "a\0b", &"x".repeat(33), "தமிழ்தமிழ்தமிழ்"] { assert!(!valid_name(bad), "{bad:?}"); }
        for good in ["a", "Nizho-4821", &"x".repeat(32), "வீடு", "a b"] { assert!(valid_name(good), "{good:?}"); }
    }

    #[test]
    fn errors_and_debug_never_show_the_password() {
        let c = Config { name: "N".into(), password: Password::parse("s3cret-s3cret").unwrap(), auto_off: AutoOff::Never };
        assert!(!format!("{c:?}").contains("s3cret"));
    }
}
