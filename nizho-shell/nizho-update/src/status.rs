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
    let did_not_start = failed.is_some_and(|f| status.previous_digest.as_deref() == Some(f.digest.as_str()));
    match (status.rollback_queued, status.rollback_available) {
        (true, _) if did_not_start => "Selected for the next restart, but it did not finish starting before",
        (true, _) => "Selected for the next restart",
        (false, false) => "None on this computer yet",
        (false, true) if did_not_start => "Available, but it did not finish starting",
        (false, true) => "Available",
    }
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
}

/// Why it looks as if updates do not reach this computer any more. The times are seconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// The computer was set up then, and the update service has not done its work once since.
    NeverLooked(i64),
    /// The update service last did its work then.
    NotLooking(i64),
    /// It works, but the newest version it knows is that old.
    NothingNew(i64),
}

/// What this computer knows about its own looking for updates. None is unknown.
#[derive(Debug, Clone, Copy, Default)]
pub struct Looked {
    pub set_up: Option<i64>,
    pub last_run: Option<i64>,
    /// When the update status was written. A run after that may have found something it does not show yet.
    pub status_written: Option<i64>,
}

/// A new version normally comes every week. After two weeks without one, or without looking for one, say so.
const TOO_LONG: i64 = 14 * 24 * 3600;

/// 1 January 2026, before there was a Nizho: a time before it comes from a clock that was wrong.
const FIRST_POSSIBLE: i64 = 1_767_225_600;

/// Decided on this computer from what it knows itself; nothing is sent anywhere. Unknown and impossible times are no
/// reason to warn, and a system that cannot be updated (the setup stick) is not behind.
/// The age of the version alone says nothing: an installer can be older than two weeks. It counts only after the update
/// service has looked, and until then the two weeks begin when the computer was set up.
pub fn stopped(status: &UpdateStatus, looked: Looked, now: i64) -> Option<Stopped> {
    if status.read_only {
        return None;
    }
    let old = |time: i64| now - time > TOO_LONG;
    let possible = |time: i64| (FIRST_POSSIBLE..=now).contains(&time);
    let Some(last_run) = looked.last_run else {
        return looked.set_up.filter(|t| possible(*t) && old(*t)).map(Stopped::NeverLooked);
    };
    if !possible(last_run) {
        return None;
    }
    if old(last_run) {
        return Some(Stopped::NotLooking(last_run));
    }
    let seen = looked.status_written.is_some_and(|written| written >= last_run);
    status.newest_built.filter(|t| seen && possible(*t) && old(*t)).map(Stopped::NothingNew)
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
    warning_text(std::fs::read_to_string(IMAGE_REF_WARNING).ok().as_deref())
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

/// Read without privileges. NIZHO_UPDATE_RECORD names another file for tests and previews.
pub fn read_failed() -> Option<Failed> {
    let path = std::env::var_os("NIZHO_UPDATE_RECORD").filter(|p| !p.is_empty()).map(std::path::PathBuf::from)
        .unwrap_or_else(|| UPDATE_RECORD.into());
    parse_failed(&std::fs::read_to_string(path).ok()?)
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
    let installed = booted.into();
    let rollback_queued = status.rollback_queued.unwrap_or(host.spec.boot_order.as_deref() == Some("rollback"));
    if rollback_queued && status.rollback.is_none() {
        return Err("Rollback queued without a rollback deployment".into());
    }
    let next = if rollback_queued { status.rollback.as_ref() } else { status.staged.as_ref().filter(|s| !s.download_only) };
    let next_digest = next.and_then(|e| e.image.as_ref()).and_then(|i| i.image_digest.clone());
    let previous_digest = status.rollback.as_ref().and_then(|e| e.image.as_ref()).and_then(|i| i.image_digest.clone());
    let staged: Option<Deployment> = status.staged.map(Into::into);
    let restart_needed = rollback_queued || staged.as_ref().is_some_and(|s| !s.download_only);
    Ok(UpdateStatus {
        installed, staged, restart_needed, rollback_queued,
        rollback_available: status.rollback.is_some() && !status.read_only,
        read_only: status.read_only,
        available,
        next_digest,
        previous_digest,
        newest_built,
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
    fn a_new_install_from_an_old_installer_gets_its_two_weeks_to_look() {
        let (status, built) = from_the_installer();
        let set_up = built + 60 * DAY;
        for (after, want) in [(0, None), (3600, None), (14 * DAY, None),
                              (14 * DAY + 1, Some(Stopped::NeverLooked(set_up)))] {
            let now = set_up + after;
            assert_eq!(stopped(&status, looked(set_up, None, now), now), want, "{after} s after setup");
        }
        // It has looked: the version from the installer is old, and that is all there is.
        let now = set_up + DAY;
        assert_eq!(stopped(&status, looked(set_up, Some(now - 3600), now), now), Some(Stopped::NothingNew(built)));
        // Setup left no note: nothing is known about how long the computer has been here.
        assert_eq!(stopped(&status, Looked { status_written: Some(now), ..Looked::default() }, now), None);
    }
    #[test]
    fn a_run_the_status_does_not_show_yet_is_waited_for() {
        let (status, built) = from_the_installer();
        let now = built + 60 * DAY;
        for (written, want) in [(Some(now - 120), None), (None, None), (Some(now - 60), Some(Stopped::NothingNew(built)))] {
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
    fn it_warns_when_nothing_new_came_and_not_a_moment_early() {
        let (status, built) = from_the_installer();
        for (age, want) in [(14 * DAY, None), (14 * DAY + 1, Some(Stopped::NothingNew(built)))] {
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
