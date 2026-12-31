//! The folders on Crest's Projects page. Crest's own list is the only one: one real path per line in
//! ~/.config/nizho-crest/projects, at most 12, read again each time Crest opens
//! (desktop/nizho-crest/data/projects.h). What is refused here is what Crest could not show.

use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};

const MOST: usize = 12;
const LONGEST: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Already,
    Full,
    NoProject,
    Network,
    /// It could not be read, or the list could not be written.
    Failed,
}

impl Refused {
    /// What is so, and what to do next.
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Refused::Already => ("This folder is already in the list.", ""),
            Refused::Full => ("Crest reads up to 12 folders.", "Take one out first."),
            Refused::NoProject => ("There is no Git project in this folder.", "Choose the project\u{2019}s own folder."),
            Refused::Network => ("Crest does not read network drives, vaults or some Windows disks.", ""),
            Refused::Failed => ("Couldn\u{2019}t add this folder.", "Try again."),
        }
    }
}

pub fn list_file() -> PathBuf {
    gtk4::glib::user_config_dir().join("nizho-crest/projects")
}

/// The path without "." , ".." and double slashes, as Crest writes it.
fn tidy(path: &Path) -> PathBuf {
    let mut out = PathBuf::from("/");
    for part in path.components() {
        match part {
            Component::Normal(p) => out.push(p),
            Component::ParentDir => { out.pop(); }
            _ => {}
        }
    }
    out
}

fn plain(path: &[u8]) -> bool {
    path.first() == Some(&b'/') && path.len() <= LONGEST && !path.iter().any(|b| *b < 0x20 || *b == 0x7f)
}

/// The list as Crest reads it. An error only when the file is there and cannot be read.
fn read(file: &Path) -> io::Result<Vec<PathBuf>> {
    let mut text = Vec::new();
    match std::fs::File::open(file) {
        Ok(f) => { f.take(64 << 10).read_to_end(&mut text)?; }
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut out: Vec<PathBuf> = Vec::new();
    for line in text.split(|b| *b == b'\n').filter(|l| plain(l)) {
        let path = tidy(Path::new(OsStr::from_bytes(line)));
        if !out.contains(&path) {
            out.push(path);
        }
        if out.len() == MOST {
            break;
        }
    }
    Ok(out)
}

pub fn folders(file: &Path) -> Vec<PathBuf> {
    read(file).unwrap_or_default()
}

/// Written beside it and put in its place, so that Crest never reads half a list.
fn save(file: &Path, folders: &[PathBuf]) -> io::Result<()> {
    let dir = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let new = dir.join(format!(".projects-{}", std::process::id()));
    let write = || -> io::Result<()> {
        let mut f = std::fs::File::create(&new)?;
        for path in folders {
            f.write_all(path.as_os_str().as_bytes())?;
            f.write_all(b"\n")?;
        }
        f.sync_all()?;
        std::fs::rename(&new, file)
    };
    write().inspect_err(|_| { let _ = std::fs::remove_file(&new); })
}

/// The places Crest does not read, from /proc/self/mountinfo: network drives and what a program provides (FUSE).
/// The same kinds as fileSystemRefused in desktop/nizho-crest/media.cpp; a later mount on a place hides the earlier one.
fn refused_mounts(mountinfo: &[u8]) -> Vec<PathBuf> {
    const NETWORK: [&str; 20] = ["nfs", "nfs4", "cifs", "smb3", "smbfs", "9p", "ceph", "afs", "ncpfs", "ncp", "coda", "davfs", "glusterfs",
        "lustre", "gfs2", "ocfs2", "beegfs", "pvfs2", "orangefs", "autofs"];
    let mut at: Vec<(PathBuf, bool)> = Vec::new();
    for line in mountinfo.split(|b| *b == b'\n') {
        let line = String::from_utf8_lossy(line).into_owned();
        let Some((place, kind)) = line.split_once(" - ") else { continue };
        let (Some(point), Some(kind)) = (place.split(' ').nth(4), kind.split(' ').next()) else { continue };
        let point = PathBuf::from(std::ffi::OsString::from_vec(unescape(point.as_bytes())));
        at.retain(|(p, _)| *p != point);
        at.push((point, kind.starts_with("fuse") || NETWORK.contains(&kind)));
    }
    at.into_iter().filter(|(_, no)| *no).map(|(p, _)| p).collect()
}

/// "\040" and the like.
fn unescape(text: &[u8]) -> Vec<u8> {
    let (mut out, mut i) = (Vec::with_capacity(text.len()), 0);
    while i < text.len() {
        let code = text.get(i + 1..i + 4).filter(|_| text[i] == b'\\')
            .and_then(|d| std::str::from_utf8(d).ok()).and_then(|d| u8::from_str_radix(d, 8).ok());
        out.push(code.unwrap_or(text[i]));
        i += if code.is_some() { 4 } else { 1 };
    }
    out
}

fn add_with(file: &Path, chosen: &Path, refused: &[PathBuf]) -> Result<(), Refused> {
    let on_network = |p: &Path| refused.iter().any(|m| p.starts_with(m));
    // Asked before the disk is: a server that is gone would keep us waiting.
    if on_network(&tidy(chosen)) {
        return Err(Refused::Network);
    }
    let folder = chosen.canonicalize().map_err(|_| Refused::Failed)?;
    if on_network(&folder) {
        return Err(Refused::Network);
    }
    if !folder.is_dir() || !plain(folder.as_os_str().as_bytes()) {
        return Err(Refused::Failed);
    }
    // A folder, or for a second working folder of one project a file; Crest does not follow a link.
    match std::fs::symlink_metadata(folder.join(".git")) {
        Ok(git) if git.is_file() || git.is_dir() && folder.join(".git/config").is_file() => {}
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(Refused::Failed),
        _ => return Err(Refused::NoProject),
    }
    let mut all = read(file).map_err(|_| Refused::Failed)?;
    if all.contains(&folder) {
        return Err(Refused::Already);
    }
    if all.len() >= MOST {
        return Err(Refused::Full);
    }
    all.push(folder);
    save(file, &all).map_err(|_| Refused::Failed)
}

pub fn add(file: &Path, chosen: &Path) -> Result<(), Refused> {
    let mounts = std::fs::read("/proc/self/mountinfo").map_err(|_| Refused::Failed)?;
    add_with(file, chosen, &refused_mounts(&mounts))
}

/// Takes the folder out of the list; the folder itself is not touched.
pub fn remove(file: &Path, folder: &Path) -> bool {
    let Ok(mut all) = read(file) else { return false };
    all.retain(|p| p != folder);
    save(file, &all).is_ok()
}

/// The folder's name, and where it is: "~/Projects/kolam" inside the home folder.
pub fn shown(folder: &Path, home: &Path) -> (String, String) {
    let real = home.canonicalize().unwrap_or_else(|_| home.to_path_buf());
    let inside = [home, &real].into_iter().filter(|h| *h != Path::new("/")).find_map(|h| folder.strip_prefix(h).ok());
    let place = match inside {
        Some(p) if p.as_os_str().is_empty() => "~".to_string(),
        Some(p) => format!("~/{}", p.display()),
        None => folder.display().to_string(),
    };
    let name = folder.file_name().map_or_else(|| "/".into(), |n| n.to_string_lossy());
    (crate::parts::clean(&name), crate::parts::clean(&place))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nizho-projects-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    }
    fn project(d: &Path, name: &str) -> PathBuf {
        std::fs::create_dir_all(d.join(name).join(".git")).unwrap();
        std::fs::write(d.join(name).join(".git/config"), "").unwrap();
        d.join(name)
    }

    #[test]
    fn a_folder_goes_into_crests_own_list_and_out_again() {
        let d = tmp("list");
        let file = d.join("config/projects");
        let (one, two) = (project(&d, "kolam"), project(&d, "two words"));
        assert_eq!(folders(&file), Vec::<PathBuf>::new());
        assert_eq!(add_with(&file, &one, &[]), Ok(()));
        assert_eq!(add_with(&file, &d.join("two words/../two words"), &[]), Ok(()));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), format!("{}\n{}\n", one.display(), two.display()), "one real path a line, as Crest reads it");
        assert_eq!(add_with(&file, &one, &[]), Err(Refused::Already));
        assert!(remove(&file, &one));
        assert_eq!(folders(&file), [two]);
        assert!(one.join(".git").is_dir(), "the folder itself stays");
        assert_eq!(std::fs::read_dir(d.join("config")).unwrap().count(), 1, "nothing is left beside the list");
    }

    #[test]
    fn what_crest_could_not_show_is_refused() {
        let d = tmp("refused");
        let file = d.join("projects");
        std::fs::create_dir_all(d.join("empty")).unwrap();
        assert_eq!(add_with(&file, &d.join("empty"), &[]), Err(Refused::NoProject));
        std::fs::create_dir_all(d.join("half/.git")).unwrap();
        assert_eq!(add_with(&file, &d.join("half"), &[]), Err(Refused::NoProject), "an empty .git is no project for Crest either");
        project(&d, "real");
        std::fs::create_dir_all(d.join("linked")).unwrap();
        std::os::unix::fs::symlink(d.join("real/.git"), d.join("linked/.git")).unwrap();
        assert_eq!(add_with(&file, &d.join("linked"), &[]), Err(Refused::NoProject));
        assert_eq!(add_with(&file, &d.join("gone"), &[]), Err(Refused::Failed));
        assert_eq!(add_with(&file, &project(&d, "line\nbreak"), &[]), Err(Refused::Failed));
        assert_eq!(add_with(&file, &d.join("real"), &[d.join("real")]), Err(Refused::Network));
        std::os::unix::fs::symlink(d.join("real"), d.join("way")).unwrap();
        assert_eq!(add_with(&file, &d.join("way"), &[d.join("real")]), Err(Refused::Network), "through a link too");
        assert!(!file.exists());
        for n in 0..MOST {
            assert_eq!(add_with(&file, &project(&d, &format!("p{n}")), &[]), Ok(()));
        }
        assert_eq!(add_with(&file, &project(&d, "p12"), &[]), Err(Refused::Full));
    }

    #[test]
    fn a_list_that_cannot_be_read_is_not_written_over() {
        let d = tmp("unread");
        std::fs::create_dir_all(d.join("projects")).unwrap();
        assert_eq!(add_with(&d.join("projects"), &project(&d, "one"), &[]), Err(Refused::Failed));
        assert!(!remove(&d.join("projects"), &d.join("one")));
    }

    #[test]
    fn network_drives_are_known_by_their_kind() {
        let text = b"1 0 8:1 / / rw - xfs /dev/a rw\n2 1 0:5 / /mnt/my\\040share rw - cifs //s/x rw\n3 1 0:6 / /auto rw - autofs a rw\n4 3 8:2 / /auto rw - ext4 /dev/b rw\n5 1 0:7 / /run/f rw - fuse.sshfs h rw\nbroken\n";
        assert_eq!(refused_mounts(text), [PathBuf::from("/mnt/my share"), PathBuf::from("/run/f")]);
        // A Windows disk opened by ntfs-3g and a vault are refused too, and they are not on a network.
        assert_eq!(refused_mounts(b"6 1 8:3 / /run/media/a/Windows rw - fuseblk /dev/sda3 rw\n"), [PathBuf::from("/run/media/a/Windows")]);
        let said = Refused::Network.words().0;
        assert!(["network", "vault", "Windows"].iter().all(|kind| said.contains(kind)), "{said}");
    }

    #[test]
    fn a_folder_is_named_from_the_home_folder() {
        let home = Path::new("/nowhere/anna");
        let two = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(shown(Path::new("/nowhere/anna/Projects/kolam"), home), two("kolam", "~/Projects/kolam"));
        assert_eq!(shown(home, home), two("anna", "~"));
        assert_eq!(shown(Path::new("/nowhere/annabel/x"), home), two("x", "/nowhere/annabel/x"));
    }
}
