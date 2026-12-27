//! What each screen says. Every visible text is here, as in the approved pictures and the strings
//! table of the plan, which wins where they differ.

use crate::files::{of_text, row_icon, size_text, type_icon};
use crate::net::Barred;
use crate::screen::{Action, Kind, Model};
use crate::way::Way;

mod quick;

pub const TITLE: &str = "Send to phone";
/// What a screen reader says for the picture of the code.
pub const CODE_LABEL: &str = "Code to scan with your phone's camera";

#[derive(Clone, Debug, PartialEq)]
pub enum Left {
    /// The preview, or this icon without one.
    Preview(&'static str),
    Code(String),
    /// The code's place while the port and page are being set up.
    Empty,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Under {
    /// The file name in bold over its type and size.
    Name(String, String),
    Text(&'static str),
    /// The address to type, and its key.
    Address(String),
    Nothing,
}

#[derive(Clone, Debug, PartialEq)]
pub enum RowEnd {
    None,
    Button(&'static str, Action),
    Check,
    Warn,
    Chevron,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub icon: &'static str,
    pub warn_icon: bool,
    pub title: String,
    pub sub: String,
    pub end: RowEnd,
    /// The whole row is a button.
    pub action: Option<Action>,
    /// How much of the file has gone, 0 to 1.
    pub bar: Option<f64>,
    /// Shown quietly: it says why it cannot be chosen.
    pub off: bool,
}

/// One line of the menu "Other ways".
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub icon: &'static str,
    pub title: &'static str,
    pub sub: &'static str,
    pub way: Way,
    /// The way this code goes.
    pub on: bool,
    /// Shown quietly: it cannot be chosen here.
    pub off: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Focus {
    Title,
    /// The button or row with this label.
    Button(&'static str),
    /// The row at this place, which is a button.
    Row(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub title: &'static str,
    pub sub: String,
    pub left: Left,
    pub under: Under,
    /// The numbers to choose from, as the phone writes them.
    pub numbers: Vec<(String, u16)>,
    pub rows: Vec<Row>,
    pub foot: String,
    /// The menu "Other ways", where there is one.
    pub ways: Vec<Choice>,
    /// Bottom right: (label, action, filled with ink).
    pub buttons: Vec<(&'static str, Action, bool)>,
    pub focus: Focus,
}

fn row(icon: &'static str, title: impl Into<String>, sub: impl Into<String>) -> Row {
    Row { icon, warn_icon: false, title: title.into(), sub: sub.into(), end: RowEnd::None, action: None, bar: None, off: false }
}

impl Row {
    fn end(mut self, end: RowEnd) -> Row {
        self.end = end;
        self
    }

    fn goes(mut self, action: Action) -> Row {
        self.action = Some(action);
        self.end = RowEnd::Chevron;
        self
    }

    fn off(mut self) -> Row {
        self.off = true;
        self
    }
}

fn clock(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn opened(phones: u8) -> &'static str {
    match phones {
        0 => "The code was not opened",
        1 => "The code was opened once",
        2 => "The code was opened twice",
        _ => "The code was opened three times",
    }
}

fn time_left(seconds: u64) -> String {
    match seconds {
        0..5 => "A few seconds left".into(),
        5..58 => format!("About {} seconds left", (seconds + 2) / 5 * 5),
        58..90 => "About 1 minute left".into(),
        _ => format!("About {} minutes left", (seconds + 30) / 60),
    }
}

/// What the encryption does not stop, before anything is sent and on every code.
fn alters(network: &str) -> String {
    format!("Someone on {network} who alters the connection could read or change the file.")
}

/// What the menu offers. The page comes first: it is the way for every phone.
fn ways(m: &Model) -> Vec<Choice> {
    if !m.can_choose_way() {
        return Vec::new();
    }
    let quick = if m.at_home() { "Android phones only" } else { "Only on networks marked as home" };
    let line = |icon, title, sub, way, off| Choice { icon, title, sub, way, on: way == m.way, off };
    vec![
        line("globe-simple", "Browser page", "Android phone or iPhone", Way::Browser, false),
        line("qr-code", "Quick Share", quick, Way::QuickShare, !m.at_home()),
    ]
}

/// `now` is in seconds since boot; `finished` is the time of day the download ended, as shown.
pub fn view(m: &Model, now: f64, finished: &str) -> View {
    match m.way {
        Way::Browser => browser(m, now, finished),
        Way::QuickShare => quick::view(m, now, finished),
    }
}

fn browser(m: &Model, now: f64, finished: &str) -> View {
    let f = &m.file;
    let size = f.size;
    let net_name = m.net.as_ref().map(|n| n.name.clone()).unwrap_or_default();
    let net_icon = if m.net.as_ref().is_some_and(|n| n.wired) { "network" } else { "wifi-high" };
    let kind_and_size = format!("{}, {}", f.kind, size_text(size));
    let name_under = if f.readable {
        Under::Name(f.name.clone(), kind_and_size.clone())
    } else {
        Under::Name(f.name.clone(), String::new())
    };
    let stops_in = |sub: &str, button: &'static str| {
        row("timer", format!("Stops in {}", clock(m.remaining(now))), sub).end(RowEnd::Button(button, Action::Stop))
    };
    let stopped = || row("timer", "Stopped", "The code no longer works");
    let chose = || format!("You chose {}", m.chosen.unwrap_or_default());
    let done_bar = |sent: u64| if size == 0 { 1.0 } else { sent as f64 / size as f64 };
    let again = |label: &'static str| vec![("Close", Action::Close, false), (label, Action::Again, true)];

    let mut v = View {
        title: TITLE,
        sub: String::new(),
        left: Left::Preview(type_icon(&f.mime)),
        under: name_under.clone(),
        numbers: Vec::new(),
        rows: Vec::new(),
        foot: String::new(),
        ways: ways(m),
        buttons: Vec::new(),
        focus: Focus::Title,
    };
    match m.kind {
        Kind::NotHome => {
            let barred = m.net.as_ref().and_then(|n| n.barred);
            v.sub = alters(&net_name);
            v.focus = Focus::Row(0);
            let wired = m.net.as_ref().is_some_and(|n| n.wired);
            let (icon, about) = match (barred, wired) {
                (Some(Barred::Shared), false) => ("broadcast", "This computer's own hotspot"),
                (Some(Barred::Shared), true) => (net_icon, "This computer shares this connection"),
                _ => (net_icon, "You choose your phone first"),
            };
            v.rows = vec![row(icon, format!("Send on {net_name}"), about).goes(Action::SendHere)];
            match barred {
                Some(Barred::NoPassword | Barred::Wep | Barred::NoPasswordOrWep) => {
                    v.rows.push(row("arrows-left-right", "Choose another network", "Opens Wi-Fi").goes(Action::OpenWifi));
                    // Return does not send over a network anyone nearby can join.
                    v.focus = Focus::Row(1);
                }
                // The join code is on the hotspot's page, which is not shown before the hotspot is.
                Some(Barred::Shared) if m.hotspot && !wired => v.rows.push(
                    row("device-mobile", "Phone not on this hotspot?", "Opens Wi-Fi. Join code is under Hotspot").goes(Action::OpenWifi),
                ),
                _ => {}
            }
            let house = |sub: &str| row("house", "This is my home network", sub);
            v.rows.push(match barred {
                None if m.mark_failed => house("Couldn't mark it as home. Try again").goes(Action::MarkHome),
                None => house("Marks it as home and stops asking").goes(Action::MarkHome),
                Some(Barred::NoPassword) => house("Can't be marked: it has no password").off(),
                Some(Barred::Wep) => house("Can't be marked: it uses the old WEP").off(),
                Some(Barred::NoPasswordOrWep) => house("Can't be marked: no password, or old WEP").off(),
                Some(Barred::Shared) if wired => house("Can't be marked: this computer shares it").off(),
                Some(Barred::Shared) => house("Can't be marked: it is a hotspot").off(),
            });
            v.foot = "You see this on networks not marked as home.".into();
        }
        Kind::Offline => {
            v.sub = "This computer isn't on a network, so a phone can't reach it.".into();
            v.rows = vec![
                row("wifi-high", "Choose a Wi-Fi network", "Opens Wi-Fi").goes(Action::OpenWifi),
                row("network", "Or plug in a network cable", "The phone joins the same router's Wi-Fi"),
            ];
            v.foot = "Once connected, this window continues by itself.".into();
            v.focus = Focus::Row(0);
        }
        Kind::Starting | Kind::Waiting => {
            v.sub = if m.kind == Kind::Starting {
                "The code appears here when it is ready."
            } else {
                "Scan the code with your phone's camera, then choose its number on this computer."
            }
            .into();
            v.rows = vec![
                row(row_icon(&f.mime), f.name.clone(), kind_and_size),
                row(net_icon, net_name.clone(), "Your phone must be on this network"),
            ];
            match (&m.url, m.kind) {
                (Some(url), Kind::Waiting) => {
                    v.left = Left::Code(url.clone());
                    v.under = Under::Address(url.clone());
                    v.rows.push(stops_in("Or after one download", "Stop"));
                }
                _ => {
                    v.left = Left::Empty;
                    v.under = Under::Nothing;
                }
            }
            // Beside the menu there is room for three short lines, so not for every name. The row above has it.
            v.foot = if v.ways.is_empty() { alters(&net_name) } else { alters("this network") };
        }
        Kind::Choose => {
            let two = m.phones > 1;
            v.title = if two { "Which phone?" } else { "Your phone?" };
            v.sub = if two {
                "Someone else may have opened the code. Choose the number your phone shows now."
            } else {
                "Choose the number your phone shows. Then that phone can download the file."
            }
            .into();
            v.numbers = m.numbers.iter().map(|n| (n.to_string(), *n)).collect();
            v.rows = vec![row(net_icon, net_name, opened(m.phones)), stops_in("Nothing sent yet", "Don't send")];
            v.foot = if two {
                "Only the page with that number gets the Download button. If you are not sure, choose Don't send."
            } else {
                "Check that it matches your own phone. If your phone's number isn't here, choose Don't send."
            }
            .into();
            v.focus = Focus::Button("Don't send");
        }
        Kind::TapDownload => {
            v.title = "Tap Download";
            v.sub = "Your phone now shows a Download button. Tap it to get the file.".into();
            v.rows = vec![
                row(row_icon(&f.mime), f.name.clone(), "Nothing sent yet"),
                row(net_icon, net_name, chose()),
                stops_in("Or after one download", "Stop"),
            ];
            v.foot = "Only the phone you chose gets the Download button.".into();
        }
        Kind::Sending => {
            v.title = "Sending";
            v.sub = "Keep this window open. The file goes from this computer to the phone over this network.".into();
            v.under = Under::Text("The code works once. To send this file to another phone, start again after this one.");
            let left = match m.eta() {
                _ if m.broken => String::new(),
                Some(s) => time_left(s),
                None => String::new(),
            };
            let mut file = row(row_icon(&f.mime), f.name.clone(), of_text(m.sent, size));
            file.bar = Some(done_bar(m.sent));
            v.rows = vec![
                file,
                row(net_icon, net_name, if m.broken { "Check that the phone is still on it" } else { "Sending to the phone you chose" }),
                row("timer", "Stops after this file", left).end(RowEnd::Button("Stop", Action::Stop)),
            ];
            v.foot = "If the phone leaves this network, the download stops and you can send the file again.".into();
        }
        Kind::Sent => {
            v.title = "File sent";
            v.sub = "The whole file arrived on the phone. Tap Save there to keep it.".into();
            v.under = Under::Text("To send this file to another phone, choose Send again. You get a new code.");
            v.rows = vec![
                row(row_icon(&f.mime), f.name.clone(), of_text(size, size)).end(RowEnd::Check),
                row(net_icon, net_name, format!("Finished at {finished}")),
                stopped(),
            ];
            v.buttons = vec![("Send again", Action::Again, false), ("Done", Action::Close, true)];
            v.focus = Focus::Button("Done");
        }
        Kind::TooBig => {
            v.title = "File too big";
            v.sub = format!("The code works for files up to {} MiB. Here are two other ways.", crate::screen::LIMIT / (1024 * 1024));
            v.rows = vec![
                row(row_icon(&f.mime), "Not sent", of_text(0, size)).end(RowEnd::Warn),
                row("usb", "USB cable", "Copy it to an Android phone in Files"),
                row("share-network", "LocalSend app", "In App Library. The phone needs it too"),
            ];
            v.buttons = vec![("Close", Action::Close, true)];
            v.focus = Focus::Button("Close");
        }
        Kind::WrongNumber => {
            v.title = "Nothing sent";
            v.sub = "No phone showed the number you chose, so this computer stopped the code.".into();
            let differs = if m.phones > 1 { "Each opening shows a different number" } else { "The phone shows a different number" };
            let mut wrong = row("warning-circle", chose(), differs);
            wrong.warn_icon = true;
            v.rows = vec![wrong, row(net_icon, net_name, format!("{} sent", of_text(m.sent, size))), stopped()];
            v.buttons = again("Make a new code");
            v.focus = Focus::Button("Make a new code");
        }
        Kind::TimeOut => {
            v.title = "Time ran out";
            v.sub = "The file wasn't downloaded in 10 minutes, so this computer stopped offering it.".into();
            v.rows = vec![
                row(row_icon(&f.mime), "Not sent", of_text(m.sent, size)),
                row(net_icon, net_name, opened(m.phones)),
                stopped(),
            ];
            v.buttons = again("Make a new code");
            v.focus = Focus::Button("Make a new code");
        }
        // Some of it went.
        Kind::NotFinished | Kind::Changed | Kind::Unreadable if m.kind == Kind::NotFinished || m.sent > 0 => {
            v.title = "Not finished";
            v.sub = match m.kind {
                Kind::Changed => "The file changed while it was being sent. Send it again.",
                Kind::Unreadable => "This computer couldn't read the rest of the file.",
                _ if m.moved => "The network connection changed before the whole file was sent.",
                _ if m.damaged => "The file was changed or damaged on the way, so the phone didn't keep it.",
                // Everything went out and the phone's page never said that it arrived.
                _ if m.sent >= size => "The phone didn't confirm that the whole file arrived.",
                _ => "The connection ended before the whole file was sent.",
            }
            .into();
            if m.kind != Kind::Changed {
                v.under = Under::Text("Send again makes a new code. The download starts from the beginning.");
            }
            let file = row(row_icon(&f.mime), f.name.clone(), format!("Stopped at {}", of_text(m.sent, size))).end(RowEnd::Warn);
            let net = if m.moved {
                "Connection changed".into()
            } else if m.kind == Kind::NotFinished { "Check that the phone is still on it".into() } else { chose() };
            v.rows = vec![file, row(net_icon, net_name, net), stopped()];
            v.buttons = again("Send again");
            v.focus = Focus::Button("Send again");
        }
        // None of it did.
        Kind::NotFinished | Kind::Changed | Kind::Unreadable | Kind::PortFailed | Kind::Found | Kind::NotTaken(_) => {
            v.title = "Nothing sent";
            v.sub = match m.kind {
                Kind::Changed => "The file changed after you chose it. Nothing was sent.",
                Kind::Unreadable => "This computer couldn't read the file. Nothing was sent.",
                _ if m.moved => "The network connection changed, so the code stopped. Nothing was sent.",
                // The page ended with a code already shown.
                _ if m.url.is_some() => "This computer stopped offering the file because of a problem. Nothing was sent.",
                _ => "This computer couldn't open a connection for the phone. Nothing was sent.",
            }
            .into();
            if f.readable {
                v.rows.push(row(row_icon(&f.mime), "Not sent", of_text(m.sent, size)));
                if m.net.is_some() {
                    let seen = if m.moved {
                        "Connection changed".into()
                    } else if m.kind != Kind::PortFailed && m.chosen.is_some() { chose() } else { opened(m.phones).into() };
                    v.rows.push(row(net_icon, net_name, seen));
                }
            }
            if m.url.is_some() {
                v.rows.push(stopped());
            }
            v.buttons = again("Make a new code");
            v.focus = Focus::Button("Make a new code");
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::tests::{file, reach};
    use crate::screen::{Event, Model};

    fn texts(v: &View) -> String {
        let rows: Vec<String> = v.rows.iter().map(|r| format!("{} / {}", r.title, r.sub)).collect();
        format!("{} | {} | {} | {}", v.title, v.sub, rows.join(" | "), v.foot)
    }

    #[test]
    fn three_phones_and_the_focus_on_dont_send() {
        let (mut m, _) = Model::new(file(), Some(reach(true)), None);
        m.apply(Event::Ready { url: "http://192.168.1.20:40000/#k7qm4xpt9wrd5hcv3tnk".into() }, 0.0);
        assert_eq!(view(&m, 0.0, "").focus, Focus::Title);
        for (phones, title, line) in [(1, "Your phone?", "opened once"), (2, "Which phone?", "opened twice"), (3, "Which phone?", "opened three times")] {
            m.apply(Event::Numbers { numbers: vec![12, 47, 83], phones }, 1.0);
            let v = view(&m, 48.0, "");
            assert_eq!((v.title, v.focus), (title, Focus::Button("Don't send")));
            assert!(texts(&v).contains(line) && texts(&v).contains("Stops in 9:12"), "{}", texts(&v));
        }
    }

    /// A code is up and a phone has chosen 47.
    fn chosen() -> Model {
        let (mut m, _) = Model::new(file(), Some(reach(true)), None);
        m.apply(Event::Ready { url: "http://192.168.1.20:40000/#k7qm4xpt9wrd5hcv3tnk".into() }, 0.0);
        m.apply(Event::Numbers { numbers: vec![12, 47, 83], phones: 1 }, 1.0);
        m.apply(Event::Press(Action::Choose(47)), 2.0);
        m.apply(Event::Approved(47), 2.0);
        m
    }

    fn ended(mut m: Model, reason: &str, sent: u64) -> String {
        m.apply(Event::End { reason: reason.into(), sent }, 3.0);
        texts(&view(&m, 3.0, ""))
    }

    #[test]
    fn a_page_that_dies_after_the_code_is_not_a_port_failure() {
        let mut m = chosen();
        m.apply(Event::Gone, 3.0);
        let all = texts(&view(&m, 3.0, ""));
        assert!(all.starts_with("Nothing sent | This computer stopped offering the file because of a problem. Nothing was sent. |"), "{all}");
        assert!(all.contains("Stopped / The code no longer works"), "{all}");
        let (mut m, _) = Model::new(file(), Some(reach(true)), None);
        m.apply(Event::PortFailed, 1.0);
        let all = texts(&view(&m, 1.0, ""));
        assert!(all.contains("couldn't open a connection") && !all.contains("Stopped"), "{all}");
    }

    #[test]
    fn a_change_of_network_is_said() {
        let mut m = chosen();
        m.apply(Event::Moved, 3.0);
        let all = texts(&view(&m, 3.0, ""));
        assert!(all.starts_with("Nothing sent | The network connection changed, so the code stopped.") && all.contains("Home-5G / Connection changed"), "{all}");
        let mut m = chosen();
        m.apply(Event::Sending { sent: 9 }, 3.0);
        m.apply(Event::Moved, 4.0);
        let all = texts(&view(&m, 4.0, ""));
        assert!(all.starts_with("Not finished | The network connection changed before") && all.contains("Home-5G / Connection changed"), "{all}");
    }

    #[test]
    fn a_phone_that_opened_the_code_is_not_no_device() {
        for (reason, phones, line) in [("timeout", 1, "once"), ("timeout", 2, "twice"), ("gone", 3, "three times")] {
            let (mut m, _) = Model::new(file(), Some(reach(true)), None);
            m.apply(Event::Ready { url: "u".into() }, 0.0);
            m.apply(Event::Numbers { numbers: vec![12, 47, 83], phones }, 1.0);
            if reason == "gone" {
                m.apply(Event::Gone, 2.0);
            } else {
                m.apply(Event::End { reason: reason.into(), sent: 0 }, 2.0);
            }
            let all = texts(&view(&m, 2.0, ""));
            assert!(all.contains(&format!("The code was opened {line}")) && !all.contains("not opened"), "{all}");
        }
        let (mut m, _) = Model::new(file(), Some(reach(true)), None);
        m.apply(Event::Ready { url: "u".into() }, 0.0);
        assert!(ended(m, "timeout", 0).contains("The code was not opened"));
    }

    #[test]
    fn changed_and_unreadable_say_whether_anything_went() {
        for (reason, sent, start) in [
            ("changed", 0, "Nothing sent | The file changed after you chose it. Nothing was sent. |"),
            ("changed", 9, "Not finished | The file changed while it was being sent. Send it again. |"),
            ("unreadable", 0, "Nothing sent | This computer couldn't read the file. Nothing was sent. |"),
            ("unreadable", 9, "Not finished | This computer couldn't read the rest of the file. |"),
        ] {
            let all = ended(chosen(), reason, sent);
            assert!(all.starts_with(start), "{all}");
            assert!(all.contains("Home-5G / You chose 47"), "{all}");
            assert_eq!(all.contains("Stopped at"), sent > 0, "{all}");
        }
        let mut m = chosen();
        m.apply(Event::End { reason: "changed".into(), sent: 0 }, 3.0);
        assert_eq!(view(&m, 3.0, "").buttons[1].0, "Make a new code");
    }

    /// The words of the approved pictures of 25 December (23-phone-transfer), and where the keyboard starts.
    #[test]
    fn a_network_that_cannot_be_home_says_so_and_can_still_be_used() {
        let on = |name: &str, barred, hotspot| {
            let (mut m, _) = Model::new(file(), Some(crate::net::Reach { name: name.into(), barred, ..reach(false) }), None);
            m.hotspot = hotspot;
            m
        };
        let start = "Send to phone | Someone on NAME who alters the connection could read or change the file. | Send on NAME / ";
        let end = " | You see this on networks not marked as home.";
        for (name, barred, hotspot, rows, focus) in [
            ("Campus-WiFi", None, false, "You choose your phone first | This is my home network / Marks it as home and stops asking", 0),
            ("Cafe", Some(Barred::NoPassword), false, "You choose your phone first | Choose another network / Opens Wi-Fi | \
                This is my home network / Can't be marked: it has no password", 1),
            ("Old", Some(Barred::Wep), false, "You choose your phone first | Choose another network / Opens Wi-Fi | \
                This is my home network / Can't be marked: it uses the old WEP", 1),
            ("Old", Some(Barred::NoPasswordOrWep), false, "You choose your phone first | Choose another network / Opens Wi-Fi | \
                This is my home network / Can't be marked: no password, or old WEP", 1),
            ("Nizho-4821", Some(Barred::Shared), true, "This computer's own hotspot | Phone not on this hotspot? / Opens Wi-Fi. \
                Join code is under Hotspot | This is my home network / Can't be marked: it is a hotspot", 0),
            ("Nizho-4821", Some(Barred::Shared), false, "This computer's own hotspot | This is my home network / Can't be marked: it is a hotspot", 0),
        ] {
            let mut m = on(name, barred, hotspot);
            let v = view(&m, 0.0, "");
            assert_eq!(texts(&v), format!("{}{rows}{end}", start.replace("NAME", name)));
            assert_eq!(v.focus, Focus::Row(focus));
            assert!(v.rows[focus].action.is_some());
            let house = v.rows.last().unwrap();
            assert_eq!((house.off, house.action), (barred.is_some(), barred.is_none().then_some(Action::MarkHome)));
            assert_eq!(m.apply(Event::Press(Action::MarkHome), 1.0).is_empty(), barred.is_some());
            assert_eq!(on(name, barred, hotspot).apply(Event::Press(Action::SendHere), 1.0).len(), 1);
        }
        let mut m = on("Cafe", Some(Barred::NoPassword), false);
        assert_eq!(m.apply(Event::Press(Action::OpenWifi), 1.0), [crate::screen::Effect::OpenWifi]);
        // A cable this computer shares its connection over is no hotspot.
        let mut m = on("Wired connection 1", Some(Barred::Shared), true);
        m.net.as_mut().unwrap().wired = true;
        let v = view(&m, 0.0, "");
        assert_eq!(texts(&v), format!("{}This computer shares this connection | This is my home network / \
            Can't be marked: this computer shares it{end}", start.replace("NAME", "Wired connection 1")));
        assert_eq!((v.rows[0].icon, v.rows.len()), ("network", 2));
        let mut m = on("Cafe", Some(Barred::NoPassword), false);
        // On another network the window goes on by itself.
        assert_eq!(m.apply(Event::Network(Some(reach(true))), 2.0).len(), 1);
    }

    #[test]
    fn a_file_over_the_limit_names_two_other_ways() {
        let big = crate::screen::File { name: "kite.mp4".into(), kind: "MPEG-4 video".into(), mime: "video/mp4".into(), size: 734_003_200, readable: true };
        let v = view(&Model::new(big, Some(reach(true)), None).0, 0.0, "");
        assert_eq!(texts(&v), "File too big | The code works for files up to 500 MiB. Here are two other ways. | Not sent / 0 of 700.0 MiB | \
            USB cable / Copy it to an Android phone in Files | LocalSend app / In App Library. The phone needs it too | ");
        assert_eq!((v.left, v.focus), (Left::Preview("film-strip-light"), Focus::Button("Close")));
        assert_eq!(v.buttons, [("Close", Action::Close, true)]);
    }

    #[test]
    fn a_second_opening_and_the_code_use_two_lines() {
        let mut m = chosen();
        m.kind = Kind::Choose;
        m.phones = 2;
        assert_eq!(view(&m, 0.0, "").sub, "Someone else may have opened the code. Choose the number your phone shows now.");
        m.kind = Kind::Waiting;
        m.choice = false;
        assert_eq!(view(&m, 0.0, "").foot, "Someone on Home-5G who alters the connection could read or change the file.");
    }

    #[test]
    fn time_left_is_rounded() {
        for (seconds, text) in [(4, "A few seconds left"), (5, "About 5 seconds left"), (18, "About 20 seconds left"),
            (57, "About 55 seconds left"), (58, "About 1 minute left"), (89, "About 1 minute left"),
            (90, "About 2 minutes left"), (170, "About 3 minutes left")]
        {
            assert_eq!(time_left(seconds), text);
        }
    }

    #[test]
    fn other_ways_only_with_a_choice_and_quick_share_only_at_home() {
        for (home, sub) in [(true, "Android phones only"), (false, "Only on networks marked as home")] {
            let (mut m, _) = Model::new(file(), Some(reach(home)), None);
            m.apply(Event::Press(Action::SendHere), 0.0);
            m.apply(Event::Ready { url: "u".into() }, 0.0);
            m.choice = false;
            assert!(view(&m, 0.0, "").ways.is_empty());
            m.choice = true;
            let v = view(&m, 0.0, "");
            assert_eq!(v.ways.iter().map(|w| (w.sub, w.on, w.off)).collect::<Vec<_>>(), [("Android phone or iPhone", true, false), (sub, false, !home)]);
            assert_eq!(v.foot, "Someone on this network who alters the connection could read or change the file.");
            m.apply(Event::Numbers { numbers: vec![12, 47, 83], phones: 1 }, 1.0);
            assert!(view(&m, 1.0, "").ways.is_empty(), "a phone has opened the page");
        }
    }

    /// The largest size is written once, in `screen::LIMIT`. The documents must say the same.
    #[test]
    fn the_documents_name_the_same_largest_size() {
        let said = format!("{} MiB", crate::screen::LIMIT / (1024 * 1024));
        for text in [include_str!("../../../docs/FEATURES.md"), include_str!("../../../docs/THREAT-MODEL.md")] {
            assert!(text.contains(&said), "{said}");
        }
        assert!(!include_str!("../../nizho-send-page/src/server.rs").contains("1024 * 1024 * 500"));
    }

    #[test]
    fn every_screen_says_no_forbidden_word() {
        use Kind::*;
        let (mut m, _) = Model::new(file(), Some(reach(true)), None);
        for kind in [NotHome, Offline, Starting, Waiting, Choose, TapDownload, Sending, Sent, WrongNumber, TimeOut, NotFinished,
            Changed, Unreadable, PortFailed, TooBig]
        {
            m.kind = kind;
            let v = view(&m, 0.0, "6:27 PM");
            let all = texts(&v).to_lowercase();
            for bad in ["secure", "protected", "100%", "private", "safe"] {
                assert!(!all.contains(bad), "{kind:?}: {bad}");
            }
            // "Encrypted" is never said without what it does not stop.
            assert!(!all.contains("encrypted") || all.contains("alters the connection"), "{kind:?}");
            assert_eq!(kind.over(), !v.buttons.is_empty(), "{kind:?}");
        }
    }
}
