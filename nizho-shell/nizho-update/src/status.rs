//! Parse `bootc status --json --format-version=1` without invoking bootc.
//! Schema: https://github.com/bootc-dev/bootc/blob/main/crates/lib/src/spec.rs
//! Versions come from image metadata, never guessed from mutable image tags.
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployment {
    pub version: Option<String>,
    pub image: Option<String>,
    pub download_only: bool,
}

/// The one step worth making strong on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NextStep {
    Restart,
    Download,
    Check,
}

impl NextStep {
    pub fn words(self) -> &'static str {
        match self {
            NextStep::Restart => "Restart now",
            NextStep::Download => "Download update",
            NextStep::Check => "Check for updates",
        }
    }
}

/// What the list says about the previous version. After an automatic return it is the one that failed.
pub fn previous_words(status: &UpdateStatus, failed: Option<&Failed>) -> &'static str {
    previous_words_with(status, failed, None)
}

/// The same, for a page that also knows the version the person went back from.
pub fn previous_words_with(status: &UpdateStatus, failed: Option<&Failed>, left: Option<&Left>) -> &'static str {
    let did_not_start = failed.is_some_and(|f| status.previous_digest.as_deref() == Some(f.digest.as_str()));
    let was_left = left.is_some_and(|l| status.previous_digest.as_deref() == Some(l.digest.as_str()));
    match (status.other_starts(), status.rollback_available) {
        (true, _) if did_not_start => "Selected for the next restart, but it did not finish starting before",
        // After "Previous version" in the start menu the other one is the newer one.
        (true, _) if status.other_is_newer() => "It is the newer one, and it starts at the next restart",
        (true, _) => "Selected for the next restart",
        (false, false) => "None on this computer yet",
        (false, true) if did_not_start => "Available, but it did not finish starting",
        (false, true) if was_left => match left.and_then(|l| l.how) {
            None => "Available. You went back from it",
            Some(_) => "Available. It is held back until a newer one comes",
        },
        (false, true) if status.other_is_newer() => "Available. It is newer than the one in use",
        (false, true) => "Available",
    }
}

/// Whether "go back to the previous version" has something to do: there is another version, it is not chosen
/// already, and it is not the newer one. The way to a newer one that was left is Back::Held's own button.
pub fn can_go_back(status: &UpdateStatus, left: Option<&Left>) -> bool {
    let was_left = left.is_some_and(|l| status.previous_digest.as_deref() == Some(l.digest.as_str()));
    status.rollback_available && !status.rollback_queued && !status.other_is_newer() && !was_left
}

/// What starts after a restart when that is the other version on this computer, in a few words.
pub fn other_starts_words(status: &UpdateStatus) -> &'static str {
    if status.other_is_newer() { "The newer version starts after a restart" } else { "The previous version starts after a restart" }
}

/// What there is to say about going back. One thing at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Back {
    /// The version in use is not the one that starts next: the other one on this computer is. `chosen`: the person
    /// chose that in Updates, and has not restarted yet.
    OtherStartsNext { chosen: bool },
    /// The version the person went back from is held back. `can_return`: it is on this computer, or the last check
    /// saw it on offer, so it can be taken again.
    Held { left: Left, can_return: bool },
    /// Another version is downloaded and waits for the restart: the held one will not come again.
    Skipped(Left),
}

pub fn back(status: &UpdateStatus, left: Option<&Left>) -> Option<Back> {
    if status.other_starts() {
        let chosen = left.is_some_and(|l| l.this_start && status.running_digest.as_deref() == Some(l.digest.as_str()));
        return Some(Back::OtherStartsNext { chosen });
    }
    let left = left?;
    if status.running_digest.as_deref() == Some(left.digest.as_str()) {
        return None;        // in use again; the record follows at the next refresh
    }
    match status.next_digest.as_deref() {
        Some(next) if next == left.digest => None,
        Some(_) => Some(Back::Skipped(left.clone())),
        None => {
            let here = status.rollback_available && status.previous_digest.as_deref() == Some(left.digest.as_str());
            let offered = status.available.as_deref() == Some(left.digest.as_str());
            Some(Back::Held { left: left.clone(), can_return: here || offered })
        }
    }
}

impl Back {
    /// The one button that belongs to it, if there is something to do.
    pub fn button(&self) -> Option<&'static str> {
        match self {
            Back::OtherStartsNext { .. } => Some("Keep this version"),
            Back::Held { can_return: true, .. } => Some("Use it again"),
            Back::Held { .. } | Back::Skipped(_) => None,
        }
    }
}

/// What holding a version back costs, where nothing says when that ends.
pub const MISSING: &str = " Its fixes are missing here.";

/// The day a version was built, as its own time says it.
fn day_built(time: Option<&str>) -> Option<String> {
    glib::DateTime::from_iso8601(time?, None).ok()?.format("%-d %B %Y").ok().map(Into::into)
}

/// The same for two versions side by side: with the time when both were built on one day.
fn days_built(one: Option<&str>, other: Option<&str>) -> Option<(String, String)> {
    let (first, second) = (day_built(one)?, day_built(other)?);
    if first != second {
        return Some((first, second));
    }
    let time = |t: Option<&str>| glib::DateTime::from_iso8601(t?, None).ok()?.to_utc().ok()?.format("%H:%M").ok();
    Some((format!("{first} at {} UTC", time(one)?), format!("{second} at {} UTC", time(other)?)))
}

/// The sentence for the page. The same words in Updates and in the Privacy dashboard.
pub fn back_words(status: &UpdateStatus, back: &Back) -> String {
    let which = |left: &Left| match (day_built(left.built.as_deref()), &left.version) {
        (Some(day), _) => format!("the version built on {day}"),
        (None, Some(version)) => format!("version {version}"),
        (None, None) => "a newer version".into(),
    };
    // The day the person went back, on this computer's clock.
    let went = |left: &Left| {
        let instead = match (days_built(status.running_built.as_deref(), left.built.as_deref()), left.how) {
            (Some((_, day)), Some(_)) => format!("the version built on {day}"),
            _ => which(left),
        };
        match left.how {
            Some(How::Menu) => return format!("This version was chosen in the start menu instead of {instead}."),
            Some(How::Unclear) => return format!("This version started instead of {instead}. It was chosen in the start menu, \
                or the other one could not start: Nizho can't tell which."),
            None => {}
        }
        let day = left.since.as_deref().and_then(|t| glib::DateTime::from_iso8601(t, None).ok())
            .and_then(|t| t.to_local().ok()).and_then(|t| t.format("%-d %B %Y").ok());
        match day {
            Some(day) => format!("On {day} you went back from {}.", which(left)),
            None => format!("You went back from {}.", which(left)),
        }
    };
    match back {
        Back::OtherStartsNext { chosen } => {
            let keep = if *chosen { " You chose that here." } else { "" };
            match days_built(status.running_built.as_deref(), status.previous_built.as_deref()) {
                Some((running, next)) => format!("The version in use, built on {running}, is not the one that starts next. \
                    A restart starts the version built on {next}.{keep}"),
                _ => format!("The version in use is not the one that starts next. A restart starts the other version on this computer.{keep}"),
            }
        }
        Back::Held { left, can_return } => {
            let check = if *can_return { "" } else { " To see if it is still offered, choose Check for updates." };
            let held = if left.how.is_none() { "It is held back" } else { "This one starts from now on, and the other one is held back" };
            let fixes = if status.misses_fixes_of(left.built.as_deref()) { " Until then its fixes are missing here." } else { "" };
            format!("{} {held} until a newer one comes.{fixes}{check}", went(left))
        }
        Back::Skipped(left) => {
            let skipped = if left.how.is_none() { "It" } else { "That one" };
            let fixes = match status.misses_fixes_of(left.built.as_deref()) {
                false => "",
                true if status.waiting_is_not_older_than(left.built.as_deref()) => " Until then its fixes are missing here.",
                true => MISSING,
            };
            format!("{} {skipped} is skipped now: another version is downloaded and takes over when you restart.{fixes}", went(left))
        }
    }
}

/// The next step for a page that also knows the version the person went back from: that one is never pushed
/// forward as an update.
pub fn next_step_with(status: &UpdateStatus, failed: Option<&Failed>, left: Option<&Left>, found: bool) -> NextStep {
    let step = next_step(status, failed, found);
    let only_the_left_one = left.is_some_and(|l| status.available.as_deref() == Some(l.digest.as_str()));
    let held_back = status.staged.as_ref().is_some_and(|s| s.download_only);
    if step == NextStep::Download && only_the_left_one && !found && !held_back { NextStep::Check } else { step }
}

/// `found` is true when a check made just now said a newer version is there.
pub fn next_step(status: &UpdateStatus, failed: Option<&Failed>, found: bool) -> NextStep {
    // What a restart would start is the version that already failed: never offer that.
    if status.restart_needed && failed.is_some_and(|f| status.next_digest.as_deref() == Some(f.digest.as_str())) {
        return NextStep::Check;
    }
    if status.restart_needed {
        return NextStep::Restart;
    }
    // Downloaded and held back: a restart would not apply it, downloading does.
    let held_back = status.staged.as_ref().is_some_and(|s| s.download_only);
    let offered = status.available.as_deref().is_some_and(|digest| failed.is_none_or(|f| f.digest != digest));
    if held_back || found || offered {
        NextStep::Download
    } else {
        NextStep::Check
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateStatus {
    pub installed: Deployment,
    pub staged: Option<Deployment>,
    pub restart_needed: bool,
    /// A previous deployment exists and the medium permits changing boot order.
    /// This does not certify that the previous deployment will boot successfully.
    pub rollback_available: bool,
    pub rollback_queued: bool,
    pub read_only: bool,
    /// The digest of a version the last check saw that is not the one running.
    pub available: Option<String>,
    /// The digest of what the next restart starts, when that is not what runs now.
    pub next_digest: Option<String>,
    /// The digest of the previous version, the one "go back" would start.
    pub previous_digest: Option<String>,
    /// When the newest version this computer knows of was built: running, downloaded, or seen by a check.
    pub newest_built: Option<i64>,
    /// The digest of the version in use.
    pub running_digest: Option<String>,
    /// When the version in use and the previous one were built, as the images say it.
    pub running_built: Option<String>,
    pub previous_built: Option<String>,
    /// When the version that waits for the restart was built, if it comes from the same place as the one in use.
    pub waiting_built: Option<String>,
    /// What to say when the version that waits, or else the one on offer, was built before the one in use.
    pub older: Option<String>,
}

/// An older version comes when a bad update was taken back. It is never passed off as a newer one.
fn older_words(version: Option<&str>) -> String {
    let version = version.map(|v| format!(": {v}")).unwrap_or_default();
    format!("An older version is offered{version}. This can happen when an update was taken back.")
}

impl UpdateStatus {
    /// The next restart starts the other version on this computer. A downloaded one goes before both: ostree puts it
    /// first at the shutdown, also when bootc still calls the other one queued.
    pub fn other_starts(&self) -> bool {
        self.rollback_queued && !self.staged.as_ref().is_some_and(|s| !s.download_only)
    }

    /// The other version on this computer was built after the one in use. False when a day is not known.
    pub fn other_is_newer(&self) -> bool {
        match (self.running_built.as_deref().and_then(seconds), self.previous_built.as_deref().and_then(seconds)) {
            (Some(running), Some(other)) => other > running,
            _ => false,
        }
    }

    /// A version built then is newer than the one in use, so what it repaired is missing here. False when a day is not known.
    pub fn misses_fixes_of(&self, built: Option<&str>) -> bool {
        matches!((built.and_then(seconds), self.running_built.as_deref().and_then(seconds)), (Some(held), Some(running)) if held > running)
    }

    /// The version that waits for the restart has what a version built then had. An update can be put back to an older one.
    fn waiting_is_not_older_than(&self, built: Option<&str>) -> bool {
        matches!((self.waiting_built.as_deref().and_then(seconds), built.and_then(seconds)), (Some(waiting), Some(held)) if waiting >= held)
    }

    /// The version in use was built after the other one. False when a day is not known.
    pub fn running_is_newer(&self) -> bool {
        match (self.running_built.as_deref().and_then(seconds), self.previous_built.as_deref().and_then(seconds)) {
            (Some(running), Some(other)) => running > other,
            _ => false,
        }
    }
}

/// Why it looks as if updates do not reach this computer any more. The times are seconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// The computer was set up then, and the update service has not done its work once since.
    NeverLooked(i64),
    /// The update service last did its work then.
    NotLooking(i64),
    /// It works, but the newest version it knows was built then, that many days ago.
    NothingNew { built: i64, days: i64 },
}

/// What this computer knows about its own looking for updates. None is unknown.
#[derive(Debug, Clone, Copy, Default)]
pub struct Looked {
    pub set_up: Option<i64>,
    pub last_run: Option<i64>,
    /// When the update status was written. A run after that may have found something it does not show yet.
    pub status_written: Option<i64>,
}

const DAY: i64 = 24 * 3600;

/// On a metered network the update service waits 14 days by design (system/nizho-update-gate), after the
/// last download or after the setup. A week more, then say so.
const NOT_LOOKING: i64 = 21 * DAY;

/// A new version normally comes every week. From this many days on without one, say so.
const NOTHING_NEW: i64 = 30;

/// 1 January 2026, before there was a Nizho: a time before it comes from a clock that was wrong.
const FIRST_POSSIBLE: i64 = 1_767_225_600;

/// Decided on this computer from what it knows itself; nothing is sent anywhere. Unknown and impossible times are no
/// reason to warn, and a system that cannot be updated (the setup stick) is not behind.
/// The age of the version alone says nothing: an installer can be older than a month. It counts only after the update
/// service has looked, and until then the three weeks begin when the computer was set up.
pub fn stopped(status: &UpdateStatus, looked: Looked, now: i64) -> Option<Stopped> {
    if status.read_only {
        return None;
    }
    let possible = |time: i64| (FIRST_POSSIBLE..=now).contains(&time);
    let Some(last_run) = looked.last_run else {
        return looked.set_up.filter(|t| possible(*t) && now - t > NOT_LOOKING).map(Stopped::NeverLooked);
    };
    if !possible(last_run) {
        return None;
    }
    if now - last_run > NOT_LOOKING {
        return Some(Stopped::NotLooking(last_run));
    }
    let seen = looked.status_written.is_some_and(|written| written >= last_run);
    let built = status.newest_built.filter(|t| seen && possible(*t))?;
    let days = (now - built) / DAY;
    (days >= NOTHING_NEW).then_some(Stopped::NothingNew { built, days })
}

/// Where nizho-update-gate notes the time after each run of the update service that worked.
pub const LAST_RUN: &str = "/var/lib/nizho-update/last-success";

/// Written once, at the end of setup (nizho-oobe-apply).
pub const SET_UP: &str = "/var/lib/nizho-firstboot-done";

/// NIZHO_UPDATE_LAST_RUN and NIZHO_UPDATE_SET_UP name other files for tests and previews.
pub fn read_looked() -> Looked {
    let path = |name: &str, usual: &str| std::env::var_os(name).filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from).unwrap_or_else(|| usual.into());
    let written = |path: &std::path::Path| {
        let time = std::fs::metadata(path).ok()?.modified().ok()?;
        i64::try_from(time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs()).ok()
    };
    Looked {
        set_up: written(&path("NIZHO_UPDATE_SET_UP", SET_UP)),
        last_run: std::fs::read_to_string(path("NIZHO_UPDATE_LAST_RUN", LAST_RUN)).ok()
            .and_then(|t| t.trim().parse().ok()),
        status_written: written(&published_path()),
    }
}

fn seconds(time: &str) -> Option<i64> {
    glib::DateTime::from_iso8601(time, Some(&glib::TimeZone::utc())).ok().map(|t| t.to_unix())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Host {
    api_version: String,
    kind: String,
    #[serde(default)]
    spec: Spec,
    status: Status,
}
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec { boot_order: Option<String> }
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    booted: Option<Entry>,
    staged: Option<Entry>,
    rollback: Option<Entry>,
    rollback_queued: Option<bool>,
    #[serde(default)]
    read_only: bool,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    image: Option<Image>,
    // Required in format v1: reject malformed entries such as {}.
    #[serde(rename = "incompatible")]
    _incompatible: bool,
    #[serde(rename = "pinned")]
    _pinned: bool,
    #[serde(default)]
    download_only: bool,
    /// What `bootc upgrade --check` last saw, as bootc cached it.
    #[serde(default)]
    cached_update: Option<serde_json::Value>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Image {
    image: ImageReference,
    version: Option<String>,
    #[serde(default)]
    image_digest: Option<String>,
    #[serde(default)]
    timestamp: Option<String>,
}
#[derive(Debug, Deserialize)]
struct ImageReference { image: String }

impl From<Entry> for Deployment {
    fn from(entry: Entry) -> Self {
        let (version, image) = match entry.image {
            Some(image) => (image.version.filter(|v| !v.trim().is_empty()), Some(image.image.image)),
            None => (None, None),
        };
        Self { version, image, download_only: entry.download_only }
    }
}

/// Invalid, unsupported or non-bootc output is an error, never "up to date".
/// Cached update metadata alone does not represent a staged deployment.
/// Where nizho-bootc-status.service publishes `bootc status` for unprivileged readers.
pub const PUBLISHED: &str = "/run/nizho/bootc-status.json";

/// Where nizho-image-ref-check.service leaves its warning when this computer follows an image
/// other than Nizho's published one. The file is absent when there is nothing to warn about.
pub const IMAGE_REF_WARNING: &str = "/run/nizho/image-ref-warning";

/// The warning to show, or None. The file is written by root and shown as plain text.
pub fn read_image_ref_warning() -> Option<String> {
    warning_in(IMAGE_REF_WARNING)
}

fn warning_in(file: &str) -> Option<String> {
    warning_text(std::fs::read_to_string(file).ok().as_deref())
}

/// Where nizho-update-trust.service writes that updates are not known to need a signature.
pub const UPDATE_TRUST_WARNING: &str = "/run/nizho/update-trust-warning";

/// Where nizho-update-gate says that the daily download could not even be started. Gone after a run that did start.
pub const UPDATE_NOT_STARTED: &str = "/run/nizho/update-not-started";

/// The warnings of the start checks and of the daily download, one under the other.
pub fn read_warnings() -> Option<String> {
    let trust = std::fs::read_to_string(UPDATE_TRUST_WARNING).ok();
    let all: Vec<String> = [read_image_ref_warning(), trust_warning(trust.as_deref()), warning_in(UPDATE_NOT_STARTED)].into_iter().flatten().collect();
    (!all.is_empty()).then(|| all.join("\n\n"))
}

/// Only what was found and can be put right: no signature is asked for, or a piece the check needs is missing.
/// "Could not tell" stays in the journal, and another image has its own warning.
pub fn trust_warning(contents: Option<&str>) -> Option<String> {
    warning_text(contents.filter(|text| text.contains("To put Nizho's rule back: ")))
}

/// Trimmed and capped; an absent, empty or blank file is no warning.
pub fn warning_text(contents: Option<&str>) -> Option<String> {
    const MAX_CHARS: usize = 600;
    let text = contents?.trim();
    (!text.is_empty()).then(|| text.chars().take(MAX_CHARS).collect())
}

/// Where nizho-upgrade records an update that did not finish starting.
pub const UPDATE_RECORD: &str = "/var/lib/nizho-update/record.json";

/// The version that did not finish starting: when it was built, and its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub digest: String,
    pub built: Option<String>,
    pub version: Option<String>,
    /// One of Nizho's checks failed. If not, the start may also only have been cut off.
    pub check_failed: bool,
}

pub fn parse_failed(json: &str) -> Option<Failed> {
    let record: serde_json::Value = serde_json::from_str(json).ok()?;
    let failed = record.get("failed")?.as_object()?;
    let text = |key: &str| failed.get(key).and_then(|v| v.as_str()).filter(|v| !v.is_empty()).map(String::from);
    let check_failed = failed.get("check_failed").and_then(|v| v.as_bool()) == Some(true);
    Some(Failed { digest: text("digest")?, built: text("built"), version: text("version"), check_failed })
}

fn read_record() -> Option<String> {
    let path = std::env::var_os("NIZHO_UPDATE_RECORD").filter(|p| !p.is_empty()).map(std::path::PathBuf::from)
        .unwrap_or_else(|| UPDATE_RECORD.into());
    std::fs::read_to_string(path).ok()
}

/// Read without privileges. NIZHO_UPDATE_RECORD names another file for tests and previews.
pub fn read_failed() -> Option<Failed> {
    parse_failed(&read_record()?)
}

/// The version the person went back from, in the same record ("left"). Nizho does not download it again by itself
/// until a newer one comes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    pub digest: String,
    pub built: Option<String>,
    pub version: Option<String>,
    /// When the person went back.
    pub since: Option<String>,
    /// That was in this start of the computer: chosen, and the restart has not come yet.
    pub this_start: bool,
    /// It was not left here but when the computer started.
    pub how: Option<How>,
}

/// How the earlier version came to start instead of the newer one, as far as GRUB's notes tell (system/nizho-upgrade).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// Its line was chosen in the start menu.
    Menu,
    /// That, or the newer one could not start: GRUB could not load it, or it is not known what happened before greenboot.
    Unclear,
}

pub fn parse_left(json: &str) -> Option<Left> {
    parse_left_at(json, None)
}

/// `start`: the boot id of this start, to compare with the one the choice was made in.
pub fn parse_left_at(json: &str, start: Option<&str>) -> Option<Left> {
    let record: serde_json::Value = serde_json::from_str(json).ok()?;
    let left = record.get("left")?.as_object()?;
    let text = |key: &str| left.get(key).and_then(|v| v.as_str()).filter(|v| !v.is_empty()).map(String::from);
    let this_start = start.is_some_and(|start| text("boot").as_deref() == Some(start));
    let how = match text("how").as_deref() {
        Some("menu") => Some(How::Menu),
        Some(_) => Some(How::Unclear),
        None => None,
    };
    Some(Left { digest: text("digest")?, built: text("built"), version: text("version"), since: text("since"), this_start, how })
}

pub fn read_left() -> Option<Left> {
    let start = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok();
    parse_left_at(&read_record()?, start.as_deref().map(str::trim))
}

/// What to say when an update waited for the restart and the version from before still runs after it.
pub const LOST: &str = "The last update was not applied at the restart. You still have the version you had before. \
    Download it again and restart when it is ready.";

/// The version in use when nizho-upgrade noted that ("lost" in its record).
pub fn parse_lost(json: &str) -> Option<String> {
    let record: serde_json::Value = serde_json::from_str(json).ok()?;
    let lost = record.get("lost")?;
    lost.get("digest")?.as_str()?;
    lost.get("over")?.as_str().map(String::from)
}

/// Whether that is still so: the same version runs, and nothing waits for a restart.
pub fn is_lost(status: &UpdateStatus, over: Option<&str>) -> bool {
    over.is_some() && status.running_digest.as_deref() == over && !status.restart_needed && status.staged.is_none()
}

pub fn read_lost() -> Option<String> {
    parse_lost(&read_record()?)
}

/// Where the status is read from: PUBLISHED, or the file named by NIZHO_BOOTC_STATUS (tests and
/// previews only; the app runs unprivileged and only reads it).
fn published_path() -> std::path::PathBuf {
    std::env::var_os("NIZHO_BOOTC_STATUS").filter(|p| !p.is_empty()).map(Into::into).unwrap_or_else(|| PUBLISHED.into())
}

/// Read the status published by nizho-bootc-status.service (no privileges needed).
pub fn read_published() -> Result<UpdateStatus, String> {
    read_published_timed().map(|(status, _)| status)
}

/// The published status together with the file time it was read with, so a caller that shows
/// "as of" a time shows the time of this very content, not of a file rewritten since.
pub fn read_published_timed() -> Result<(UpdateStatus, std::time::SystemTime), String> {
    read_published_at_timed(&published_path(), std::time::SystemTime::now())
}

// The publisher runs every hour on the clock (nizho-bootc-status.timer). A few minutes more for the timer's
// slack, not an indefinitely trusted snapshot after a failed publication.
const MAX_AGE: std::time::Duration = std::time::Duration::from_secs(3900);
#[cfg(test)]
fn read_published_at(path: &std::path::Path, now: std::time::SystemTime) -> Result<UpdateStatus, String> {
    read_published_at_timed(path, now).map(|(status, _)| status)
}

fn read_published_at_timed(path: &std::path::Path, now: std::time::SystemTime)
    -> Result<(UpdateStatus, std::time::SystemTime), String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| format!("update status unavailable ({e})"))?;
    let modified = file.metadata().and_then(|m| m.modified()).map_err(|e| e.to_string())?;
    let age = now.duration_since(modified).map_err(|_| "update status timestamp is in the future")?;
    if age >= MAX_AGE { return Err("update status is stale; the publisher has not refreshed it".into()); }
    let mut json = String::new();
    file.read_to_string(&mut json).map_err(|e| e.to_string())?;
    parse_status(&json).map(|status| (status, modified))
}

pub fn parse_status(json: &str) -> Result<UpdateStatus, String> {
    let host: Host = serde_json::from_str(json).map_err(|e| format!("Invalid bootc status: {e}"))?;
    if host.api_version != "org.containers.bootc/v1" || host.kind != "BootcHost" {
        return Err("Unsupported bootc status format".into());
    }
    let status = host.status;
    let booted = status.booted.ok_or("No booted bootc deployment")?;
    let digest = |value: &serde_json::Value| value.get("imageDigest").and_then(|d| d.as_str()).map(String::from);
    let running = booted.image.as_ref().and_then(|i| i.image_digest.clone());
    // Bootc keeps the last answer to a check; it is news only when it differs from what runs.
    let available = booted.cached_update.as_ref().and_then(digest)
        .filter(|d| running.as_ref().is_some_and(|running| running != d));
    let known = [Some(&booted), status.staged.as_ref()].into_iter().flatten()
        .filter_map(|e| e.image.as_ref()?.timestamp.as_deref())
        .chain(booted.cached_update.as_ref().and_then(|u| u.get("timestamp")?.as_str()));
    let newest_built = known.filter_map(seconds).max();
    let built = |entry: Option<&Entry>| entry.and_then(|e| e.image.as_ref()).and_then(|i| i.timestamp.clone());
    let (running_built, previous_built) = (built(Some(&booted)), built(status.rollback.as_ref()));
    let running_digest = running.clone();
    let running_place = booted.image.as_ref().map(|i| i.image.image.clone());
    let offered = booted.cached_update.clone();
    let installed: Deployment = booted.into();
    let rollback_queued = status.rollback_queued.unwrap_or(host.spec.boot_order.as_deref() == Some("rollback"));
    if rollback_queued && status.rollback.is_none() {
        return Err("Rollback queued without a rollback deployment".into());
    }
    let next = status.staged.as_ref().filter(|s| !s.download_only).or(status.rollback.as_ref().filter(|_| rollback_queued));
    let next_digest = next.and_then(|e| e.image.as_ref()).and_then(|i| i.image_digest.clone());
    let previous_digest = status.rollback.as_ref().and_then(|e| e.image.as_ref()).and_then(|i| i.image_digest.clone());
    let older = |built: Option<&str>| match (built.and_then(seconds), running_built.as_deref().and_then(seconds)) {
        (Some(built), Some(running)) => built < running,
        _ => false,
    };
    // One from another place was chosen by hand with `bootc switch`.
    let place = |d: &Entry| d.image.as_ref().map(|i| i.image.image.clone());
    let waiting_built = status.staged.as_ref().filter(|s| !s.download_only && place(s) == running_place).and_then(|s| built(Some(s)));
    let older = match status.staged.as_ref() {
        Some(entry) => entry.image.as_ref().filter(|i| older(i.timestamp.as_deref()) && place(entry) == running_place)
            .map(|i| older_words(i.version.as_deref())),
        None => offered.filter(|o| available.is_some() && older(o.get("timestamp").and_then(|t| t.as_str())))
            .map(|o| older_words(o.get("version").and_then(|v| v.as_str()))),
    };
    let staged_digest = status.staged.as_ref().and_then(|e| e.image.as_ref()).and_then(|i| i.image_digest.clone());
    let mut staged: Option<Deployment> = status.staged.map(Into::into);
    // Two builds of one day have one number: then the number alone would look like the version in use.
    if let Some(version) = staged.as_mut().filter(|_| staged_digest != running_digest).and_then(|s| s.version.as_mut()) {
        if installed.version.as_ref() == Some(version) {
            version.push_str(", another build");
        }
    }
    let restart_needed = rollback_queued || staged.as_ref().is_some_and(|s| !s.download_only);
    Ok(UpdateStatus {
        installed, staged, restart_needed, rollback_queued,
        rollback_available: status.rollback.is_some() && !status.read_only,
        read_only: status.read_only,
        available,
        next_digest,
        previous_digest,
        newest_built,
        running_digest,
        running_built,
        previous_built,
        waiting_built,
        older,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    fn entry(version: Value) -> Value {
        json!({"image": {"image": {"image": "quay.io/example/nizho:latest", "transport": "registry"},
            "version": version, "imageDigest": "sha256:123", "timestamp": null},
            "incompatible": false, "pinned": false, "ostree": {"checksum": "123"}})
    }
    fn host() -> Value {
        json!({"apiVersion": "org.containers.bootc/v1", "kind": "BootcHost",
            "spec": {"bootOrder": "default"},
            "status": {"booted": entry(json!("44.1")), "staged": null, "rollback": null}})
    }
    fn parse(value: Value) -> UpdateStatus { parse_status(&value.to_string()).unwrap() }
    #[test]
    fn image_ref_warning_is_shown_only_when_the_file_has_text() {
        assert_eq!(warning_text(None), None);
        assert_eq!(warning_text(Some("")), None);
        assert_eq!(warning_text(Some(" \n\n")), None);
        let text = "This computer is not set to receive Nizho updates.\nsudo bootc switch ghcr.io/nizho-os/nizho:latest\n";
        assert_eq!(warning_text(Some(text)).as_deref(), Some(text.trim()));
        assert_eq!(warning_text(Some(&"x".repeat(5000))).unwrap().chars().count(), 600);
    }
    #[test]
    fn a_missing_signature_rule_is_shown_and_a_doubt_is_not() {
        let open = "No signature is asked for.\nTo look again: sudo x check\nTo put Nizho's rule back: sudo x repair\n";
        assert_eq!(trust_warning(Some(open)).as_deref(), Some(open.trim()));
        assert_eq!(trust_warning(Some("It could not be told.\nTo look again: sudo x check\n")), None);
        assert_eq!(trust_warning(None), None);
        let tool = include_str!("../../../system/nizho-update-trust");
        assert!(tool.contains(UPDATE_TRUST_WARNING) && tool.contains("To put Nizho's rule back: "));
        assert!(include_str!("main.rs").contains("status::read_warnings()"), "the window does not show it");
    }
    #[test]
    fn published_snapshot_expires_and_rejects_future_timestamps() {
        let path = std::env::temp_dir().join(format!("nizho-status-{}-{}.json", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::write(&path, host().to_string()).unwrap();
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        assert!(read_published_at(&path, modified).is_ok());
        assert!(read_published_at(&path, modified + MAX_AGE).is_err());
        assert!(read_published_at(&path, modified - std::time::Duration::from_secs(1)).is_err());
        std::fs::remove_file(&path).unwrap();
        assert!(read_published_at(&path, modified).is_err());
    }
    #[test]
    fn an_older_version_on_offer_or_waiting_is_said_to_be_older() {
        let words = "An older version is offered: 44.14. This can happen when an update was taken back.";
        let mut h = host();
        h["status"]["booted"]["image"]["timestamp"] = json!("2026-12-21T03:00:00Z");
        for (built, older) in [("2026-12-14T03:00:00Z", Some(words)), ("2026-12-28T03:00:00Z", None)] {
            h["status"]["staged"] = json!(null);
            h["status"]["booted"]["cachedUpdate"] = json!({"imageDigest": "sha256:2", "version": "44.14", "timestamp": built});
            let s = parse(h.clone());
            assert_eq!(s.older.as_deref(), older, "{built}");
            assert_eq!(next_step(&s, None, false), NextStep::Download, "it is the way back from a bad update");
            h["status"]["staged"] = entry(json!("44.14"));
            h["status"]["staged"]["image"]["timestamp"] = json!(built);
            assert_eq!(parse(h.clone()).older.as_deref(), older, "{built}");
            h["status"]["staged"]["image"]["image"]["image"] = json!("quay.io/example/other:latest");
            assert_eq!(parse(h.clone()).older, None, "chosen by hand");
        }
    }
    #[test]
    fn a_lost_update_is_said_only_while_the_version_from_before_runs_and_nothing_waits() {
        let over = parse_lost(r#"{"lost":{"digest":"sha256:456","version":"44.2","over":"sha256:123"}}"#);
        assert_eq!(over.as_deref(), Some("sha256:123"));
        for damaged in ["", "{}", r#"{"lost":"sha256:1"}"#, r#"{"lost":{"digest":"sha256:1"}}"#, r#"{"lost":{"over":"sha256:1"}}"#] {
            assert_eq!(parse_lost(damaged), None, "{damaged}");
        }
        let mut h = host();
        h["status"]["booted"]["image"]["imageDigest"] = json!("sha256:123");
        h["status"]["staged"] = json!(null);
        assert!(is_lost(&parse(h.clone()), over.as_deref()));
        assert!(!is_lost(&parse(h.clone()), None));
        assert!(!is_lost(&parse(h.clone()), Some("sha256:9")));
        h["status"]["staged"] = entry(json!("44.2"));
        assert!(!is_lost(&parse(h), over.as_deref()));
    }
    #[test]
    fn two_builds_with_one_number_do_not_look_the_same() {
        let mut h = host();
        h["status"]["staged"] = entry(json!("44.1"));
        assert_eq!(parse(h.clone()).staged.unwrap().version.as_deref(), Some("44.1"));
        h["status"]["staged"]["image"]["imageDigest"] = json!("sha256:456");
        assert_eq!(parse(h.clone()).staged.unwrap().version.as_deref(), Some("44.1, another build"));
        h["status"]["staged"]["image"]["version"] = json!("44.2");
        assert_eq!(parse(h).staged.unwrap().version.as_deref(), Some("44.2"));
    }
    #[test]
    fn installed_version_is_metadata_not_tag_and_no_update_is_inferred() {
        let s = parse(host());
        assert_eq!(s.installed.version.as_deref(), Some("44.1"));
        assert!(!s.restart_needed);
        assert!(!s.rollback_available);
        assert!(s.staged.is_none());
    }
    #[test]
    fn staged_update_and_previous_deployment() {
        let mut v = host();
        v["status"]["staged"] = entry(json!("44.2"));
        v["status"]["rollback"] = entry(json!("44.0"));
        let s = parse(v);
        assert_eq!(s.staged.unwrap().version.as_deref(), Some("44.2"));
        assert!(s.restart_needed && s.rollback_available);
    }
    #[test]
    fn download_only_is_staged_but_not_ready_for_restart() {
        let mut v = host();
        v["status"]["staged"] = entry(json!("44.2"));
        v["status"]["staged"]["downloadOnly"] = json!(true);
        let s = parse(v);
        assert!(s.staged.unwrap().download_only);
        assert!(!s.restart_needed);
    }
    #[test]
    fn queued_rollback_requires_restart_without_staged_update() {
        for status_flag in [false, true] {
            let mut v = host();
            v["status"]["rollback"] = entry(json!("44.0"));
            if status_flag { v["status"]["rollbackQueued"] = json!(true); }
            else { v["spec"]["bootOrder"] = json!("rollback"); }
            let s = parse(v);
            assert!(s.rollback_queued && s.restart_needed);
        }
    }
    #[test]
    fn read_only_media_cannot_queue_rollback() {
        let mut v = host();
        v["status"]["rollback"] = entry(json!("44.0"));
        v["status"]["readOnly"] = json!(true);
        let s = parse(v);
        assert!(s.read_only);
        assert!(!s.rollback_available);
    }
    #[test]
    fn missing_version_and_cached_update_are_not_invented_status() {
        let mut v = host();
        v["status"]["booted"]["image"]["version"] = Value::Null;
        v["status"]["booted"]["cachedUpdate"] = entry(json!("99"))["image"].clone();
        let s = parse(v);
        assert!(s.installed.version.is_none());
        assert!(s.staged.is_none());
        assert!(!s.restart_needed);
    }
    #[test]
    fn malformed_unknown_or_unbooted_input_stays_unknown() {
        for bad in ["", "{}", "null", "{\"status\":{}}"] { assert!(parse_status(bad).is_err()); }
        for (path, value) in [("/apiVersion", json!("org.containers.bootc/v2")),
            ("/status/booted", Value::Null), ("/status/staged", json!({})),
            ("/status/staged", json!(false))] {
            let mut v = host();
            *v.pointer_mut(path).unwrap() = value;
            assert!(parse_status(&v.to_string()).is_err(), "{path}");
        }
        let mut v = host();
        v["status"]["rollbackQueued"] = json!(true);
        assert!(parse_status(&v.to_string()).is_err());
    }
    #[test]
    fn only_a_record_with_a_failed_image_is_reported() {
        assert_eq!(parse_failed(""), None);
        assert_eq!(parse_failed("{}"), None);
        assert_eq!(parse_failed(&json!({"pending": {"digest": "sha256:1"}}).to_string()), None);
        assert_eq!(parse_failed(&json!({"failed": {"version": "44.2"}}).to_string()), None);
        let record = json!({"failed": {"digest": "sha256:1", "version": "44.2", "built": "2026-12-21T03:00:00Z"}});
        assert_eq!(parse_failed(&record.to_string()), Some(Failed { digest: record["failed"]["digest"].as_str().unwrap().into(), built: Some("2026-12-21T03:00:00Z".into()), version: Some("44.2".into()), check_failed: false }));
        // A version that is only to be tried once more is not held back, so the page does not name it.
        assert_eq!(parse_failed(&json!({"again": record["failed"]}).to_string()), None);
        let checked = json!({"failed": {"digest": "sha256:1", "check_failed": true}});
        assert!(parse_failed(&checked.to_string()).unwrap().check_failed);
    }
    #[test]
    fn unknown_additional_fields_are_forward_compatible() {
        let mut v = host();
        v["status"]["futureField"] = json!({"anything": true});
        assert_eq!(parse(v), parse(host()));
    }

    #[test]
    fn a_status_from_the_hourly_publisher_is_still_read_just_before_the_next() {
        assert!(MAX_AGE > std::time::Duration::from_secs(3600 + 60) && MAX_AGE < std::time::Duration::from_secs(2 * 3600));
        let timer = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../system/systemd/nizho-bootc-status.timer")).expect("the timer");
        // On the clock: a timer that counts from the last run stands still during sleep, and the status
        // was then too old for up to an hour after waking.
        assert!(timer.lines().any(|l| l == "OnCalendar=hourly"));
        assert!(!timer.contains("\nOnUnitActiveSec="));
    }
    fn waiting() -> Value {
        let mut v = host();
        v["status"]["staged"] = entry(json!("44.2"));
        v
    }
    fn offered(digest: &str) -> Value {
        let mut v = host();
        v["status"]["booted"]["cachedUpdate"] = entry(json!("44.3"))["image"].clone();
        v["status"]["booted"]["cachedUpdate"]["imageDigest"] = json!(digest);
        v
    }
    #[test]
    fn a_downloaded_update_makes_restart_the_next_step() {
        assert_eq!(next_step(&parse(waiting()), None, false), NextStep::Restart);
        assert_eq!(next_step(&parse(waiting()), None, true), NextStep::Restart);
        // Downloaded but not set to take over: a restart would not apply it.
        let mut only = waiting();
        only["status"]["staged"]["downloadOnly"] = json!(true);
        assert_eq!(next_step(&parse(only), None, false), NextStep::Download);
    }
    #[test]
    fn an_offered_update_makes_download_the_next_step() {
        assert_eq!(next_step(&parse(offered("sha256:999")), None, false), NextStep::Download);
        assert_eq!(next_step(&parse(host()), None, true), NextStep::Download);
        // The one that did not finish starting is not pushed forward again.
        let failed = parse_failed(r#"{"failed":{"digest":"sha256:999"}}"#).unwrap();
        assert_eq!(next_step(&parse(offered("sha256:999")), Some(&failed), false), NextStep::Check);
    }
    #[test]
    fn otherwise_checking_is_the_next_step() {
        assert_eq!(next_step(&parse(host()), None, false), NextStep::Check);
        // What was cached is what already runs.
        assert_eq!(next_step(&parse(offered("sha256:123")), None, false), NextStep::Check);
        assert_eq!([NextStep::Restart, NextStep::Download, NextStep::Check].map(NextStep::words),
                   ["Restart now", "Download update", "Check for updates"]);
    }
    /// Booted, plus a staged or queued-rollback entry with its own digest.
    fn next_is(slot: &str, digest: &str) -> Value {
        let mut v = host();
        v["status"][slot] = entry(json!("44.9"));
        v["status"][slot]["image"]["imageDigest"] = json!(digest);
        if slot == "rollback" {
            v["status"]["rollbackQueued"] = json!(true);
        }
        v
    }
    #[test]
    fn the_version_that_failed_is_never_what_a_restart_is_offered_for() {
        let failed = parse_failed(r#"{"failed":{"digest":"sha256:bad"}}"#).unwrap();
        for slot in ["rollback", "staged"] {
            let status = parse(next_is(slot, "sha256:bad"));
            assert!(status.restart_needed, "{slot}");
            assert_eq!(next_step(&status, Some(&failed), false), NextStep::Check, "{slot}");
            assert_eq!(next_step(&parse(next_is(slot, "sha256:good")), Some(&failed), false), NextStep::Restart, "{slot}");
        }
    }
    #[test]
    fn a_previous_version_that_failed_is_named_as_such() {
        let failed = parse_failed(r#"{"failed":{"digest":"sha256:bad"}}"#).unwrap();
        let words = |digest: &str, queued: bool, failed: Option<&Failed>| {
            let mut v = next_is("rollback", digest);
            v["status"]["rollbackQueued"] = json!(queued);
            previous_words(&parse(v), failed)
        };
        assert_eq!(words("sha256:good", false, Some(&failed)), "Available");
        assert_eq!(words("sha256:bad", false, None), "Available");
        assert!(words("sha256:bad", false, Some(&failed)).ends_with("did not finish starting"));
        assert_eq!(words("sha256:good", true, Some(&failed)), "Selected for the next restart");
        assert!(words("sha256:bad", true, Some(&failed)).contains("did not finish starting"));
        assert_eq!(previous_words(&parse(host()), Some(&failed)), "None on this computer yet");
    }
    /// Two versions on the computer, built on these days of December 2026. `other_starts`: bootc's rollbackQueued.
    fn two(running: (&str, u32), other: (&str, u32), other_starts: bool) -> Value {
        let mut v = host();
        v["status"]["rollback"] = entry(json!("44.0"));
        for (slot, (digest, day)) in [("booted", running), ("rollback", other)] {
            v["status"][slot]["image"]["imageDigest"] = json!(digest);
            v["status"][slot]["image"]["timestamp"] = json!(format!("2026-12-{day}T03:00:00Z"));
        }
        v["status"]["rollbackQueued"] = json!(other_starts);
        v
    }
    fn left() -> Left {
        parse_left(r#"{"left":{"digest":"sha256:new","version":"44.2","built":"2026-12-21T03:00:00Z","since":"2026-12-27T08:00:00Z"}}"#).unwrap()
    }
    #[test]
    fn after_the_older_line_of_the_start_menu_the_page_says_which_version_starts_next() {
        // bootc 1.17.6, status.rs: rollback_queued = rollback.index() < booted.index(). The newer one is first.
        let status = parse(two(("sha256:old", 14), ("sha256:new", 21), true));
        assert!(status.rollback_queued && status.other_is_newer());
        let state = back(&status, None).unwrap();
        assert_eq!(state, Back::OtherStartsNext { chosen: false });
        assert_eq!(state.button(), Some("Keep this version"));
        assert_eq!(back_words(&status, &state), "The version in use, built on 14 December 2026, is not the one that starts next. \
            A restart starts the version built on 21 December 2026.");
        assert_eq!(previous_words(&status, None), "It is the newer one, and it starts at the next restart");
        assert_eq!(other_starts_words(&status), "The newer version starts after a restart");
        // Without the days it is still said.
        let mut plain = two(("sha256:old", 14), ("sha256:new", 21), true);
        plain["status"]["booted"]["image"]["timestamp"] = json!(null);
        let status = parse(plain);
        assert_eq!(back_words(&status, &state), "The version in use is not the one that starts next. A restart starts the other version on this computer.");
        assert_eq!(previous_words(&status, None), "Selected for the next restart");
    }
    #[test]
    fn after_the_button_the_page_shows_what_was_chosen_until_the_restart() {
        let status = parse(two(("sha256:new", 21), ("sha256:old", 14), true));
        let record = r#"{"left":{"digest":"sha256:new","boot":"this-start"}}"#;
        let state = back(&status, parse_left_at(record, Some("this-start")).as_ref()).unwrap();
        assert_eq!(state, Back::OtherStartsNext { chosen: true });
        // In a later start the same picture is a look at the left version from the start menu: nothing was chosen here.
        assert!(status.running_is_newer() && !status.other_is_newer());
        for later in [parse_left_at(record, Some("a-later-start")), parse_left_at(record, None), Some(left())] {
            assert_eq!(back(&status, later.as_ref()), Some(Back::OtherStartsNext { chosen: false }));
        }
        assert_eq!(back_words(&status, &state), "The version in use, built on 21 December 2026, is not the one that starts next. \
            A restart starts the version built on 14 December 2026. You chose that here.");
        assert_eq!(previous_words_with(&status, None, Some(&left())), "Selected for the next restart");
        assert_eq!(other_starts_words(&status), "The previous version starts after a restart");
    }
    #[test]
    fn a_version_the_person_went_back_from_is_shown_as_held_back() {
        let status = parse(two(("sha256:old", 14), ("sha256:new", 21), false));
        let state = back(&status, Some(&left())).unwrap();
        assert_eq!(state, Back::Held { left: left(), can_return: true });
        assert_eq!(state.button(), Some("Use it again"));
        assert_eq!(back_words(&status, &state), "On 27 December 2026 you went back from the version built on 21 December 2026. \
            It is held back until a newer one comes. Until then its fixes are missing here.");
        assert_eq!(previous_words_with(&status, None, Some(&left())), "Available. You went back from it");
        assert_eq!(previous_words(&status, None), "Available. It is newer than the one in use");
        // Going back is not the way to the newer one, with or without the record.
        assert!(!can_go_back(&status, Some(&left())) && !can_go_back(&status, None));
        assert!(can_go_back(&parse(two(("sha256:new", 21), ("sha256:old", 14), false)), None));
        assert!(!can_go_back(&parse(two(("sha256:new", 21), ("sha256:old", 14), true)), Some(&left())));
        assert!(!can_go_back(&parse(host()), None));
        assert_eq!(back(&status, None), None);
        // Not on this computer and not seen on offer: nothing to press, and the way to find out.
        let mut alone = two(("sha256:old", 14), ("sha256:older", 7), false);
        let state = back(&parse(alone.clone()), Some(&left())).unwrap();
        assert_eq!(state.button(), None);
        assert!(back_words(&status, &state).ends_with("It is held back until a newer one comes. Until then its fixes are missing here. To see if it is still offered, choose Check for updates."));
        // The last check saw it: it can be taken again, and it is not pushed forward as an update.
        alone["status"]["booted"]["cachedUpdate"] = json!({"imageDigest": "sha256:new", "version": "44.2"});
        let status = parse(alone);
        assert_eq!(back(&status, Some(&left())).unwrap().button(), Some("Use it again"));
        assert_eq!(next_step(&status, None, false), NextStep::Download);
        assert_eq!(next_step_with(&status, None, Some(&left()), false), NextStep::Check);
        assert_eq!(next_step_with(&status, None, None, false), NextStep::Download);
    }
    /// What the record holds after the start menu.
    fn left_at_start(how: &str) -> Left {
        parse_left(&json!({"left": {"digest": "sha256:new", "version": "44.2", "built": "2026-12-21T03:00:00Z", "boot": "x", "how": how}}).to_string()).unwrap()
    }
    #[test]
    fn a_choice_in_the_start_menu_is_told_as_far_as_it_is_known() {
        let status = parse(two(("sha256:old", 14), ("sha256:new", 21), false));
        let told = |status: &UpdateStatus, how: &str| {
            let state = back(status, Some(&left_at_start(how))).unwrap();
            (state.button(), back_words(status, &state))
        };
        assert_eq!(told(&status, "menu"), (Some("Use it again"), "This version was chosen in the start menu instead of the version built on \
            21 December 2026. This one starts from now on, and the other one is held back until a newer one comes. Until then its fixes are missing here.".into()));
        assert_eq!(told(&status, "unclear"), (Some("Use it again"), "This version started instead of the version built on 21 December 2026. \
            It was chosen in the start menu, or the other one could not start: Nizho can't tell which. \
            This one starts from now on, and the other one is held back until a newer one comes. Until then its fixes are missing here.".into()));
        assert_eq!(previous_words_with(&status, None, Some(&left_at_start("unclear"))), "Available. It is held back until a newer one comes");
        // A word from a later Nizho claims nothing.
        assert_eq!(left_at_start("something else").how, Some(How::Unclear));
        assert_eq!(left().how, None);
        // Not made the first one yet: that comes first, and it is the truth.
        let before = parse(two(("sha256:old", 14), ("sha256:new", 21), true));
        assert!(told(&before, "menu").1.ends_with("A restart starts the version built on 21 December 2026."));
        // A newer one was downloaded meanwhile. bootc still says that the other one is queued, but ostree puts this one first.
        let mut v = two(("sha256:old", 14), ("sha256:new", 21), true);
        v["status"]["staged"] = entry(json!("44.3"));
        v["status"]["staged"]["image"]["imageDigest"] = json!("sha256:newer");
        let status = parse(v);
        assert_eq!(status.next_digest.as_deref(), Some("sha256:newer"));
        assert_eq!(told(&status, "menu"), (None, "This version was chosen in the start menu instead of the version built on 21 December 2026. \
            That one is skipped now: another version is downloaded and takes over when you restart. Its fixes are missing here.".into()));
        assert!(!previous_words_with(&status, None, None).contains("next restart"));
    }
    #[test]
    fn two_versions_built_on_one_day_are_told_apart_by_the_time() {
        // The virtual machine of 29 December: both sentences named 28 December.
        let mut v = two(("sha256:old", 28), ("sha256:new", 28), true);
        v["status"]["booted"]["image"]["timestamp"] = json!("2026-12-28T11:02:09Z");
        v["status"]["rollback"]["image"]["timestamp"] = json!("2026-12-28T18:30:15Z");
        let status = parse(v);
        assert_eq!(back_words(&status, &back(&status, None).unwrap()), "The version in use, built on 28 December 2026 at 11:02 UTC, is not the \
            one that starts next. A restart starts the version built on 28 December 2026 at 18:30 UTC.");
    }
    #[test]
    fn missing_fixes_are_named_only_when_the_days_prove_it() {
        const UNTIL: &str = " Until then its fixes are missing here.";
        let words = |v: Value| {
            let status = parse(v);
            back_words(&status, &back(&status, Some(&left())).unwrap())
        };
        // The one in use is the newer one (an update can be put back to an older version), or a day is not known.
        assert!(!words(two(("sha256:old", 28), ("sha256:new", 21), false)).contains("fixes"));
        let mut plain = two(("sha256:old", 14), ("sha256:new", 21), false);
        plain["status"]["booted"]["image"]["timestamp"] = json!(null);
        assert!(!words(plain).contains("fixes"));
        // One that waits ends it at the restart, unless it is older than the left one, or of an unknown day.
        let waiting = |day: Value| {
            let mut v = two(("sha256:old", 14), ("sha256:new", 21), false);
            v["status"]["staged"] = v["status"]["booted"].clone();
            v["status"]["staged"]["image"]["imageDigest"] = json!("sha256:newer");
            v["status"]["staged"]["image"]["timestamp"] = day;
            words(v)
        };
        assert!(waiting(json!("2026-12-28T03:00:00Z")).ends_with(&format!("takes over when you restart.{UNTIL}")));
        for day in [json!("2026-12-17T03:00:00Z"), json!(null)] {
            assert!(waiting(day).ends_with(&format!("takes over when you restart.{MISSING}")));
        }
    }
    #[test]
    fn a_held_version_is_skipped_once_a_newer_one_is_downloaded() {
        let mut v = two(("sha256:old", 14), ("sha256:new", 21), false);
        v["status"]["staged"] = entry(json!("44.3"));
        v["status"]["staged"]["image"]["imageDigest"] = json!("sha256:newer");
        let status = parse(v.clone());
        let state = back(&status, Some(&left())).unwrap();
        assert_eq!(state, Back::Skipped(left()));
        assert_eq!(state.button(), None);
        assert_eq!(back_words(&status, &state), "On 27 December 2026 you went back from the version built on 21 December 2026. \
            It is skipped now: another version is downloaded and takes over when you restart. Its fixes are missing here.");
        assert_eq!(next_step_with(&status, None, Some(&left()), false), NextStep::Restart);
        // Downloaded again by hand, or in use again: there is nothing left to say.
        v["status"]["staged"]["image"]["imageDigest"] = json!("sha256:new");
        assert_eq!(back(&parse(v), Some(&left())), None);
        assert_eq!(back(&parse(two(("sha256:new", 21), ("sha256:old", 14), false)), Some(&left())), None);
    }
    #[test]
    fn a_hold_is_read_from_the_same_record_and_damage_is_no_hold() {
        assert_eq!(parse_left("{}"), None);
        assert_eq!(parse_left(r#"{"left":{"version":"1"}}"#), None);
        assert_eq!(parse_left(r#"{"left":"sha256:1"}"#), None);
        let both = r#"{"failed":{"digest":"sha256:1"},"left":{"digest":"sha256:2"}}"#;
        assert_eq!(parse_failed(both).unwrap().digest, "sha256:1");
        let only = parse_left(both).unwrap();
        assert_eq!((only.digest.as_str(), &only.since), ("sha256:2", &None));
        let status = parse(two(("sha256:old", 14), ("sha256:2", 21), false));
        assert!(back_words(&status, &back(&status, Some(&only)).unwrap()).starts_with("You went back from a newer version. It is held back until"));
    }
    /// The running version, and one a check saw, built on these days.
    fn built(running: Value, seen: Value) -> UpdateStatus {
        let mut v = host();
        v["status"]["booted"]["image"]["timestamp"] = running;
        v["status"]["booted"]["cachedUpdate"] = json!({"timestamp": seen, "imageDigest": "sha256:9"});
        parse(v)
    }
    const DAY: i64 = 24 * 3600;
    /// A computer whose installer was built on 4 January and that knows of nothing newer.
    fn from_the_installer() -> (UpdateStatus, i64) {
        let status = built(json!("2027-01-04T04:17:29Z"), Value::Null);
        let day = status.newest_built.unwrap();
        (status, day)
    }
    fn looked(set_up: i64, last_run: Option<i64>, now: i64) -> Looked {
        Looked { set_up: Some(set_up), last_run, status_written: Some(now - 60) }
    }
    #[test]
    fn the_newest_version_it_knows_of_is_running_seen_or_downloaded() {
        let status = built(json!("2027-01-04T04:17:29Z"), json!("2027-01-11T04:17:29.5Z"));
        assert_eq!(status.newest_built, Some(1_799_641_049));
        let mut v = host();
        v["status"]["staged"] = entry(json!("44.2"));
        v["status"]["staged"]["image"]["timestamp"] = json!("2027-01-11T04:17:29Z");
        assert_eq!(parse(v).newest_built, Some(1_799_641_049));
    }
    #[test]
    fn a_new_install_from_an_old_installer_gets_its_three_weeks_to_look() {
        let (status, built) = from_the_installer();
        let set_up = built + 60 * DAY;
        for (after, want) in [(0, None), (3600, None), (15 * DAY, None), (21 * DAY, None),
                              (21 * DAY + 1, Some(Stopped::NeverLooked(set_up)))] {
            let now = set_up + after;
            assert_eq!(stopped(&status, looked(set_up, None, now), now), want, "{after} s after setup");
        }
        // It has looked: the version from the installer is old, and that is all there is.
        let now = set_up + DAY;
        assert_eq!(stopped(&status, looked(set_up, Some(now - 3600), now), now), Some(Stopped::NothingNew { built, days: 61 }));
        // Setup left no note: nothing is known about how long the computer has been here.
        assert_eq!(stopped(&status, Looked { status_written: Some(now), ..Looked::default() }, now), None);
    }
    #[test]
    fn a_run_the_status_does_not_show_yet_is_waited_for() {
        let (status, built) = from_the_installer();
        let now = built + 60 * DAY;
        for (written, want) in [(Some(now - 120), None), (None, None), (Some(now - 60), Some(Stopped::NothingNew { built, days: 60 }))] {
            let looked = Looked { set_up: Some(built), last_run: Some(now - 60), status_written: written };
            assert_eq!(stopped(&status, looked, now), want, "{written:?}");
        }
    }
    #[test]
    fn a_computer_that_was_off_for_a_month_is_told_when_it_last_looked_and_not_that_updates_stopped() {
        let (status, built) = from_the_installer();
        let last_run = built + 2 * DAY;
        let now = last_run + 30 * DAY;
        assert_eq!(stopped(&status, looked(built, Some(last_run), now), now), Some(Stopped::NotLooking(last_run)));
        // It looks again and finds this week's version.
        let fresh = Some(now - 3 * DAY);
        let status = UpdateStatus { newest_built: fresh, ..status };
        assert_eq!(stopped(&status, looked(built, Some(now), now + 120), now + 120), None);
        // Set up, then off for a month before it ever looked.
        assert_eq!(stopped(&status, looked(built, None, now), now), Some(Stopped::NeverLooked(built)));
    }
    #[test]
    fn a_wrong_clock_is_no_reason_to_warn() {
        let (status, built) = from_the_installer();
        // Behind now: everything it remembers lies ahead.
        for now in [0, built - DAY] {
            for last_run in [None, Some(built + DAY)] {
                assert_eq!(stopped(&status, looked(built, last_run, now), now), None, "{now} {last_run:?}");
            }
        }
        // Ahead or behind when the notes were written, right now: neither a time to come nor 1970 is believed.
        let now = built + 3 * DAY;
        for wrong in [now + 400 * DAY, 5000] {
            assert_eq!(stopped(&status, looked(built, Some(wrong), now), now), None, "last run {wrong}");
            assert_eq!(stopped(&status, looked(wrong, None, now), now), None, "set up {wrong}");
        }
    }
    #[test]
    fn it_does_not_go_silent_after_a_year() {
        let (status, built) = from_the_installer();
        for days in [365, 366, 11 * 366] {
            let now = built + days * DAY;
            assert_eq!(stopped(&status, looked(built, Some(now - 3600), now), now), Some(Stopped::NothingNew { built, days }));
        }
    }
    #[test]
    fn waiting_on_a_metered_network_is_not_called_a_fault() {
        let gate = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../system/nizho-update-gate")).expect("the script");
        assert!(gate.contains(&format!("METERED_AGE={} ", 14 * DAY)));
        let (status, built) = from_the_installer();
        for (since, want) in [(15 * DAY, false), (21 * DAY, false), (21 * DAY + 1, true)] {
            let (last_run, now) = (built + DAY, built + DAY + since);
            assert_eq!(stopped(&status, looked(built, Some(last_run), now), now) == Some(Stopped::NotLooking(last_run)), want, "{since}");
        }
    }
    #[test]
    fn it_warns_when_nothing_new_came_and_not_a_moment_early() {
        let (status, built) = from_the_installer();
        for (age, want) in [(15 * DAY, None), (30 * DAY - 1, None), (30 * DAY, Some(Stopped::NothingNew { built, days: 30 })),
                            (34 * DAY + 5, Some(Stopped::NothingNew { built, days: 34 }))] {
            let now = built + age;
            assert_eq!(stopped(&status, looked(built, Some(now - DAY), now), now), want);
        }
        let now = built + 60 * DAY;
        let stick = UpdateStatus { read_only: true, ..status };
        assert_eq!(stopped(&stick, looked(built, None, now), now), None, "the setup stick");
        for time in [json!("soon"), json!(5), Value::Null] {
            assert_eq!(super::tests::built(Value::Null, time).newest_built, None);
        }
    }
    #[test]
    fn setup_writes_the_note_that_is_read_here() {
        let apply = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../system/nizho-oobe-apply")).expect("the script");
        assert!(apply.contains(&format!("touch {SET_UP}")));
    }
    #[test]
    fn a_remembered_version_is_offered_only_when_both_digests_are_known() {
        let mut v = offered("sha256:999");
        v["status"]["booted"]["image"].as_object_mut().unwrap().remove("imageDigest");
        assert_eq!(parse(v.clone()).available, None);
        assert_eq!(next_step(&parse(v), None, false), NextStep::Check);
    }
}
