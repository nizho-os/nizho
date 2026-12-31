//! What an app can reach, in words, read from Flatpak's permission text. Settings names all of
//! it; the first window names the widest three and opens the rest.

/// What is said when the permission text could not be read, and when it names nothing here.
pub const UNREAD: &str = "Permissions not read";
pub const NOTHING: &str = "Nothing this page has a name for";

/// Every word [`names`] can give, the widest reach first.
pub const WIDEST: &[&str] = &[
    "can run programs outside its sandbox",
    "all files",
    "all home folders",
    "home folder",
    "all devices",
    "system services",
    "system files",
    "Documents folder",
    "Downloads folder",
    "Pictures folder",
    "Music folder",
    "Videos folder",
    "Desktop folder",
    "internet",
    "sound and microphone",
    "other files",
    "other devices",
    "input devices",
    "virtual machines (KVM)",
    "graphics",
    "shared memory",
];

/// The values of one `[Context]` key that are granted. A leading ! takes away, and
/// `if:name:condition` grants `name` unless the condition is never true.
fn granted<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let mut context = false;
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            context = line == "[Context]";
            continue;
        }
        let Some((name, values)) = line.split_once('=') else { continue };
        if !context || name.trim() != key {
            continue;
        }
        out.extend(values.split(';').map(str::trim).filter_map(|value| {
            if value.is_empty() || value.starts_with('!') {
                return None;
            }
            match value.splitn(3, ':').collect::<Vec<_>>()[..] {
                ["if", _, "false"] => None,
                ["if", name, _] => Some(name),
                _ => Some(value),
            }
        }));
    }
    out
}

/// Whether what was read lets the app start programs outside its sandbox: the whole session bus,
/// or permission to talk to Flatpak or systemd, which run programs on the host.
fn can_leave_sandbox(text: &str) -> bool {
    if granted(text, "sockets").contains(&"session-bus") {
        return true;
    }
    let mut session = false;
    text.lines().map(str::trim).any(|line| {
        if line.starts_with('[') {
            session = line == "[Session Bus Policy]";
            return false;
        }
        session && line.split_once('=').is_some_and(|(name, policy)| {
            matches!(name.trim(), "org.freedesktop.Flatpak" | "org.freedesktop.systemd1" | "org.freedesktop.*") && matches!(policy.trim(), "talk" | "own")
        })
    })
}

/// What `nizho` says after a grant that is made only under a condition.
pub const SOMETIMES: &str = "(only in some sessions)";

/// The words of [`names`] that are granted only under a condition. Flatpak writes `all;if:all:condition`: the
/// plain grant in front is there for its older versions, and the condition after it is the one that counts.
pub fn sometimes(text: &str) -> Vec<&'static str> {
    let always: Vec<String> = text.lines().map(|line| match line.split_once('=') {
        Some((key, values)) => {
            let values: Vec<&str> = values.split(';').map(str::trim).collect();
            let later = |at: usize, name: &str| values[at..].iter().any(|v| v.strip_prefix("if:").and_then(|c| c.split_once(':')).is_some_and(|(n, _)| n == name));
            let plain: Vec<&str> = values.iter().enumerate().filter(|(at, v)| !v.starts_with("if:") && !later(*at, v)).map(|(_, v)| *v).collect();
            format!("{key}={}", plain.join(";"))
        }
        None => line.to_string(),
    }).collect();
    let always = names(&always.join("\n"));
    names(text).into_iter().filter(|word| !always.contains(word)).collect()
}

/// The grants worth naming, each once.
pub fn names(text: &str) -> Vec<&'static str> {
    let mut names: Vec<&str> = Vec::new();
    if can_leave_sandbox(text) {
        names.push("can run programs outside its sandbox");
    }
    for path in granted(text, "filesystems") {
        let path = path.split(':').next().unwrap_or("");
        names.push(match path.trim_end_matches('/') {
            "" if path.starts_with('/') => "all files",
            "host" => "all files",
            "/home" | "/var/home" => "all home folders",
            "host-os" | "host-etc" => "system files",
            "home" | "~" => "home folder",
            "xdg-documents" => "Documents folder",
            "xdg-download" => "Downloads folder",
            "xdg-pictures" => "Pictures folder",
            "xdg-music" => "Music folder",
            "xdg-videos" => "Videos folder",
            "xdg-desktop" => "Desktop folder",
            _ => "other files",
        });
    }
    let sockets = granted(text, "sockets");
    if granted(text, "shared").contains(&"network") {
        names.push("internet");
    }
    if sockets.contains(&"pulseaudio") {
        // The audio server's socket carries recording too.
        names.push("sound and microphone");
    }
    for device in granted(text, "devices") {
        names.push(match device {
            "all" => "all devices",
            "dri" => "graphics",
            "input" => "input devices",
            "kvm" => "virtual machines (KVM)",
            "shm" => "shared memory",
            _ => "other devices",
        });
    }
    if sockets.contains(&"system-bus") {
        names.push("system services");
    }
    let mut seen = Vec::new();
    names.retain(|n| !seen.contains(n) && {
        seen.push(n);
        true
    });
    names
}

/// Whether something is granted that [`names`] has no word for. Devices and filesystems always
/// get one; the other sections listed here grant no access by themselves.
fn unnamed(text: &str) -> bool {
    let mut section = "";
    text.lines().map(str::trim).any(|line| {
        if line.starts_with('[') {
            section = line.trim_matches(['[', ']']);
            return false;
        }
        let Some((key, value)) = line.split_once('=') else { return false };
        let (key, value) = (key.trim(), value.trim());
        match section {
            "Context" => match key {
                "shared" | "sockets" => granted(text, key).iter().any(|v| !matches!(*v, "network" | "pulseaudio" | "session-bus" | "system-bus")),
                "devices" | "filesystems" | "persistent" | "unset-environment" => false,
                _ => !granted(text, key).is_empty(),
            },
            "Session Bus Policy" | "System Bus Policy" => value != "none",
            _ => {
                !value.is_empty()
                    && !["Application", "Runtime", "Environment", "Extension ", "ExtensionOf", "Extra Data", "Build", "X-"]
                        .iter()
                        .any(|quiet| section.starts_with(quiet))
            }
        }
    })
}

/// All words, the widest first, and whether something is granted that has no word; `Err` with the
/// sentence to show instead when there is nothing to list. `None` is a permission text that could not be read.
pub fn widest(permissions: Option<&str>) -> Result<(Vec<&'static str>, bool), &'static str> {
    let text = permissions.ok_or(UNREAD)?;
    let mut words = names(text);
    if words.is_empty() {
        return Err(NOTHING);
    }
    words.sort_by_key(|word| WIDEST.iter().position(|w| w == word));
    Ok((words, unnamed(text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grant_made_only_under_a_condition_is_marked() {
        assert_eq!(sometimes("[Context]\nshared=network;\nsockets=if:pulseaudio:has-wayland;\n"), ["sound and microphone"]);
        // The plain grant in front is for older Flatpak; one that comes after the condition counts.
        assert_eq!(sometimes("[Context]\ndevices=all;if:all:!has-input-device;\n"), ["all devices"]);
        assert_eq!(sometimes("[Context]\ndevices=if:all:!has-input-device;all;\n"), [""; 0]);
        assert_eq!(sometimes("[Context]\ndevices=all;dri;if:dri:has-wayland;\n"), ["graphics"]);
        assert_eq!(sometimes("[Context]\ndevices=if:all:false;\n"), [""; 0]);
    }

    // What Flathub stated for these two on 24 Dec 2026, shortened to the parts read here.
    const SIGNAL: &str = "[Context]\nshared=ipc;network;\nsockets=fallback-x11;pulseaudio;wayland;\n\
        devices=all;if:all:!has-input-device;dri;input;\n\n[Session Bus Policy]\norg.freedesktop.secrets=talk\n";
    const VLC: &str = "[Context]\nshared=ipc;network;\nsockets=pulseaudio;x11;\ndevices=all;\n\
        filesystems=xdg-config/kdeglobals:ro;host;xdg-run/gvfs;\n\n[Session Bus Policy]\norg.mpris.MediaPlayer2.vlc=own\n";

    const SHORTWAVE: &str = "[Application]\nname=de.haeckerfelix.Shortwave\n\n[Context]\nshared=ipc;network;\n\
        sockets=fallback-x11;pulseaudio;wayland;\ndevices=dri;\nfilesystems=xdg-music;xdg-run/gvfsd;\n\n\
        [Session Bus Policy]\norg.gtk.vfs.*=talk\n";

    #[test]
    fn the_widest_come_first_and_what_has_no_word_is_told() {
        assert_eq!(widest(Some(SIGNAL)), Ok((vec!["all devices", "internet", "sound and microphone", "input devices", "graphics"], true)));
        assert_eq!(widest(Some(VLC)), Ok((vec!["all files", "all devices", "internet", "sound and microphone", "other files"], true)));
        assert_eq!(widest(Some(SHORTWAVE)), Ok((vec!["Music folder", "internet", "sound and microphone", "other files", "graphics"], true)));
        assert_eq!(widest(Some("[Context]\nshared=network;\n")), Ok((vec!["internet"], false)));
    }

    #[test]
    fn a_grant_without_a_word_is_more_and_what_grants_nothing_is_not() {
        let internet = "[Context]\nshared=network;\n";
        for extra in ["sockets=x11;", "shared=ipc;", "features=devel;", "new-key=1", "[Session Bus Policy]\norg.example.A=see",
                      "[System Bus Policy]\norg.freedesktop.login1=talk", "[USB Devices]\nenumerable-devices=all;"] {
            assert_eq!(widest(Some(&format!("{internet}{extra}\n"))), Ok((vec!["internet"], true)), "{extra}");
        }
        for extra in ["sockets=!x11;if:x11:false;", "persistent=.x;", "unset-environment=A;", "[Session Bus Policy]\norg.example.A=none",
                      "[Environment]\nA=b", "[Extension org.x.Plugin]\ndirectory=p", "[X-DConf]\nmigrate-path=/a/"] {
            assert_eq!(widest(Some(&format!("{internet}{extra}\n"))), Ok((vec!["internet"], false)), "{extra}");
        }
        // Nothing with a word: the sentence, also when something without one is granted.
        assert_eq!(widest(Some("[Session Bus Policy]\norg.freedesktop.secrets=talk\n")), Err(NOTHING));
    }

    #[test]
    fn unread_and_nothing_are_said_in_words_and_never_as_an_empty_list() {
        assert_eq!(widest(None), Err("Permissions not read"));
        assert_eq!(widest(Some("[Context]\nsockets=wayland;\n")), Err("Nothing this page has a name for"));
        assert_eq!(widest(Some("")), Err("Nothing this page has a name for"));
    }

    #[test]
    fn a_condition_is_read_as_the_grant_it_is_about() {
        assert_eq!(names(SIGNAL), ["internet", "sound and microphone", "all devices", "graphics", "input devices"]);
        assert_eq!(names("[Context]\ndevices=!all;if:all:!has-input-device;\n"), ["all devices"]);
        assert_eq!(names("[Context]\ndevices=if:all:false;\nsockets=if:session-bus:false;\n"), [""; 0]);
    }

    #[test]
    fn every_word_has_its_place_in_the_order_and_every_place_a_word() {
        let everything = "[Context]\nshared=network;\nsockets=pulseaudio;system-bus;session-bus;\ndevices=all;dri;input;kvm;shm;usb;\n\
            filesystems=host;/home;home;host-etc;/mnt;xdg-documents;xdg-download;xdg-pictures;xdg-music;xdg-videos;xdg-desktop;\n";
        let (mut said, mut ordered) = (names(everything), WIDEST.to_vec());
        said.sort_unstable();
        ordered.sort_unstable();
        assert_eq!(said, ordered);
    }
}
