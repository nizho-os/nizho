//! Whether this computer's chip (TPM 2.0) can open a disk with a PIN, tried out instead of guessed: a small encrypted
//! file in memory gets a key from the chip the way the real disk does, and the chip opens it again. No disk is read or
//! written, and the right PIN is used every time, because the chip counts wrong ones.

use crate::run::{self, log, Output};
use std::io::{Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;

/// What `auto` finds is /dev/tpmrm0; the tests name an emulated chip instead.
#[derive(Clone, Copy)]
pub struct Chip<'a> {
    pub systemd: &'a str,
    pub tcti: &'a str,
}
pub const REAL: Chip = Chip { systemd: "auto", tcti: "device:/dev/tpmrm0" };

const DIR: &str = "/run/nizho-install/chip-test";
/// Where systemd keeps the chip's own storage key, for every system on the computer.
const STORAGE_KEY: &str = "0x81000001";

const NO_CHIP: &str = "This computer shows no chip that can hold a PIN (TPM 2.0). It can be missing, or switched off in the BIOS settings.";
const OFF: &str = "This computer's chip (TPM) does not answer. It can be switched off in the BIOS settings.";
const OLD: &str = "This computer's chip is of an older kind (TPM 1.2), which can't hold a PIN for Nizho.";
const LOCKED: &str = "This computer's chip refuses every PIN now, after too many wrong tries. It counts them down while the computer is on, which can take hours.";
const FAILED: &str = "The test with this computer's chip did not work, so a PIN is not offered.";
const NOT_THE_DISK: &str = "It could not be shown that this computer's chip opens the new disk with the PIN, so the install was stopped. Start the install again and use a disk password.";

/// None when the computer shows a chip that can be tried. `root` is "/" on a real system.
fn missing(root: &Path) -> Option<&'static str> {
    let version = std::fs::read_to_string(root.join("sys/class/tpm/tpm0/tpm_version_major"));
    match version.as_deref().map(str::trim) {
        Ok("2") if root.join("dev/tpmrm0").exists() => None,
        Ok("1") => Some(OLD),
        Ok(_) => Some(OFF),
        // The firmware describes a chip, and the kernel has none.
        Err(_) if root.join("sys/firmware/acpi/tables/TPM2").exists() => Some(OFF),
        Err(_) => Some(NO_CHIP),
    }
}

/// Why the chip can't be used for a PIN, or None after it opened the test.
pub fn why_not(pin: Option<&str>) -> Option<&'static str> {
    missing(Path::new("/")).or_else(|| tried(REAL, Path::new(DIR), pin).err())
}

/// The folder in memory; it goes away with everything in it.
struct Folder<'a>(&'a Path);

impl Folder<'_> {
    fn new(at: &Path) -> std::io::Result<Folder<'_>> {
        let _ = std::fs::remove_dir_all(at);
        at.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        std::fs::DirBuilder::new().mode(0o700).create(at)?;
        Ok(Folder(at))
    }
    fn file(&self, name: &str) -> String {
        self.0.join(name).display().to_string()
    }
}

impl Drop for Folder<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(self.0);
    }
}

fn random(bytes: usize) -> std::io::Result<Vec<u8>> {
    let mut b = vec![0; bytes];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b)
}

fn private(path: &str) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(path)
}

/// The same options as for the disk that is installed to (apply.rs, `enroll`), so the test is of the same thing.
pub fn key_from_chip<'a>(unlock: &'a str, chip: &'a str, disk: &'a str) -> [&'a str; 5] {
    [unlock, chip, "--tpm2-pcrs=7", "--tpm2-with-pin=yes", disk]
}

fn tried(chip: Chip, dir: &Path, pin: Option<&str>) -> Result<(), &'static str> {
    let had_key = storage_key(chip);
    let result = in_folder(chip, dir, pin);
    // systemd makes that key when it is missing and leaves it in the chip. It is taken out only when it was surely not there.
    if had_key == Some(false) && storage_key(chip) == Some(true) {
        let gone = run::within("tpm2", &["evictcontrol", "-Q", "-T", chip.tcti, "-C", "o", "-c", STORAGE_KEY], &[]);
        log(if gone.is_ok_and(|o| o.ok) { "the chip is as it was before the test" } else { "the test left the storage key in the chip" });
    }
    result.map_err(|said| {
        log(&format!("the chip's test failed: {}", said.trim()));
        if refuses_pins(&said) { LOCKED } else { FAILED }
    })
}

fn refuses_pins(said: &str) -> bool {
    ["lock-out mode", "lockout mode", "No locks available"].iter().any(|w| said.contains(w))
}

/// Whether the chip has the key; None when it does not say.
fn storage_key(chip: Chip) -> Option<bool> {
    let o = run::within("tpm2", &["getcap", "-T", chip.tcti, "handles-persistent"], &[]).ok().filter(|o| o.ok)?;
    Some(o.stdout.contains(STORAGE_KEY))
}

fn in_folder(chip: Chip, dir: &Path, pin: Option<&str>) -> Result<(), String> {
    let text = |e: std::io::Error| e.to_string();
    let good = |o: Output| if o.ok { Ok(()) } else { Err(o.stderr) };
    let folder = Folder::new(dir).map_err(text)?;
    let (disk, key) = (folder.file("disk"), folder.file("key"));
    let own: String = random(8).map_err(text)?.iter().map(|b| char::from(b'0' + b % 10)).collect();
    let pin = pin.unwrap_or(&own);
    private(&key).and_then(|mut f| f.write_all(&random(32)?)).map_err(text)?;
    // Only what is written to it takes memory.
    private(&disk).and_then(|f| f.set_len(24 << 20)).map_err(text)?;
    let quick = ["luksFormat", "-q", "--type=luks2", "--pbkdf=pbkdf2", "--pbkdf-force-iterations=1000", "--key-file", &key, &disk];
    good(run::within("cryptsetup", &quick, &[])?)?;
    let (unlock, with) = (format!("--unlock-key-file={key}"), format!("--tpm2-device={}", chip.systemd));
    good(run::within("systemd-cryptenroll", &key_from_chip(&unlock, &with, &disk), &[("NEWPIN", pin)])?)?;
    opens(chip, &disk, pin)
}

/// Whether the chip opens this encrypted file with the PIN. systemd-cryptenroll has to open it before it can add
/// another key, which goes with the file. What it says is not logged: that key is in it.
fn opens(chip: Chip, file: &str, pin: &str) -> Result<(), String> {
    let with = format!("--unlock-tpm2-device={}", chip.systemd);
    // If the chip did not take the PIN, systemd would ask for another one and wait. A credentials folder that is no path
    // ends that at once.
    let env = [("PIN", pin), ("CREDENTIALS_DIRECTORY", "none")];
    let o = run::within("systemd-cryptenroll", &[&with, "--recovery-key", file], &env)?;
    if o.ok { Ok(()) } else { Err(o.stderr) }
}

/// Whether the chip opens the disk that was just written, with the person's PIN and the key that is on it: tried on a
/// copy of the disk's own header, in memory. Nothing is added to the disk.
pub fn opens_the_disk(root: &str, pin: &str) -> Result<(), String> {
    opens_the_disk_with(REAL, Path::new(DIR), root, pin)
}

fn opens_the_disk_with(chip: Chip, dir: &Path, root: &str, pin: &str) -> Result<(), String> {
    let look = || -> Result<(), String> {
        let folder = Folder::new(dir).map_err(|e| e.to_string())?;
        let copy = folder.file("header");
        let o = run::capture("cryptsetup", &["luksHeaderBackup", root, "--header-backup-file", &copy])?;
        if !o.ok {
            return Err(o.stderr);
        }
        let _ = std::fs::set_permissions(&copy, std::fs::Permissions::from_mode(0o600));
        opens(chip, &copy, pin)
    };
    look().map_err(|e| {
        log(&format!("the chip did not open the disk with the PIN: {}", e.trim()));
        NOT_THE_DISK.into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    #[test]
    fn a_chip_that_can_not_be_tried_is_named() {
        let root = std::env::temp_dir().join(format!("nizho-chip-{}", std::process::id()));
        let put = |f: &str, text: &str| {
            let f = root.join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, text).unwrap();
        };
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(missing(&root), Some(NO_CHIP));
        put("sys/firmware/acpi/tables/TPM2", "x");
        assert_eq!(missing(&root), Some(OFF));
        put("sys/class/tpm/tpm0/tpm_version_major", "2\n");
        assert_eq!(missing(&root), Some(OFF), "no device");
        put("dev/tpmrm0", "");
        assert_eq!(missing(&root), None);
        put("sys/class/tpm/tpm0/tpm_version_major", "1\n");
        assert_eq!(missing(&root), Some(OLD));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// An emulated chip in a folder of its own. Never as root: nothing here may reach this computer's chip.
    struct Emulated {
        dir: std::path::PathBuf,
        child: Child,
        systemd: String,
        tcti: String,
    }

    impl Emulated {
        fn new() -> Option<Emulated> {
            let there = |p: &str, a: &str| Command::new(p).arg(a).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
            if run::is_root() || !["swtpm", "systemd-cryptenroll", "cryptsetup"].iter().all(|p| there(p, "--version")) {
                eprintln!("NOT TESTED: this needs swtpm, systemd-cryptenroll and cryptsetup, and an account that is not root");
                return None;
            }
            // A socket's path has to be short.
            let dir = Path::new("/tmp").join(format!("nizho-swtpm-{}", std::process::id()));
            std::fs::create_dir_all(dir.join("state")).unwrap();
            let at = |f: &str| dir.join(f).display().to_string();
            let child = Command::new("swtpm")
                .args(["socket", "--tpm2", "--tpmstate", &format!("dir={}", at("state")), "--server", &format!("type=unixio,path={}", at("s"))])
                .args(["--ctrl", &format!("type=unixio,path={}", at("s.ctrl")), "--flags", "not-need-init,startup-clear"])
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                .spawn().unwrap();
            for _ in 0..500 {
                if dir.join("s").exists() { break }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let tcti = format!("swtpm:path={}", at("s"));
            Some(Emulated { systemd: tcti.clone(), tcti, child, dir })
        }
        fn chip(&self) -> Chip<'_> {
            Chip { systemd: &self.systemd, tcti: &self.tcti }
        }
    }

    impl Drop for Emulated {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_chip_opens_the_test_and_is_left_as_it_was() {
        let Some(e) = Emulated::new() else { return };
        let (chip, dir) = (e.chip(), e.dir.join("test"));
        for pin in [None, Some("481592"), Some("Vetri 42 \"$x\" ü")] {
            assert_eq!(tried(chip, &dir, pin), Ok(()), "{pin:?}");
            assert!(!dir.exists(), "the test is still in memory");
            if let Some(left) = storage_key(chip) {
                assert!(!left, "a key stays in the chip");
            } else {
                eprintln!("NOT TESTED: what stays in the chip needs tpm2-tools");
            }
        }

        // The disk itself: opened with its own key and the PIN, and not changed.
        let disk = e.dir.join("disk").display().to_string();
        let ok = |prog: &str, args: &[&str], env: &[(&str, &str)]| { let o = run::within(prog, args, env).unwrap(); assert!(o.ok, "{prog} {args:?}: {}", o.stderr); o.stdout };
        std::fs::File::create(&disk).unwrap().set_len(64 << 20).unwrap();
        let key = e.dir.join("key").display().to_string();
        private(&key).unwrap().write_all(b"one-time").unwrap();
        ok("cryptsetup", &["luksFormat", "-q", "--type=luks2", "--pbkdf=pbkdf2", "--pbkdf-force-iterations=1000", "--key-file", &key, &disk], &[]);
        assert_eq!(opens_the_disk_with(chip, &dir, &disk, "481592"), Err(NOT_THE_DISK.into()), "it has no key from the chip yet");
        ok("systemd-cryptenroll", &key_from_chip(&format!("--unlock-key-file={key}"), &format!("--tpm2-device={}", chip.systemd), &disk), &[("NEWPIN", "481592")]);
        let slots = ok("systemd-cryptenroll", &[&disk], &[]);
        assert_eq!(opens_the_disk_with(chip, &dir, &disk, "481592"), Ok(()));
        assert_eq!((ok("systemd-cryptenroll", &[&disk], &[]), dir.exists()), (slots, false));

        // Too many wrong PINs, tried by somebody else.
        for _ in 0..40 {
            if opens(chip, &disk, "000000").is_err_and(|e| refuses_pins(&e)) { break }
        }
        assert_eq!(tried(chip, &dir, None), Err(LOCKED));
        assert!(!dir.exists());
    }

    #[test]
    fn a_chip_that_does_not_answer_is_not_called_locked() {
        let dir = std::env::temp_dir().join(format!("nizho-chip-gone-{}", std::process::id()));
        let gone = Chip { systemd: "swtpm:path=/nonexistent/s", tcti: "swtpm:path=/nonexistent/s" };
        assert_eq!(tried(gone, &dir, None), Err(FAILED));
        assert!(!dir.exists());
    }
}
