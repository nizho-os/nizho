//! Help and "Report a problem": both open a page of Nizho's GitHub project in the browser. A report
//! fills the new-issue page with a short template; the window shows the whole text first, and nothing
//! is opened until the user presses the button.

use std::path::Path;

pub const HELP_URL: &str = "https://github.com/nizho-os/nizho/tree/main/docs";
pub const ISSUES_URL: &str = "https://github.com/nizho-os/nizho/issues/new";

pub const HELP_TITLE: &str = "Help";
pub const HELP_SUBTITLE: &str = "Opens Nizho's guides on GitHub in your browser.";
pub const REPORT_TITLE: &str = "Report a problem";
pub const REPORT_SUBTITLE: &str = "Shows what would be sent before anything leaves this computer.";
pub const REPORT_INTRO: &str = "Open in browser fills in a new issue on Nizho's GitHub page with the text below. \
    Your browser sends that text to GitHub as it opens the page. It is published, for anyone to read, only when \
    you submit it there. You need a GitHub account.";
pub const REPORT_INCLUDE: &str = "Include the details about this computer";
pub const OPEN_FAILED: &str = "The browser could not be opened. Copy the text and paste it into a new issue at ";

/// What the template can say about the computer. Nothing here names the user or the computer.
#[derive(Default)]
pub struct Details {
    pub version: String,
    pub build: String,
    pub kernel: String,
    pub model: String,
}

/// One line of a system file: no control characters, at most 80 characters.
pub fn clean(text: &str) -> String {
    nizho_shell_common::plain_text(text.lines().next().unwrap_or("")).chars().take(80).collect::<String>().trim().to_string()
}

fn read(root: &Path, file: &str) -> String {
    clean(&std::fs::read_to_string(root.join(file)).unwrap_or_default())
}

/// Read the details under `root` ("/" on a real system). The serial number is never read.
pub fn details(root: &Path, build: Option<String>) -> Details {
    let vendor = read(root, "sys/class/dmi/id/sys_vendor");
    let product = read(root, "sys/class/dmi/id/product_name");
    Details {
        version: read(root, "usr/lib/nizho-release"),
        build: clean(build.as_deref().unwrap_or("")),
        kernel: read(root, "proc/sys/kernel/osrelease"),
        model: format!("{vendor} {product}").trim().to_string(),
    }
}

/// The text of the new issue. `details` is left out when the user unticks it.
pub fn body(details: Option<&Details>) -> String {
    let mut text = String::from("What happened:\n\n\nWhat you expected:\n\n\nSteps to make it happen again:\n\n");
    if let Some(d) = details {
        let or_unknown = |v: &str| if v.is_empty() { "unknown".to_string() } else { v.to_string() };
        text.push_str(&format!(
            "\nAbout this computer:\n- Nizho version: {}\n- System build: {}\n- Linux kernel: {}\n- Computer model: {}\n",
            or_unknown(&d.version), or_unknown(&d.build), or_unknown(&d.kernel), or_unknown(&d.model)));
    }
    text
}

/// The address that opens a new issue with `body` filled in.
pub fn issue_url(body: &str) -> String {
    let mut url = format!("{ISSUES_URL}?body=");
    for b in body.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => url.push(b as char),
            _ => url.push_str(&format!("%{b:02X}")),
        }
    }
    url
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_details_come_from_four_files_and_no_more() {
        let root = std::env::temp_dir().join(format!("nizho-help-{}", std::process::id()));
        let put = |file: &str, text: &str| {
            let p = root.join(file);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        put("usr/lib/nizho-release", "1.0\n");
        put("proc/sys/kernel/osrelease", "7.3.1\n");
        put("sys/class/dmi/id/sys_vendor", "Example\n");
        put("sys/class/dmi/id/product_name", "Book 14\n");
        put("sys/class/dmi/id/product_serial", "SECRET123\n");
        put("etc/hostname", "my-pc\n");
        let text = body(Some(&details(&root, Some("44.2".into()))));
        std::fs::remove_dir_all(&root).unwrap();
        for want in ["Nizho version: 1.0", "System build: 44.2", "Linux kernel: 7.3.1", "Computer model: Example Book 14"] {
            assert!(text.contains(want), "{want}");
        }
        assert!(!text.contains("SECRET123") && !text.contains("my-pc"));
    }

    #[test]
    fn missing_files_say_unknown() {
        let text = body(Some(&details(Path::new("/nonexistent-nizho-help"), None)));
        assert_eq!(text.matches(": unknown").count(), 4);
    }

    #[test]
    fn details_can_be_left_out() {
        assert!(!body(None).contains("About this computer"));
        assert!(body(None).contains("What happened"));
    }

    #[test]
    fn odd_text_is_cut_to_one_short_line() {
        assert_eq!(clean("a\u{7}b\nsecond"), "ab");
        assert_eq!(clean(&"x".repeat(500)).len(), 80);
    }

    #[test]
    fn the_address_carries_the_text_encoded() {
        assert_eq!(issue_url("a b\n#&é"), format!("{ISSUES_URL}?body=a%20b%0A%23%26%C3%A9"));
    }
}
