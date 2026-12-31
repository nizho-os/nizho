//! The daily backup when its drive comes later than its time.
//!
//! The timer runs once a day. Without the drive nothing was saved then, and nothing was tried again that day.
//! So this starts the same unit as the timer three minutes after a drive was plugged in or opened (or a folder of the
//! network), after waking, after signing in and after unlocking. The unit opens the chosen drive itself when it is plugged
//! in and closed, and closes it at the end. The unit asks `nizho-backup due` first: without the drive, or when the backup
//! of that day is made, it ends there. That is not asked here, because this service may use only 64 MB with everything
//! it starts, and restic can need more. Three minutes, so that someone who only brings a file has it copied and the
//! drive ejected before anything starts.
//!
//! Nothing is polled: the kernel wakes this when the list of mounts changes, and UDisks2 tells of new drives. Battery and Meeting mode hold a
//! backup started here as they hold the timer's.
//!
//! Plasma says on the session bus that it is about to unmount a drive. A daily backup on that drive then ends,
//! because a drive in use cannot be ejected. That try can still be refused, the next one a few seconds later is not.
//! The backup is made the next time the drive is opened.

use std::collections::{BTreeSet, HashMap};
use std::os::fd::{AsRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::StreamExt;
use tokio::io::unix::AsyncFd;
use tokio::io::Interest;
use tokio::time::Instant;
use zbus::Connection;

use crate::screen::config_home;

pub const WAIT: Duration = Duration::from_secs(180);
const MOUNTS: &str = "/proc/self/mountinfo";
/// Folders of the network that `nizho-backup` takes as a place for a backup.
const NETWORK: [&str; 10] = ["nfs", "nfs4", "cifs", "smb3", "smbfs", "9p", "fuse.sshfs", "fuse.rclone", "davfs", "fuse.davfs2"];

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Mount {
    pub source: String,
    pub at: PathBuf,
}

/// The kernel writes a space, tab, line break and backslash in a name as three octal digits.
fn plain(word: &str) -> String {
    let (bytes, mut out, mut i) = (word.as_bytes(), Vec::new(), 0);
    while i < bytes.len() {
        let code = (bytes[i] == b'\\').then(|| word.get(i + 1..i + 4)).flatten().and_then(|o| u8::from_str_radix(o, 8).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 4 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The mounts a backup can be on: disks and folders of the network.
pub fn mounts(text: &str) -> BTreeSet<Mount> {
    text.lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let (at, mut right) = (left.split(' ').nth(4)?, right.split(' '));
            let (kind, source) = (right.next()?, right.next()?);
            (source.starts_with("/dev/") || NETWORK.contains(&kind)).then(|| Mount { source: plain(source), at: plain(at).into() })
        })
        .collect()
}

/// What `folder` is on.
pub fn holder<'a>(all: &'a BTreeSet<Mount>, folder: &Path) -> Option<&'a Mount> {
    all.iter().filter(|m| folder.starts_with(&m.at)).max_by_key(|m| m.at.as_os_str().len())
}

/// `_2F` is `/`: how Solid and UDisks write names in a bus path.
fn decoded(word: &str) -> String {
    let (bytes, mut out, mut i) = (word.as_bytes(), Vec::new(), 0);
    while i < bytes.len() {
        let code = (bytes[i] == b'_').then(|| word.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The disk that Solid's bus path names: "sdb1" for /org/kde/solid/Device__2Forg_2F...block_5Fdevices_2Fsdb1.
pub fn ejected(path: &str) -> Option<String> {
    let udi = decoded(path.strip_prefix("/org/kde/solid/Device_")?);
    Some(decoded(udi.strip_prefix("/org/freedesktop/UDisks2/block_devices/")?))
}

/// Whether the disk called `name` holds what is mounted from `source`: itself, or as the encrypted disk under it.
pub fn holds(name: &str, source: &str, sys: &Path) -> bool {
    let real = std::fs::canonicalize(source).unwrap_or_else(|_| source.into());
    let Some(own) = real.file_name().and_then(|n| n.to_str()) else { return false };
    own == name || sys.join(own).join("slaves").join(name).exists()
}

fn backup_folder() -> Option<PathBuf> {
    let text = std::fs::read(config_home().join("nizho/backup.json")).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&text).ok()?;
    v.get("repo")?.as_str().map(PathBuf::from)
}

async fn make_way() {
    let mut run = std::process::Command::new("nizho-backup");
    run.arg("make-way").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null());
    let done = tokio::task::spawn_blocking(move || run.status());
    let _ = tokio::time::timeout(Duration::from_secs(120), done).await;
}

async fn start(session: &Connection) {
    let sent = session
        .call_method(
            Some("org.freedesktop.systemd1"),
            "/org/freedesktop/systemd1",
            Some("org.freedesktop.systemd1.Manager"),
            "StartUnit",
            &("nizho-backup.service", "replace"),
        )
        .await;
    if let Err(e) = sent {
        tracing::warn!("could not start the daily backup: {e}");
    }
}

/// The unit opened a drive itself and still has it. That is not somebody who comes with a drive: a backup that fails would
/// start again and again.
fn opened_by_us() -> bool {
    std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| Path::new(&d).join("nizho-backup.opened").exists())
}

/// Whether UDisks2 tells of something that can be opened: a drive has more parts than that one.
fn can_be_opened(m: &zbus::Message) -> bool {
    type Parts = HashMap<String, HashMap<String, zbus::zvariant::OwnedValue>>;
    m.body().deserialize::<(zbus::zvariant::OwnedObjectPath, Parts)>().is_ok_and(|(_, parts)| parts.contains_key("org.freedesktop.UDisks2.Filesystem"))
}

/// The list of mounts, and a wait for its next change.
struct Watch(AsyncFd<std::fs::File>);

impl Watch {
    fn new() -> std::io::Result<Self> {
        let file = std::fs::File::open(MOUNTS)?;
        // A change is told as an "urgent" event; the file itself can always be read.
        // SAFETY: the file belongs to the AsyncFd from here on and keeps its number until it is dropped.
        Ok(Watch(unsafe { AsyncFd::register_with_interest(file, Interest::PRIORITY) }?))
    }

    fn fd(&self) -> RawFd {
        self.0.get_ref().as_raw_fd()
    }

    async fn changed(&self) -> std::io::Result<()> {
        let mut ready = self.0.ready(Interest::PRIORITY).await?;
        // The kernel takes the event back when it is asked for.
        let mut ask = libc::pollfd { fd: self.fd(), events: libc::POLLPRI, revents: 0 };
        unsafe { libc::poll(&mut ask, 1, 0) };
        ready.clear_ready();
        Ok(())
    }
}

fn now() -> BTreeSet<Mount> {
    mounts(&String::from_utf8_lossy(&std::fs::read(MOUNTS).unwrap_or_default()))
}

pub async fn run(session: Connection, system: Option<Connection>, wait: Duration) {
    let watch = match Watch::new() {
        Ok(w) => w,
        Err(e) => return tracing::warn!("cannot follow the drives: {e}"),
    };
    let mut woke = match &system {
        Some(s) => signals(s, None, "org.freedesktop.login1.Manager", "PrepareForSleep").await,
        None => None,
    };
    let mut plugged = match &system {
        Some(s) => signals(s, Some("org.freedesktop.UDisks2"), "org.freedesktop.DBus.ObjectManager", "InterfacesAdded").await,
        None => None,
    };
    let mut locks = signals(&session, None, "org.freedesktop.ScreenSaver", "ActiveChanged").await;
    let mut ejects = signals(&session, None, "org.kde.Solid.Device", "teardownRequested").await;
    let mut known = now();
    let mut due = Some(Instant::now() + wait); // signed in, perhaps with the drive already there
    loop {
        let ripe = async {
            match due {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            r = watch.changed() => {
                if let Err(e) = r {
                    return tracing::warn!("cannot follow the drives: {e}");
                }
                let current = now();
                if !current.is_subset(&known) && !opened_by_us() {
                    due = Some(Instant::now() + wait);
                }
                known = current;
            }
            Some(m) = next(&mut woke) => {
                if m.body().deserialize::<bool>().is_ok_and(|going| !going) {
                    due = Some(Instant::now() + wait);
                }
            }
            Some(m) = next(&mut plugged) => {
                if can_be_opened(&m) {
                    due = Some(Instant::now() + wait);
                }
            }
            Some(m) = next(&mut locks) => {
                // A drive is not opened behind a locked screen, so it may have waited for this.
                if m.body().deserialize::<bool>().is_ok_and(|locked| !locked) {
                    due.get_or_insert(Instant::now() + wait);
                }
            }
            Some(m) = next(&mut ejects) => {
                let name = m.header().path().and_then(|p| ejected(p.as_str()));
                let folder = backup_folder();
                let ours = name.zip(folder).is_some_and(|(n, f)| {
                    holder(&now(), &f).is_some_and(|on| holds(&n, &on.source, Path::new("/sys/class/block")))
                });
                if ours {
                    due = None; // it is about to go
                    make_way().await;
                }
            }
            _ = ripe => {
                due = None;
                if backup_folder().is_some() {
                    start(&session).await;
                }
            }
        }
    }
}

async fn signals(bus: &Connection, from: Option<&str>, interface: &str, member: &str) -> Option<zbus::MessageStream> {
    let mut rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).interface(interface).ok()?.member(member).ok()?;
    if let Some(name) = from {
        rule = rule.sender(name).ok()?;
    }
    let rule = rule.build();
    zbus::MessageStream::for_match_rule(rule, bus, None).await.map_err(|e| tracing::warn!("cannot follow {member}: {e}")).ok()
}

async fn next(from: &mut Option<zbus::MessageStream>) -> Option<zbus::Message> {
    match from {
        Some(s) => s.next().await?.ok(),
        None => std::future::pending().await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "\
22 1 0:20 / / ro,relatime shared:1 - overlay composefs ro\n\
30 22 253:0 /ostree/deploy /var rw,noatime shared:5 - xfs /dev/mapper/luks-1 rw\n\
31 22 0:25 / /run rw - tmpfs tmpfs rw\n\
90 31 8:17 / /run/media/anna/My\\040Drive rw,nosuid shared:9 - ext4 /dev/sdb1 rw\n\
91 31 0:60 / /mnt/nas rw - cifs //nas/backup rw\n\
92 31 0:61 / /tmp/.mount_App rw - fuse.App.AppImage App.AppImage ro\n";

    #[test]
    fn only_places_for_a_backup_count() {
        let all = mounts(LIST);
        let at: Vec<_> = all.iter().map(|m| (m.source.as_str(), m.at.to_str().unwrap())).collect();
        assert_eq!(at, [("//nas/backup", "/mnt/nas"), ("/dev/mapper/luks-1", "/var"), ("/dev/sdb1", "/run/media/anna/My Drive")]);
        assert!(mounts("nonsense\n1 2 - \n").is_empty());
    }

    #[test]
    fn the_drive_of_the_backup_is_known() {
        let all = mounts(LIST);
        assert_eq!(holder(&all, Path::new("/run/media/anna/My Drive/nizho-backup")).unwrap().source, "/dev/sdb1");
        assert_eq!(holder(&all, Path::new("/run/media/anna/My Drive 2/nizho-backup")), None, "another drive that is not there");
    }

    #[test]
    fn the_ejected_disk_is_read_from_the_words_of_solid() {
        let path = |n: &str| format!("/org/kde/solid/Device__2Forg_2Ffreedesktop_2FUDisks2_2Fblock_5Fdevices_2F{n}");
        assert_eq!(ejected(&path("sdb1")).as_deref(), Some("sdb1"));
        assert_eq!(ejected(&path("dm_5F2d0")).as_deref(), Some("dm-0"));
        assert_eq!(ejected("/org/kde/solid/Device__2Forg_2Fkde_2Ffstab_2Fnas"), None);
        assert_eq!(ejected("/elsewhere"), None);
    }

    #[test]
    fn an_encrypted_drive_is_the_disk_under_it() {
        let d = std::env::temp_dir().join(format!("nizho-backup-sys-{}", std::process::id()));
        std::fs::create_dir_all(d.join("dm-0/slaves/sdb1")).unwrap();
        assert!(holds("sdb1", "/dev/dm-0", &d) && holds("dm-0", "/dev/dm-0", &d) && holds("sdb1", "/dev/sdb1", &d));
        assert!(!holds("sdc1", "/dev/dm-0", &d) && !holds("sdc1", "/dev/sdb1", &d) && !holds("sdb", "//nas/backup", &d));
        std::fs::remove_dir_all(d).unwrap();
    }

    struct Systemd(std::sync::Arc<std::sync::atomic::AtomicUsize>);

    #[zbus::interface(name = "org.freedesktop.systemd1.Manager")]
    impl Systemd {
        fn start_unit(&self, name: &str, mode: &str) -> zbus::zvariant::OwnedObjectPath {
            assert_eq!((name, mode), ("nizho-backup.service", "replace"));
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            zbus::zvariant::ObjectPath::try_from("/job/1").unwrap().into()
        }
    }

    /// The whole of it with real mounts. Run it alone, never on a session in use:
    /// `unshare -Urm dbus-run-session -- TESTBINARY backup::tests::a_drive_that_comes_later --ignored`
    /// with HOME, XDG_CONFIG_HOME and XDG_RUNTIME_DIR in a folder of its own.
    #[tokio::test]
    #[ignore = "needs a bus and mounts of its own"]
    async fn a_drive_that_comes_later_starts_the_backup() {
        let sh = |line: &str| assert!(std::process::Command::new("sh").args(["-c", line]).status().unwrap().success(), "{line}");
        let d = std::env::temp_dir().join(format!("nizho-backup-loop-{}", std::process::id()));
        let at = d.to_str().unwrap().to_string();
        sh(&format!("mkdir -p {at}/bin {at}/drive {at}/stick $XDG_CONFIG_HOME/nizho; echo '{{\"repo\": \"{at}/drive/b\"}}' > $XDG_CONFIG_HOME/nizho/backup.json; \
            printf '#!/bin/sh\necho $1 >> {at}/asked\n' > {at}/bin/nizho-backup; chmod 755 {at}/bin/nizho-backup"));
        std::env::set_var("PATH", format!("{at}/bin:{}", std::env::var("PATH").unwrap()));
        let ways = || std::fs::read_to_string(d.join("asked")).unwrap_or_default().lines().filter(|l| *l == "make-way").count();
        let started = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let starts = || started.load(std::sync::atomic::Ordering::SeqCst);
        let _systemd = zbus::connection::Builder::session().unwrap().name("org.freedesktop.systemd1").unwrap()
            .serve_at("/org/freedesktop/systemd1", Systemd(started.clone())).unwrap().build().await.unwrap();
        let bus = Connection::session().await.unwrap();
        let rest = |n: u64| tokio::time::sleep(Duration::from_millis(n));
        // The bus of the test is the system's too: with UDisks2 on it, and another service that tells of new things.
        let (udisks, other) = (Connection::session().await.unwrap(), Connection::session().await.unwrap());
        udisks.request_name("org.freedesktop.UDisks2").await.unwrap();
        let plug = |from: Connection, part: &'static str| async move {
            let parts = HashMap::from([(format!("org.freedesktop.UDisks2.{part}"), HashMap::from([("Size", zbus::zvariant::Value::from(5u64))]))]);
            let new = zbus::zvariant::ObjectPath::try_from("/org/freedesktop/UDisks2/block_devices/sdz1").unwrap();
            from.emit_signal(None::<&str>, "/org/freedesktop/UDisks2", "org.freedesktop.DBus.ObjectManager", "InterfacesAdded", &(new, parts)).await.unwrap();
        };
        let lock = |to: Connection, locked: bool| async move {
            to.emit_signal(None::<&str>, "/ScreenSaver", "org.freedesktop.ScreenSaver", "ActiveChanged", &(locked,)).await.unwrap();
        };
        tokio::spawn(run(Connection::session().await.unwrap(), Some(Connection::session().await.unwrap()), Duration::from_millis(600)));
        rest(300).await;
        assert_eq!(starts(), 0, "not at once");
        rest(900).await;
        assert_eq!(starts(), 1, "signed in");
        rest(1500).await;
        assert_eq!(starts(), 1, "not again and again");

        sh(&format!("mount -t tmpfs /dev/sdz1 {at}/drive"));
        rest(300).await;
        assert_eq!(starts(), 1, "not at once");
        rest(900).await;
        assert_eq!(starts(), 2, "the drive came");

        sh(&format!("mount -t tmpfs App.AppImage {at}/stick"));
        rest(1200).await;
        assert_eq!(starts(), 2, "not a drive");

        let eject = |disk: &str| zbus::zvariant::ObjectPath::try_from(format!("/org/kde/solid/Device__2Forg_2Ffreedesktop_2FUDisks2_2Fblock_5Fdevices_2F{disk}")).unwrap().into_owned();
        for (disk, way) in [("sdy1", 0), ("sdz1", 1)] {
            bus.emit_signal(None::<&str>, eject(disk), "org.kde.Solid.Device", "teardownRequested", &()).await.unwrap();
            rest(400).await;
            assert_eq!(ways(), way, "{disk}");
        }

        // Whoever only brings a file: opened, and ejected within the time.
        sh(&format!("umount {at}/drive"));
        rest(100).await;
        sh(&format!("mount -t tmpfs /dev/sdz1 {at}/drive"));
        rest(200).await;
        bus.emit_signal(None::<&str>, eject("sdz1"), "org.kde.Solid.Device", "teardownRequested", &()).await.unwrap();
        rest(1200).await;
        assert_eq!(starts(), 2, "ejected before its time");

        plug(other.clone(), "Filesystem").await;
        plug(udisks.clone(), "Drive").await;
        rest(1200).await;
        assert_eq!(starts(), 2, "nothing that can be opened");
        plug(udisks.clone(), "Filesystem").await;
        rest(300).await;
        assert_eq!(starts(), 2, "not at once");
        rest(900).await;
        assert_eq!(starts(), 3, "plugged in, not open");

        lock(bus.clone(), true).await;
        rest(1200).await;
        assert_eq!(starts(), 3, "locked");
        lock(bus.clone(), false).await;
        rest(1200).await;
        assert_eq!(starts(), 4, "unlocked");

        // The unit opens the drive itself: a backup that fails would start again and again.
        sh(&format!("umount {at}/drive"));
        rest(100).await;
        sh(&format!("touch $XDG_RUNTIME_DIR/nizho-backup.opened; mount -t tmpfs /dev/sdz1 {at}/drive"));
        rest(1200).await;
        assert_eq!(starts(), 4, "opened by the backup");
        sh(&format!("umount {at}/drive; rm $XDG_RUNTIME_DIR/nizho-backup.opened"));
        rest(1200).await;
        assert_eq!(starts(), 4, "closed by the backup");
        sh(&format!("mount -t tmpfs /dev/sdz1 {at}/drive"));
        sh(&format!("umount {at}/stick {at}/drive; rm -rf {at}"));
    }
}
