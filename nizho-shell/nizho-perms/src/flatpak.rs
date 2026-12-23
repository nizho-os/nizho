//! The `flatpak` commands, each with a time limit. Every call blocks.

use std::process::Command;

fn flatpak(args: &[&str]) -> Result<String, String> {
    let out = Command::new("timeout")
        .args(["--kill-after=2", "15", "flatpak"]).args(args)
        .env("LC_ALL", "C").output().map_err(|e| e.to_string())?;
    if !out.status.success() { return Err(format!("Flatpak failed: {}", out.status)); }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

/// (id, name) of every installed app.
pub fn list_apps() -> Result<Vec<(String, String)>, String> {
    Ok(flatpak(&["list", "--app", "--columns=application,name"])?
        .lines().filter_map(|line| {
            let (id, name) = line.split_once('\t').unwrap_or((line, line));
            (!id.is_empty()).then(|| (id.to_owned(), name.to_owned()))
        }).collect())
}

/// Flatpak merges the manifest with system and user overrides here.
pub fn permissions_of(app_id: &str) -> Result<String, String> {
    flatpak(&["info", "--show-permissions", app_id])
}

/// The user's own changes for this one app; empty when there are none.
pub fn user_override(app_id: &str) -> Result<String, String> {
    flatpak(&["override", "--user", "--show", app_id])
}

/// One of the flags in `PERMS`, or None to drop the user's changes for this app.
pub fn change(app_id: &str, flag: Option<&str>) -> Result<(), String> {
    flatpak(&["override", "--user", flag.unwrap_or("--reset"), app_id]).map(|_| ())
}
