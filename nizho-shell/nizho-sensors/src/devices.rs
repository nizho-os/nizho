//! Programs that open a camera or the recording side of a sound card themselves, without PipeWire.
//!
//! The kernel says when: inotify reports every open and close of a watched device file, and new files
//! in /dev and /dev/snd. While nothing opens one of them, this thread sleeps without a time limit.
//! Who it was is then looked up: a sound card names its user in /proc/asound, a camera's user is found
//! by its open files in /proc/<pid>/fd.
//!
//! PipeWire and WirePlumber open the same files for everybody else; who records through them is read
//! from PipeWire's own graph, so their opens are left out here.
//!
//! What this can not see or tell:
//!   * whether a program that has the device open also takes pictures or sound from it. The kernel does
//!     not tell this for cameras, so having it open is what counts. Only opens shorter than `GLANCE`
//!     (listing the cameras) are left out;
//!   * who it is, when the program belongs to another user or hides its open files. It is then shown
//!     without a name, or with the name the program gave itself;
//!   * a camera that such a program had open already when this started;
//!   * a device file of one's own making (needs root), a webcam driven past the kernel's camera driver
//!     over raw USB, and a kernel or root that lies.

use crate::{basename, clean, Kind, Trust, Use};
use std::collections::{BTreeSet, HashMap};
use std::ffi::{CString, OsString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// An open shorter than this is a look at what cameras there are, not a use: at 60 pictures a second
/// the first one takes longer.
const GLANCE: Duration = Duration::from_millis(15);
/// But not many of them: short opens in a row could be pieced together.
const GLANCES: Duration = Duration::from_millis(45);
const GLANCES_IN: Duration = Duration::from_secs(10);
/// The file shows up in the program's list a moment after the kernel reported the open.
const SOON: Duration = Duration::from_millis(3);
/// While a device is in use, look this often whether it is still the same program.
const AGAIN: Duration = Duration::from_secs(10);
/// The same while the program can not be found.
const AGAIN_UNNAMED: Duration = Duration::from_secs(1);

/// Where to look. Tests use folders of their own.
pub struct Places {
    pub dev: PathBuf,
    pub proc_: PathBuf,
    pub asound: PathBuf,
    pub udev: PathBuf,
    pub sys: PathBuf,
}

impl Default for Places {
    fn default() -> Self {
        Places { dev: "/dev".into(), proc_: "/proc".into(), asound: "/proc/asound".into(), udev: "/run/udev/data".into(), sys: "/sys".into() }
    }
}

/// The program a process runs, when that can be said: not for one in a view of the files of its own, where
/// any file can lie under any name.
pub fn program_of(proc_: &Path, pid: u32) -> Option<String> {
    let view = |who: &str| std::fs::read_link(proc_.join(who).join("ns/mnt")).ok();
    let theirs = view(&pid.to_string());
    if theirs.is_none() || theirs != view("self") { return None; }
    Some(std::fs::read_link(proc_.join(pid.to_string()).join("exe")).ok()?.to_string_lossy().into_owned())
}

/// Is this process PipeWire or WirePlumber as the session started it? The name alone does not count: any
/// program can be called pipewire, and PipeWire started by hand with its own settings can record a device by itself.
pub fn is_pipewire(proc_: &Path, pid: u32) -> bool {
    let dir = proc_.join(pid.to_string());
    let Ok(exe) = std::fs::read_link(dir.join("exe")) else { return false };
    let exe = exe.to_string_lossy();
    if !["/usr/bin/pipewire", "/usr/bin/wireplumber", "/usr/bin/pipewire-pulse"].contains(&exe.strip_suffix(" (deleted)").unwrap_or(&exe)) {
        return false;
    }
    let group = std::fs::read_to_string(dir.join("cgroup")).unwrap_or_default();
    ["/pipewire.service", "/wireplumber.service", "/pipewire-pulse.service"].iter().any(|s| group.trim_end().ends_with(s))
}

/// What the watcher tells: what has a device open now, and what has just begun (it may be over already).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct News {
    pub now: Vec<Use>,
    pub began: Vec<Use>,
}

struct Node {
    path: PathBuf,
    kind: Kind,
    /// Card and device number of a sound card.
    sound: Option<(u32, u32)>,
    /// Shown now.
    uses: BTreeSet<Use>,
    /// Opens nobody has been found for yet, by the earliest moment they can have happened.
    opens: Vec<Instant>,
    /// Programs found since the oldest of `opens`.
    names: BTreeSet<Use>,
    /// Files PipeWire had open at the last look.
    pipewire: usize,
    unnamed: bool,
    glances: Vec<(Instant, Duration)>,
    /// A close was reported since the last look.
    closed: bool,
    /// Looks to come soon after a close: the report comes a moment before the device is free.
    settle: u8,
    /// When to look again without being woken.
    due: Option<Instant>,
}

/// One look at a device.
#[derive(Default, Clone)]
struct Seen {
    pipewire: usize,
    others: BTreeSet<Use>,
    /// Somebody else has it open whom nobody could find. `None`: that can not be told.
    more: Option<bool>,
}

pub struct Watcher<P: Fn(u32) -> bool> {
    places: Places,
    is_pipewire: P,
    fd: OwnedFd,
    nodes: HashMap<i32, Node>,
    folders: HashMap<i32, PathBuf>,
    /// Per camera driver: how many more opens it counts than were ever explained.
    beyond: HashMap<PathBuf, i64>,
    told: BTreeSet<Use>,
    started: bool,
    /// How often it woke up (for measuring).
    pub wakeups: u64,
}

enum What {
    Camera,
    Sound(u32, u32),
}

fn device(name: &str) -> Option<What> {
    if let Some(n) = name.strip_prefix("video") {
        return n.parse::<u32>().ok().map(|_| What::Camera);
    }
    let (card, dev) = name.strip_prefix("pcmC")?.strip_suffix('c')?.split_once('D')?;
    Some(What::Sound(card.parse().ok()?, dev.parse().ok()?))
}

/// How long this thread has waited for a processor so far.
fn waited() -> Option<Duration> {
    std::fs::read_to_string("/proc/thread-self/schedstat").ok()?.split(' ').nth(1)?.parse().ok().map(Duration::from_nanos)
}

fn unnamed(kind: Kind) -> Use {
    Use { kind, name: String::new(), trust: Trust::Reported, claimed: String::new(), pid: None, path: None, app_id: None }
}

impl<P: Fn(u32) -> bool> Watcher<P> {
    pub fn new(places: Places, is_pipewire: P) -> io::Result<Self> {
        let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let mut w = Watcher { places, is_pipewire, fd, nodes: HashMap::new(), folders: HashMap::new(), beyond: HashMap::new(), told: BTreeSet::new(), started: false, wakeups: 0 };
        let dev = w.places.dev.clone();
        w.folder(&dev)?;
        Ok(w)
    }

    fn add(&self, path: &Path, mask: u32) -> io::Result<i32> {
        let name = CString::new(path.as_os_str().as_bytes())?;
        match unsafe { libc::inotify_add_watch(self.fd.as_raw_fd(), name.as_ptr(), mask) } {
            -1 => Err(io::Error::last_os_error()),
            wd => Ok(wd),
        }
    }

    /// Watch a folder for new files and changed rights, and the devices in it.
    fn folder(&mut self, path: &Path) -> io::Result<()> {
        let wd = self.add(path, libc::IN_CREATE | libc::IN_MOVED_TO | libc::IN_ATTRIB | libc::IN_ONLYDIR)?;
        self.folders.insert(wd, path.into());
        for e in std::fs::read_dir(path)?.flatten() {
            self.file(path, &e.file_name());
        }
        Ok(())
    }

    /// A file that is there: watched if it is a camera, a recording device or the folder of the sound cards.
    fn file(&mut self, folder: &Path, name: &OsString) {
        let path = folder.join(name);
        let Some(name) = name.to_str() else { return };
        if folder == self.places.dev && name == "snd" {
            if !self.folders.values().any(|f| *f == path) {
                let _ = self.folder(&path);
            }
            return;
        }
        let Some(what) = device(name) else { return };
        // Fails while the file is not (yet) open to this user; its change of rights is reported.
        let Ok(wd) = self.add(&path, libc::IN_OPEN | libc::IN_CLOSE) else { return };
        let (kind, sound) = match what {
            What::Camera => (Kind::Camera, None),
            What::Sound(c, d) => (Kind::Microphone, Some((c, d))),
        };
        self.nodes.entry(wd).or_insert_with(|| Node {
            path, kind, sound, uses: BTreeSet::new(), opens: Vec::new(), names: BTreeSet::new(), pipewire: 0, unnamed: false, glances: Vec::new(), closed: false, settle: 0,
            // Somebody may have it open already.
            due: Some(Instant::now()),
        });
    }

    /// Sleep until there is something to tell.
    pub fn next(&mut self) -> io::Result<News> {
        loop {
            if let Some(news) = self.step(None)? {
                return Ok(news);
            }
        }
    }

    /// Sleep once, at most for `limit`, and take in what happened.
    pub fn step(&mut self, limit: Option<Duration>) -> io::Result<Option<News>> {
        let (asleep, before) = (Instant::now(), waited());
        let due = self.nodes.values().filter_map(|n| n.due).min().map(|d| d.saturating_duration_since(asleep));
        let wait = match (due, limit) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let mut p = libc::pollfd { fd: self.fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
        let ms = wait.map_or(-1, |w| w.as_micros().div_ceil(1000).min(i32::MAX as u128) as i32);
        if unsafe { libc::poll(&mut p, 1, ms) } < 0 {
            let e = io::Error::last_os_error();
            return if e.kind() == io::ErrorKind::Interrupted { Ok(None) } else { Err(e) };
        }
        self.wakeups += 1;
        // The opens in the queue happened at `earliest` or later: not before this thread fell asleep, and not
        // longer ago than it then had to wait for a processor. On a busy computer that can be long, and an
        // open must not look shorter than it was.
        let woke = Instant::now();
        let late = before.zip(waited()).map(|(a, b)| b.saturating_sub(a) + Duration::from_millis(1));
        let earliest = late.and_then(|l| woke.checked_sub(l)).map_or(asleep, |t| t.max(asleep));
        let touched = self.read(earliest)?;
        Ok(self.look(touched))
    }

    /// Take the kernel's reports out of the queue. Returns the devices to look at.
    fn read(&mut self, earliest: Instant) -> io::Result<BTreeSet<i32>> {
        let mut touched = BTreeSet::new();
        let mut buf = [0u64; 1024];
        loop {
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), std::mem::size_of_val(&buf)) };
            if n < 0 {
                let e = io::Error::last_os_error();
                match e.kind() {
                    io::ErrorKind::WouldBlock => return Ok(touched),
                    io::ErrorKind::Interrupted => continue,
                    _ => return Err(e),
                }
            }
            let now = Instant::now();
            let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), n as usize) };
            let word = |at: usize| u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap());
            let mut at = 0;
            while at + 16 <= bytes.len() {
                let (wd, mask, len) = (word(at) as i32, word(at + 4), word(at + 12) as usize);
                let name: Vec<u8> = bytes[at + 16..at + 16 + len].iter().copied().take_while(|b| *b != 0).collect();
                at += 16 + len;
                if mask & libc::IN_Q_OVERFLOW != 0 {
                    // Reports were lost: look at everything.
                    touched.extend(self.nodes.keys());
                } else if mask & libc::IN_IGNORED != 0 {
                    // The file or folder is gone (unplugged).
                    self.nodes.remove(&wd);
                    self.folders.remove(&wd);
                } else if let Some(folder) = self.folders.get(&wd).cloned() {
                    self.file(&folder, &OsString::from_vec(name));
                } else if let Some(node) = self.nodes.get_mut(&wd) {
                    touched.insert(wd);
                    if mask & libc::IN_OPEN != 0 {
                        node.opens.push(earliest);
                        continue;
                    }
                    node.settle = 2;
                    if node.opens.is_empty() {
                        node.closed = true;
                    } else {
                        let long = now.saturating_duration_since(node.opens.remove(0));
                        node.glances.retain(|(t, _)| now.saturating_duration_since(*t) < GLANCES_IN);
                        node.glances.push((now, long));
                        if long >= GLANCE || node.glances.iter().map(|g| g.1).sum::<Duration>() >= GLANCES {
                            node.unnamed = node.names.is_empty();
                            node.uses.extend(node.names.iter().cloned());
                            if node.unnamed {
                                node.uses.insert(unnamed(node.kind));
                            }
                        }
                    }
                }
            }
        }
    }

    /// Look at the devices something happened to and those that are due.
    fn look(&mut self, mut touched: BTreeSet<i32>) -> Option<News> {
        let now = Instant::now();
        // What `read` found to be over already.
        let mut began: BTreeSet<Use> = self.nodes.values().flat_map(|n| n.uses.iter()).filter(|u| !self.told.contains(u)).cloned().collect();
        touched.extend(self.nodes.iter().filter(|(_, n)| n.due.is_some_and(|d| d <= now)).map(|(wd, _)| *wd));
        touched.retain(|wd| {
            let Some(n) = self.nodes.get(wd) else { return false };
            if n.sound.is_some() || self.pictures(&n.path) {
                return true;
            }
            // A camera has a second file for other data than pictures.
            let n = self.nodes.get_mut(wd).unwrap();
            (n.due, n.unnamed) = (None, false);
            n.opens.clear();
            n.uses.clear();
            false
        });
        let seen = self.seen(&touched);
        for (wd, seen) in seen {
            let node = self.nodes.get_mut(&wd).unwrap();
            // Opened by PipeWire: explained.
            for _ in 0..seen.pipewire.saturating_sub(node.pipewire).min(node.opens.len()) {
                node.opens.remove(0);
            }
            node.pipewire = seen.pipewire;
            node.due = None;
            node.names.extend(seen.others.iter().cloned());
            let oldest = node.opens.first().map(|t| now.saturating_duration_since(*t));
            let known = node.uses.clone();
            match oldest {
                Some(age) if age < GLANCE => {
                    // Too soon to say. What was in use before still is, if it is still there.
                    node.uses.retain(|u| seen.others.contains(u) || (node.unnamed && u.name.is_empty()));
                    let next = if node.names.is_empty() && age < SOON { SOON } else { GLANCE };
                    node.due = Some(now + (next - age));
                }
                _ => {
                    node.unnamed = seen.others.is_empty() && match oldest {
                        Some(_) => seen.more.unwrap_or(seen.pipewire == 0),
                        // Without a count from the driver, any close may have been the one.
                        None => node.unnamed && seen.more.unwrap_or(!node.closed),
                    };
                    node.closed = false;
                    // Keep the open while the driver says that it is over: its end is about to be reported.
                    if seen.more != Some(false) || !seen.others.is_empty() || seen.pipewire > 0 || oldest.is_none_or(|a| a >= AGAIN_UNNAMED) {
                        // The end of these is still to come, but it says nothing new.
                        node.opens.clear();
                        node.names.clear();
                    } else {
                        node.due = Some(now + AGAIN_UNNAMED);
                    }
                    node.uses = seen.others;
                    if node.unnamed {
                        node.uses.insert(unnamed(node.kind));
                    }
                    if !node.uses.is_empty() {
                        node.due = Some(now + match node.settle {
                            2 => Duration::from_millis(50),
                            1 => Duration::from_millis(500),
                            _ if node.unnamed => AGAIN_UNNAMED,
                            _ => AGAIN,
                        });
                    }
                    node.settle = node.settle.saturating_sub(1);
                }
            }
            began.extend(node.uses.difference(&known).cloned());
        }
        let all: BTreeSet<Use> = self.nodes.values().flat_map(|n| n.uses.iter().cloned()).collect();
        began.retain(|u| !self.told.contains(u));
        let first = !std::mem::replace(&mut self.started, true);
        if all == self.told && began.is_empty() && !first {
            return None;
        }
        self.told = all.clone();
        Some(News { now: all.into_iter().collect(), began: began.into_iter().collect() })
    }

    /// Does this camera file give pictures? udev asked the driver when it was plugged in. Unknown counts as yes.
    fn pictures(&self, path: &Path) -> bool {
        let Ok(m) = std::fs::metadata(path) else { return true };
        let id = format!("c{}:{}", libc::major(m.rdev()), libc::minor(m.rdev()));
        let about = std::fs::read_to_string(self.places.udev.join(id)).unwrap_or_default();
        about.lines().find_map(|l| l.strip_prefix("E:ID_V4L_CAPABILITIES=")).is_none_or(|c| c.contains("capture"))
    }

    /// The module of a camera's driver. It counts every open of its devices, whoever opened them.
    fn driver(&self, path: &Path) -> Option<PathBuf> {
        std::fs::canonicalize(self.places.sys.join("class/video4linux").join(path.file_name()?).join("device/driver/module")).ok()
    }

    /// A process as it is shown.
    fn who(&self, pid: u32, kind: Kind) -> Option<Use> {
        let dir = self.places.proc_.join(pid.to_string());
        if let Some(exe) = program_of(&self.places.proc_, pid) {
            let path = exe.strip_suffix(" (deleted)").unwrap_or(&exe).to_string();
            let name = clean(&basename(&path));
            return Some(Use { kind, claimed: name.clone(), name, trust: Trust::Verified, pid: Some(pid), path: Some(path), app_id: None });
        }
        // Another user's program, or one in its own view of the files: only the name it can change itself is open to everybody.
        let name = clean(std::fs::read_to_string(dir.join("comm")).ok()?.trim_end_matches('\n'));
        Some(Use { kind, claimed: name.clone(), name, trust: Trust::Reported, pid: Some(pid), path: None, app_id: None })
    }

    fn seen(&mut self, which: &BTreeSet<i32>) -> HashMap<i32, Seen> {
        let mut out: HashMap<i32, Seen> = HashMap::new();
        if which.is_empty() {
            return out;
        }
        // The sound cards say who has them open.
        let mut search = Vec::new();
        for wd in which {
            let node = &self.nodes[wd];
            let Some((card, dev)) = node.sound else {
                search.push(*wd);
                continue;
            };
            let folder = self.places.asound.join(format!("card{card}/pcm{dev}c"));
            let mut seen = Seen { more: Some(false), ..Seen::default() };
            let mut read = false;
            for sub in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let Ok(status) = std::fs::read_to_string(sub.path().join("status")) else { continue };
                read = true;
                if status.trim() == "closed" {
                    continue;
                }
                let owner = status.lines().find_map(|l| l.strip_prefix("owner_pid")?.trim_start_matches([' ', ':']).trim().parse::<u32>().ok());
                match owner.filter(|p| *p > 0) {
                    Some(pid) if (self.is_pipewire)(pid) => seen.pipewire += 1,
                    Some(pid) => match self.who(pid, node.kind) {
                        Some(u) => { seen.others.insert(u); }
                        None => seen.more = Some(true),
                    },
                    None => seen.more = Some(true),
                }
            }
            if !read || seen.more == Some(true) {
                // The one who opened it is gone and has handed it on, or there is no such list.
                search.push(*wd);
                seen.more = seen.more.filter(|_| read);
            }
            out.insert(*wd, seen);
        }
        if search.is_empty() {
            return out;
        }
        // Cameras: whoever has the file open. The other files of the same driver count for `beyond`.
        let ids: Vec<(u64, u64, u64)> = self.nodes.values().map(|n| std::fs::metadata(&n.path).map_or((0, 0, 0), |m| (if m.file_type().is_char_device() { m.rdev() } else { 0 }, m.dev(), m.ino()))).collect();
        let wds: Vec<i32> = self.nodes.keys().copied().collect();
        let mut opened: HashMap<i32, i64> = HashMap::new();
        for (pid, at) in self.holders(&ids) {
            let wd = wds[at];
            *opened.entry(wd).or_default() += 1;
            if !search.contains(&wd) {
                continue;
            }
            let seen = out.entry(wd).or_default();
            if (self.is_pipewire)(pid) {
                seen.pipewire += 1;
            } else if let Some(u) = self.who(pid, self.nodes[&wd].kind) {
                seen.others.insert(u);
            }
        }
        for wd in search {
            let seen = out.entry(wd).or_default();
            if self.nodes[&wd].sound.is_some() {
                if seen.pipewire > 0 || !seen.others.is_empty() {
                    seen.more = Some(false);
                }
                continue;
            }
            let Some(driver) = self.driver(&self.nodes[&wd].path) else { continue };
            let Some(count) = std::fs::read_to_string(driver.join("refcnt")).ok().and_then(|t| t.trim().parse::<i64>().ok()) else { continue };
            let explained: i64 = opened.iter().filter(|(w, _)| self.driver(&self.nodes[w].path).as_ref() == Some(&driver)).map(|(_, n)| n).sum();
            let over = (count - explained).max(0);
            // What the driver counts besides opens is there all the time.
            let usual = self.beyond.entry(driver).or_insert(if self.nodes[&wd].opens.is_empty() { over } else { 0 });
            *usual = over.min(*usual);
            seen.more = Some(over > *usual);
        }
        out
    }

    /// Every open file of a process that is one of `ids`: (process, place in `ids`). Only this user's processes
    /// can be read.
    fn holders(&self, ids: &[(u64, u64, u64)]) -> Vec<(u32, usize)> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(&self.places.proc_).into_iter().flatten().flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            for f in std::fs::read_dir(e.path().join("fd")).into_iter().flatten().flatten() {
                let Some((mode, rdev, dev, ino)) = open_file(&f.path()) else { continue };
                let device = mode & libc::S_IFMT == libc::S_IFCHR;
                if let Some(at) = ids.iter().position(|id| if device && id.0 != 0 { id.0 == rdev } else { !device && (id.1, id.2) == (dev, ino) }) {
                    out.push((pid, at));
                }
            }
        }
        out
    }
}

/// What a file in /proc/<pid>/fd is, from what the kernel has at hand: a file on a network or in a program's
/// own file system could keep an ordinary stat() waiting for ever.
fn open_file(path: &Path) -> Option<(u32, u64, u64, u64)> {
    let name = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statx = unsafe { std::mem::zeroed() };
    let want = libc::STATX_TYPE | libc::STATX_INO;
    if unsafe { libc::statx(libc::AT_FDCWD, name.as_ptr(), libc::AT_STATX_DONT_SYNC, want, &mut s) } != 0 {
        return None;
    }
    Some((s.stx_mode as u32, libc::makedev(s.stx_rdev_major, s.stx_rdev_minor), libc::makedev(s.stx_dev_major, s.stx_dev_minor), s.stx_ino))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::{Child, Command};

    /// A folder with device files of our own: plain files, real opens by real programs, real inotify, the real
    /// /proc/<pid>. Only what the kernel tells about drivers and sound cards is written by the test.
    struct Desk(PathBuf);
    impl Desk {
        fn new(name: &str) -> Desk {
            let d = std::env::temp_dir().join(format!("nizho-devices-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            for f in ["dev/snd", "asound/card2/pcm0c/sub0", "udev", "sys/module/cam", "sys/class/video4linux/video0/device/driver"] {
                fs::create_dir_all(d.join(f)).unwrap();
            }
            for f in ["dev/video0", "dev/null", "dev/snd/pcmC2D0c", "dev/snd/pcmC2D0p", "dev/snd/controlC2"] {
                fs::write(d.join(f), "").unwrap();
            }
            std::os::unix::fs::symlink(d.join("sys/module/cam"), d.join("sys/class/video4linux/video0/device/driver/module")).unwrap();
            let desk = Desk(d);
            desk.sound("closed\n");
            desk
        }
        fn sound(&self, status: &str) {
            fs::write(self.0.join("asound/card2/pcm0c/sub0/status"), status).unwrap();
        }
        fn opens(&self, n: u32) {
            fs::write(self.0.join("sys/module/cam/refcnt"), format!("{n}\n")).unwrap();
        }
        fn watch<P: Fn(u32) -> bool>(&self, is_pipewire: P) -> Watcher<P> {
            let p = |s: &str| self.0.join(s);
            let places = Places { dev: p("dev"), proc_: "/proc".into(), asound: p("asound"), udev: p("udev"), sys: p("sys") };
            let mut w = Watcher::new(places, is_pipewire).unwrap();
            assert_eq!(collect(&mut w, 60), (vec![], vec![]));
            w
        }
        /// A program that has `file` open for `secs`.
        fn program(&self, file: &str, secs: &str) -> Child {
            let c = Command::new("sleep").arg(secs).stdin(fs::File::open(self.0.join(file)).unwrap()).spawn().unwrap();
            c
        }
    }
    impl Drop for Desk {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn name(u: &Use) -> String {
        format!("{:?} {} {}", u.kind, if u.name.is_empty() { "-" } else { &u.name }, u.path.as_deref().unwrap_or("-"))
    }
    /// Everything that began within `ms`, and what is in use at the end of it.
    fn collect<P: Fn(u32) -> bool>(w: &mut Watcher<P>, ms: u64) -> (Vec<String>, Vec<String>) {
        let end = Instant::now() + Duration::from_millis(ms);
        let mut began = Vec::new();
        while Instant::now() < end {
            if let Some(n) = w.step(Some(end.saturating_duration_since(Instant::now()))).unwrap() {
                began.extend(n.began.iter().map(name));
            }
        }
        (began, w.told.iter().map(name).collect())
    }
    fn sleep_path() -> String {
        fs::canonicalize("/usr/bin/sleep").unwrap().to_string_lossy().into_owned()
    }
    fn nobody(_: u32) -> bool {
        false
    }

    /// In a view of the files of its own a program can put any file of its choice under /usr/bin.
    #[test]
    fn a_program_in_its_own_view_of_the_files_is_not_given_a_path() {
        use std::os::unix::fs::symlink;
        let d = Desk::new("view");
        let proc_ = d.0.join("proc");
        for (pid, view) in [("self", "mnt:[1]"), ("41", "mnt:[1]"), ("42", "mnt:[2]")] {
            fs::create_dir_all(proc_.join(pid).join("ns")).unwrap();
            symlink(view, proc_.join(pid).join("ns/mnt")).unwrap();
            symlink("/usr/bin/true", proc_.join(pid).join("exe")).unwrap();
            fs::write(proc_.join(pid).join("comm"), "recorder\n").unwrap();
        }
        assert_eq!(program_of(&proc_, 41).as_deref(), Some("/usr/bin/true"));
        assert_eq!(program_of(&proc_, 42), None);
        let mut w = d.watch(nobody);
        w.places.proc_ = proc_;
        let shown = |pid| w.who(pid, Kind::Camera).map(|u| (u.name, u.path, u.trust));
        assert_eq!(shown(41), Some(("true".into(), Some("/usr/bin/true".into()), Trust::Verified)));
        assert_eq!(shown(42), Some(("recorder".into(), None, Trust::Reported)));
    }

    #[test]
    fn a_tenth_of_a_second_of_the_camera_is_seen_and_named() {
        let d = Desk::new("short");
        let mut w = d.watch(nobody);
        let mut c = d.program("dev/video0", "0.1");
        let (began, now) = collect(&mut w, 600);
        c.wait().unwrap();
        assert_eq!(began, [format!("Camera sleep {}", sleep_path())]);
        assert!(now.is_empty(), "{now:?}");
    }

    #[test]
    fn a_long_use_lasts_until_it_ends() {
        let d = Desk::new("long");
        let mut w = d.watch(nobody);
        let mut c = d.program("dev/video0", "5");
        assert_eq!(collect(&mut w, 300).1, [format!("Camera sleep {}", sleep_path())]);
        c.kill().unwrap();
        c.wait().unwrap();
        assert!(collect(&mut w, 100).1.is_empty());
    }

    #[test]
    fn who_has_the_camera_open_before_the_start_is_seen() {
        let d = Desk::new("before");
        let mut c = d.program("dev/video0", "5");
        let p = |s: &str| d.0.join(s);
        let mut w = Watcher::new(Places { dev: p("dev"), proc_: "/proc".into(), asound: p("asound"), udev: p("udev"), sys: p("sys") }, nobody).unwrap();
        assert_eq!(collect(&mut w, 200).1, [format!("Camera sleep {}", sleep_path())]);
        c.kill().unwrap();
        c.wait().unwrap();
    }

    #[test]
    fn listing_the_cameras_is_no_use_but_many_short_opens_are() {
        let d = Desk::new("list");
        let mut w = d.watch(nobody);
        // On a very busy computer an open may count as longer than it was: that is the safe side, so try again.
        let quiet = (0..5).any(|_| {
            w.nodes.values_mut().for_each(|n| n.glances.clear());
            for _ in 0..2 {
                drop(fs::File::open(d.0.join("dev/video0")).unwrap());
            }
            collect(&mut w, 100).0.is_empty()
        });
        assert!(quiet);
        let run = std::thread::spawn({
            let f = d.0.join("dev/video0");
            move || for _ in 0..30 {
                let f = fs::File::open(&f).unwrap();
                std::thread::sleep(Duration::from_millis(8));
                drop(f);
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let (began, _) = collect(&mut w, 600);
        run.join().unwrap();
        assert!(!began.is_empty());
    }

    #[test]
    fn pipewire_itself_makes_no_dot_but_a_program_next_to_it_does() {
        let d = Desk::new("pipewire");
        d.opens(0);
        let own = std::process::id();
        let mut w = d.watch(move |p| p == own);
        let f = fs::File::open(d.0.join("dev/video0")).unwrap();
        d.opens(1);
        assert_eq!(collect(&mut w, 1300), (vec![], vec![]));
        let mut c = d.program("dev/video0", "0.2");
        d.opens(2);
        assert_eq!(collect(&mut w, 150).0, [format!("Camera sleep {}", sleep_path())]);
        c.wait().unwrap();
        d.opens(1);
        assert_eq!(collect(&mut w, 1300), (vec![], vec![]));
        drop(f);
        d.opens(0);
        assert_eq!(collect(&mut w, 200), (vec![], vec![]));
    }

    /// Another user's program, or one that mapped the pictures and closed the file: no open file to be found.
    #[test]
    fn a_program_that_can_not_be_found_is_shown_without_a_name() {
        let d = Desk::new("unnamed");
        d.opens(0);
        let mut w = d.watch(nobody);
        w.places.proc_ = d.0.join("empty");
        let f = fs::File::open(d.0.join("dev/video0")).unwrap();
        d.opens(1);
        let (began, now) = collect(&mut w, 1500);
        assert_eq!((began, now), (vec!["Camera - -".to_string()], vec!["Camera - -".to_string()]));
        drop(f);
        d.opens(0);
        assert!(collect(&mut w, 200).1.is_empty());
        // Without the driver's count.
        fs::remove_file(d.0.join("sys/module/cam/refcnt")).unwrap();
        let f = fs::File::open(d.0.join("dev/video0")).unwrap();
        assert_eq!(collect(&mut w, 1500).1, ["Camera - -"]);
        drop(f);
        assert!(collect(&mut w, 200).1.is_empty());
    }

    #[test]
    fn a_sound_card_names_who_records() {
        let d = Desk::new("sound");
        let mut w = d.watch(nobody);
        let mut c = d.program("dev/snd/pcmC2D0c", "5");
        d.sound(&format!("state: RUNNING\nowner_pid   : {}\ntrigger_time: 1.5\n", c.id()));
        assert_eq!(collect(&mut w, 200), (vec![format!("Microphone sleep {}", sleep_path())], vec![format!("Microphone sleep {}", sleep_path())]));
        c.kill().unwrap();
        c.wait().unwrap();
        // The card is free a moment after the close was reported.
        collect(&mut w, 20);
        d.sound("closed\n");
        assert!(collect(&mut w, 700).1.is_empty());
        // Another user's: its files can not be read, the name it gives itself can.
        w.places.proc_ = d.0.join("proc");
        fs::create_dir_all(d.0.join("proc/77")).unwrap();
        fs::write(d.0.join("proc/77/comm"), "spy\u{202e}x\n").unwrap();
        d.sound("state: RUNNING\nowner_pid   : 77\n");
        let f = fs::File::open(d.0.join("dev/snd/pcmC2D0c")).unwrap();
        assert_eq!(collect(&mut w, 200).1, ["Microphone spy?x -"]);
        drop(f);
        d.sound("closed\n");
        assert!(collect(&mut w, 700).1.is_empty());
        // Playing a sound and the volume control are none of this.
        let n = w.wakeups;
        drop(fs::File::open(d.0.join("dev/snd/pcmC2D0p")).unwrap());
        drop(fs::File::open(d.0.join("dev/snd/controlC2")).unwrap());
        drop(fs::File::open(d.0.join("dev/null")).unwrap());
        assert_eq!(collect(&mut w, 200), (vec![], vec![]));
        assert_eq!(w.wakeups, n + 1, "woken by something else than the end of the wait");
    }

    #[test]
    fn a_camera_plugged_in_later_is_watched_and_its_other_file_is_not_shown() {
        let d = Desk::new("plug");
        let mut w = d.watch(nobody);
        use std::os::unix::fs::PermissionsExt;
        let f = d.0.join("dev/video4");
        fs::write(&f, "").unwrap();
        fs::set_permissions(&f, fs::Permissions::from_mode(0o600)).unwrap();
        collect(&mut w, 50);
        let mut c = d.program("dev/video4", "0.1");
        assert_eq!(collect(&mut w, 300).0.len(), 1);
        c.wait().unwrap();
        fs::write(d.0.join("udev/c0:0"), "E:ID_V4L_CAPABILITIES=:\n").unwrap();
        let mut c = d.program("dev/video4", "0.1");
        let n = w.wakeups;
        assert_eq!(collect(&mut w, 300), (vec![], vec![]));
        assert!(w.wakeups - n < 6, "{}", w.wakeups - n);
        c.wait().unwrap();
    }

    #[test]
    fn nothing_wakes_it_while_nothing_is_opened() {
        let d = Desk::new("idle");
        let mut w = d.watch(nobody);
        let n = w.wakeups;
        collect(&mut w, 1000);
        assert_eq!(w.wakeups, n + 1);
    }

    #[test]
    fn a_program_called_pipewire_is_not_pipewire() {
        let d = Desk::new("called");
        let put = |pid: u32, exe: &str, group: &str| {
            let p = d.0.join(format!("proc/{pid}"));
            fs::create_dir_all(&p).unwrap();
            std::os::unix::fs::symlink(exe, p.join("exe")).unwrap();
            fs::write(p.join("cgroup"), format!("0::/user.slice/user-1000.slice/user@1000.service/{group}\n")).unwrap();
            is_pipewire(&d.0.join("proc"), pid)
        };
        assert!(put(1, "/usr/bin/pipewire", "session.slice/pipewire.service"));
        assert!(put(2, "/usr/bin/wireplumber", "session.slice/wireplumber.service"));
        assert!(!put(3, "/home/a/pipewire", "session.slice/pipewire.service"));
        assert!(!put(4, "/usr/bin/pipewire", "app.slice/app-spy.scope"));
    }
}
