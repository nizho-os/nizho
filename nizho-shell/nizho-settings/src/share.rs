//! Wi-Fi, Share: the network in use as a code a phone can scan.
//! The password is asked for only when the person opens this page, comes back on
//! nmcli's output (never in its arguments), is not logged or written anywhere,
//! and is dropped with the code when the page closes.

use crate::parts;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{accessible::Property, AccessibleRole, Align, Orientation};
use qrcodegen::{QrCode, QrCodeEcc};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

/// A password. It cannot be printed by accident.
#[derive(Clone, PartialEq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: String) -> Secret {
        Secret(text)
    }
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Security {
    Open,
    /// WPA and WPA2 with one password.
    Wpa,
    /// WPA3 with one password.
    Sae,
}

impl Security {
    /// From NetworkManager's key-mgmt. None for company networks (a password
    /// for each person) and kinds a code cannot carry.
    pub fn offered(key_mgmt: &str) -> Option<Security> {
        match key_mgmt {
            "" | "owe" => Some(Security::Open),
            "wpa-psk" => Some(Security::Wpa),
            "sae" => Some(Security::Sae),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub uuid: String,
    pub name: String,
    pub security: Security,
    pub hidden: bool,
}

/// The text inside the code, in the form phones' cameras read.
pub fn code_text(network: &Network, password: Option<&str>) -> String {
    let escape = |text: &str| {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if matches!(c, '\\' | ';' | ',' | ':' | '"') {
                out.push('\\');
            }
            out.push(c);
        }
        out
    };
    let kind = match network.security {
        Security::Open => "nopass",
        Security::Wpa => "WPA",
        Security::Sae => "SAE",
    };
    let mut text = format!("WIFI:T:{kind};S:{};", escape(&network.name));
    if let Some(password) = password {
        text.push_str(&format!("P:{};", escape(password)));
    }
    if network.hidden {
        text.push_str("H:true;");
    }
    text.push(';');
    text
}

pub fn encode(text: &str) -> Result<QrCode, String> {
    QrCode::encode_text(text, QrCodeEcc::Medium).map_err(|_| "Too long to fit in a code".into())
}

pub trait Backend: Send + Sync {
    /// Reads the saved password of one connection. Blocks.
    fn password(&self, uuid: &str) -> Result<Secret, String>;
}

pub struct NetworkManager;

fn nmcli(args: &[&str]) -> Result<String, String> {
    let out = std::process::Command::new("timeout")
        .args(["--kill-after=2", "20", "nmcli"]).args(args)
        .env("LC_ALL", "C.UTF-8")
        .stdin(std::process::Stdio::null())
        .output().map_err(|_| "nmcli could not be run".to_string())?;
    if !out.status.success() {
        return Err("NetworkManager did not answer".into());
    }
    String::from_utf8(out.stdout).map_err(|_| "Unreadable answer".into())
}

impl Backend for NetworkManager {
    fn password(&self, uuid: &str) -> Result<Secret, String> {
        let mut text = nmcli(&["--show-secrets", "--escape", "no", "--get-values", "802-11-wireless-security.psk", "connection", "show", "uuid", uuid])?;
        // Only the line's end: spaces can be part of a password.
        if text.ends_with('\n') {
            text.pop();
        }
        if text.is_empty() {
            return Err("No saved password could be read".into());
        }
        Ok(Secret::new(text))
    }
}

/// The Wi-Fi in use, if a code can be made for it. Blocks. No secret is read.
pub fn current() -> Result<Option<Network>, String> {
    let active = nmcli(&["--terse", "--fields", "TYPE,UUID", "connection", "show", "--active"])?;
    let Some(uuid) = active.lines().find_map(|l| l.strip_prefix("802-11-wireless:")) else { return Ok(None) };
    let get = |field: &str| {
        nmcli(&["--escape", "no", "--get-values", field, "connection", "show", "uuid", uuid]).map(|mut t| {
            if t.ends_with('\n') {
                t.pop();
            }
            t
        })
    };
    let Some(security) = Security::offered(&get("802-11-wireless-security.key-mgmt")?) else { return Ok(None) };
    Ok(Some(Network { uuid: uuid.into(), name: get("802-11-wireless.ssid")?, security, hidden: get("802-11-wireless.hidden")? == "yes" }))
}

// ── the page ────────────────────────────────────────────────────────────────

/// The side of one square of the code, in pixels.
const SQUARE: i32 = 6;
/// White squares around the code, which readers need.
const QUIET: i32 = 4;

fn picture(code: &QrCode, name: &str) -> gtk4::DrawingArea {
    let size = code.size();
    let squares: Vec<bool> = (0..size * size).map(|i| code.get_module(i % size, i / size)).collect();
    let side = (size + 2 * QUIET) * SQUARE;
    let area = gtk4::DrawingArea::builder().accessible_role(AccessibleRole::Img).build();
    area.set_content_width(side);
    area.set_content_height(side);
    area.set_halign(Align::Center);
    area.set_valign(Align::Start);
    area.add_css_class("b-code");
    // The name only: the password is in the picture and nowhere in its words.
    area.update_property(&[Property::Label(&format!("Code for joining {}", parts::clean(name)))]);
    area.set_draw_func(move |_, cr, width, _| {
        // Narrow windows get smaller squares, still whole pixels.
        let square = (width / (size + 2 * QUIET)).clamp(1, SQUARE);
        cr.set_source_rgb(1.0, 1.0, 1.0);
        let _ = cr.paint();
        cr.set_source_rgb(0.067, 0.067, 0.067);
        for (i, dark) in squares.iter().enumerate() {
            if *dark {
                let (x, y) = (i as i32 % size, i as i32 / size);
                cr.rectangle(f64::from((x + QUIET) * square), f64::from((y + QUIET) * square), f64::from(square), f64::from(square));
            }
        }
        let _ = cr.fill();
    });
    area
}

struct Inner {
    backend: Arc<dyn Backend>,
    root: gtk4::Box,
    /// What is held only while the page is open.
    secret: RefCell<Option<Secret>>,
    /// Counts openings and closings, so a late answer is thrown away.
    turn: Cell<u32>,
}

#[derive(Clone)]
pub struct Share {
    inner: Rc<Inner>,
}

impl Share {
    pub fn new(backend: Arc<dyn Backend>) -> Share {
        let root = gtk4::Box::new(Orientation::Vertical, 22);
        let share = Share { inner: Rc::new(Inner { backend, root, secret: RefCell::new(None), turn: Cell::new(0) }) };
        let weak = Rc::downgrade(&share.inner);
        share.inner.root.connect_unmap(move |_| {
            // Folding the columns takes the page off and puts it back at once;
            // only a page that stays away is a closed one.
            let weak = weak.clone();
            glib::idle_add_local_once(move || {
                if let Some(inner) = weak.upgrade() {
                    if !inner.root.is_mapped() {
                        Share { inner }.close();
                    }
                }
            });
        });
        share
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.inner.root
    }

    #[allow(dead_code)] // used by the tests
    pub fn holds_a_password(&self) -> bool {
        self.inner.secret.borrow().is_some()
    }

    fn clear(&self) {
        while let Some(child) = self.inner.root.first_child() {
            self.inner.root.remove(&child);
        }
    }

    /// Drops the password and the code.
    pub fn close(&self) {
        self.inner.turn.set(self.inner.turn.get() + 1);
        self.inner.secret.replace(None);
        self.clear();
    }

    /// Call when the person asks to share; this is when the password is read.
    pub fn open(&self, network: Network) {
        self.close();
        let turn = self.inner.turn.get();
        if network.security == Security::Open {
            self.show(&network, None);
            return;
        }
        self.inner.root.append(&parts::paragraph("Reading the password.", "t-text"));
        let (inner, backend, uuid) = (self.inner.clone(), self.inner.backend.clone(), network.uuid.clone());
        glib::spawn_future_local(async move {
            let answer = gtk4::gio::spawn_blocking(move || backend.password(&uuid)).await
                .unwrap_or_else(|_| Err("The read did not finish".into()));
            if inner.turn.get() != turn {
                return;
            }
            let share = Share { inner };
            match answer {
                Ok(secret) => share.show(&network, Some(secret)),
                Err(why) => {
                    share.clear();
                    share.inner.root.append(&parts::paragraph(&format!("Can't make a code: {why}."), "t-warn"));
                }
            }
        });
    }

    fn show(&self, network: &Network, secret: Option<Secret>) {
        self.clear();
        let root = &self.inner.root;
        let code = match encode(&code_text(network, secret.as_ref().map(|s| s.reveal()))) {
            Ok(code) => code,
            Err(why) => {
                root.append(&parts::paragraph(&format!("Can't make a code: {why}."), "t-warn"));
                return;
            }
        };
        self.inner.secret.replace(secret.clone());

        let words = gtk4::Box::new(Orientation::Vertical, 8);
        words.append(&parts::label("Scan to connect", "t-lead"));
        let how = parts::paragraph("Open the camera on the phone and point it at the code.", "t-text");
        // Keeps the words narrow enough to stand beside the code.
        how.set_max_width_chars(22);
        words.append(&how);
        let mut facts = vec![{
            let copy = parts::icon_button("copy", "Copy the name");
            let name = parts::clean(&network.name);
            copy.connect_clicked(move |b| b.clipboard().set_text(&name));
            parts::entry_words("Name", &network.name, &copy)
        }];
        if let Some(secret) = secret {
            // Hidden until asked for. No copy button: the clipboard keeps a history.
            let value = parts::label("••••••••", "t-body");
            value.set_wrap(true);
            value.set_wrap_mode(gtk4::pango::WrapMode::WordChar);
            value.set_ellipsize(gtk4::pango::EllipsizeMode::None);
            value.set_max_width_chars(24);
            let eye = parts::icon_button("eye", "Show the password");
            let (value_of, weak) = (value.clone(), Rc::downgrade(&self.inner));
            eye.connect_clicked(move |eye| {
                let Some(inner) = weak.upgrade() else { return };
                let shown = value_of.text() != "••••••••";
                let held = inner.secret.borrow();
                value_of.set_text(match (&*held, shown) {
                    (Some(secret), false) => secret.reveal(),
                    _ => "••••••••",
                });
                let (icon, says) = if shown { ("nizho-eye-symbolic", "Show the password") } else { ("nizho-eye-slash-symbolic", "Hide the password") };
                eye.set_icon_name(icon);
                eye.set_tooltip_text(Some(says));
                eye.update_property(&[Property::Label(says)]);
            });
            drop(secret);
            facts.push(parts::entry_line("Password", &value, &eye));
        }
        words.append(&parts::section("", facts));

        // Side by side where there is room, else the words go under the code.
        let both = gtk4::FlowBox::new();
        both.add_css_class("b-buttons");
        both.set_selection_mode(gtk4::SelectionMode::None);
        both.set_max_children_per_line(2);
        both.set_column_spacing(16);
        both.set_row_spacing(22);
        words.set_width_request(220);
        words.set_hexpand(true);
        both.insert(&picture(&code, &network.name), -1);
        both.insert(&words, -1);
        let mut child = both.first_child();
        while let Some(holder) = child {
            holder.set_focusable(false);
            child = holder.next_sibling();
        }
        root.append(&both);
        let who = if network.security == Security::Open { "Anyone nearby can already join this Wi-Fi: it has no password." }
                  else { "Anyone who scans this code can join this Wi-Fi." };
        root.append(&parts::paragraph(who, "t-text"));
        let how = if network.security == Security::Open { "Choose this network on the phone." }
                  else { "Choose this network on the phone and type the password shown above." };
        root.append(&parts::section("If the phone can't scan", vec![parts::entry("keyboard", "Type it in", Some(how), None)]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(name: &str, security: Security) -> Network {
        Network { uuid: "u".into(), name: name.into(), security, hidden: false }
    }

    #[test]
    fn the_marks_of_the_format_are_escaped() {
        assert_eq!(code_text(&network(r#"a;b,c:d\e"f"#, Security::Wpa), Some(r#"p;,:\" q "#)),
                   r#"WIFI:T:WPA;S:a\;b\,c\:d\\e\"f;P:p\;\,\:\\\" q ;;"#);
        assert_eq!(code_text(&network("மலர் இல்லம்", Security::Sae), Some("கடவுச்சொல்")), "WIFI:T:SAE;S:மலர் இல்லம்;P:கடவுச்சொல்;;");
        let hidden = Network { hidden: true, ..network("x", Security::Open) };
        assert_eq!(code_text(&hidden, None), "WIFI:T:nopass;S:x;H:true;;");
    }

    #[test]
    fn company_and_unknown_networks_get_no_code() {
        for kind in ["wpa-eap", "wpa-eap-suite-b-192", "ieee8021x", "none", "something-new"] {
            assert_eq!(Security::offered(kind), None, "{kind}");
        }
        assert_eq!(Security::offered("wpa-psk"), Some(Security::Wpa));
    }

    #[test]
    fn a_password_is_not_printed() {
        assert_eq!(format!("{:?}", Secret::new("hunter22".into())), "Secret(…)");
    }

    /// Writes the code to a picture and lets zbar read it, byte for byte.
    #[test]
    #[ignore = "needs zbarimg"]
    fn a_decoder_reads_the_code_back() {
        for (name, password) in [("Kaveri-5G", "blue7lotus2pond"), (r#"a;b,c:d\e"f"#, r#"p;,:\" q "#), ("மலர் இல்லம் 5G", "கடவுச்சொல் 123")] {
            let text = code_text(&network(name, Security::Wpa), Some(password));
            let code = encode(&text).unwrap();
            let side = (code.size() + 2 * QUIET) * SQUARE;
            let mut pgm = format!("P5 {side} {side} 255\n").into_bytes();
            for y in 0..side {
                for x in 0..side {
                    pgm.push(if code.get_module(x / SQUARE - QUIET, y / SQUARE - QUIET) { 0 } else { 255 });
                }
            }
            let path = std::env::temp_dir().join(format!("nizho-share-test-{}.pgm", std::process::id()));
            std::fs::write(&path, pgm).unwrap();
            let out = std::process::Command::new("zbarimg").args(["--quiet", "--raw", "-Sbinary"]).arg(&path).output().unwrap();
            std::fs::remove_file(&path).unwrap();
            let mut read = out.stdout;
            if read.len() == text.len() + 1 {
                read.pop();
            }
            assert_eq!(String::from_utf8(read).unwrap(), text);
        }
    }
}
