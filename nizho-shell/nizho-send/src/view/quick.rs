//! The screens of the Quick Share way. The phone that answers a code learns the file's name, type and size before
//! anybody has compared a number, so "nothing sent" is never said here once a phone has answered.

use super::*;
use crate::screen::Why;

const NEW_CODE: &str = "Make a new code";

pub fn view(m: &Model, now: f64, finished: &str) -> View {
    let f = &m.file;
    let size = f.size;
    let network = m.net.as_ref().map(|n| n.name.clone()).unwrap_or_default();
    let net = |sub: String| {
        let icon = if m.net.as_ref().is_some_and(|n| n.wired) { "network" } else { "wifi-high" };
        row(icon, network.clone(), sub)
    };
    let file = |sub: String| row(row_icon(&f.mime), f.name.clone(), sub);
    let phone = || m.phone.clone().unwrap_or_else(|| "A phone".into());
    let chose = || format!("You chose {:04}", m.chosen.unwrap_or_default());
    let timer = |title: String, sub: &str, button: &'static str| row("timer", title, sub).end(RowEnd::Button(button, Action::Stop));
    let stops_in = |sub: &str, button| timer(format!("Stops in {}", clock(m.remaining(now))), sub, button);

    let mut v = View {
        title: TITLE,
        sub: String::new(),
        left: Left::Preview(type_icon(&f.mime)),
        under: Under::Name(f.name.clone(), if f.readable { format!("{}, {}", f.kind, size_text(size)) } else { String::new() }),
        numbers: Vec::new(),
        rows: Vec::new(),
        foot: String::new(),
        ways: ways(m),
        buttons: Vec::new(),
        focus: Focus::Title,
    };
    // The screens after the end have three rows: the file, the network, and that the code is over.
    let over = |v: &mut View, title: &'static str, sub: &str, seen: String| {
        v.title = title;
        v.sub = sub.into();
        v.rows = vec![row(row_icon(&f.mime), "Not sent", of_text(m.sent, size)), net(seen), row("timer", "Stopped", "The code no longer works")];
        v.buttons = vec![("Close", Action::Close, false), (NEW_CODE, Action::Again, true)];
        v.focus = Focus::Button(NEW_CODE);
    };
    // Where another code of the same kind would probably end the same way, the page is one press away.
    let with_page = |v: &mut View| v.buttons[0] = ("Use browser page", Action::BrowserNow, false);
    let answered = || if m.phones == 0 { "No phone answered".into() } else { format!("{} answered", phone()) };

    match m.kind {
        Kind::Starting | Kind::Waiting => {
            v.rows = vec![file(format!("{}, {}", f.kind, size_text(size))), net("Your phone must be on this network".into())];
            v.foot = "The phone that answers sees the file's name, type and size before you choose.".into();
            if let (Kind::Waiting, Some(url)) = (m.kind, &m.url) {
                v.sub = "For Android phones. Scan the code with the camera and open it in Quick Share.".into();
                v.left = Left::Code(url.clone());
                v.under = Under::Text("If a web page opens, or it is an iPhone, choose Browser page in Other ways.");
                if m.quiet(now) {
                    v.rows[1].sub = "No phone yet. Is it on this network?".into();
                }
                v.rows.push(stops_in("Or after one transfer", "Stop"));
            } else {
                v.sub = "The code appears here when it is ready.".into();
                v.left = Left::Empty;
                v.under = Under::Nothing;
            }
        }
        Kind::Found => {
            v.title = "Phone found";
            v.sub = format!("{} answered.", phone());
            v.rows = vec![file("File not sent yet".into()), net("Connecting to the phone".into()), timer("One moment".into(), "Getting its number", "Stop")];
        }
        Kind::Choose => {
            v.title = "Check the number";
            v.numbers = m.numbers.iter().map(|n| (format!("{n:04}"), *n)).collect();
            v.rows = vec![net(answered()), stops_in("File not sent yet", "Don't send")];
            if m.accepted_first {
                v.sub = "The phone accepted already. Choose the number it showed.".into();
                v.rows[0].end = RowEnd::Button("New code", Action::Again);
                v.foot = "If you did not see its number, make a new code.".into();
            } else {
                v.sub = "Choose the number your phone shows, then tap Accept on the phone.".into();
                v.foot = "That phone knows the file's name, type and size. No number on your phone? Choose Don't send.".into();
            }
            v.focus = Focus::Button("Don't send");
        }
        Kind::TapDownload => {
            v.title = "Tap Accept";
            v.sub = "Tap Accept on your phone to get the file.".into();
            v.rows = vec![file("File not sent yet".into()), net(chose()), stops_in("Or after one transfer", "Stop")];
        }
        Kind::Sending => {
            v.title = "Sending";
            v.sub = "Keep this window open. The file goes from this computer to the phone over this network.".into();
            v.under = Under::Text("The code works once. To send this file to another phone, start again after this one.");
            let mut going = file(of_text(m.sent, size));
            going.bar = Some(if size == 0 { 1.0 } else { m.sent as f64 / size as f64 });
            let left = if m.confirming { "Waiting for the phone to confirm".into() } else { m.eta().map(time_left).unwrap_or_default() };
            v.rows = vec![going, net("Sending to the phone you chose".into()), timer("Stops after this file".into(), &left, "Stop")];
            v.foot = "If the phone leaves this network, the transfer stops and you can send the file again.".into();
        }
        Kind::Sent => {
            v.title = "File sent";
            v.sub = "Every byte reached the phone, and the phone ended the transfer normally.".into();
            v.under = Under::Text("Look in Downloads on the phone first. For another phone, choose Send again.");
            v.rows = vec![file(of_text(size, size)).end(RowEnd::Check), net(format!("Finished at {finished}")), row("timer", "Stopped", "The code no longer works")];
            v.buttons = vec![("Send again", Action::Again, false), ("Done", Action::Close, true)];
            v.focus = Focus::Button("Done");
        }
        Kind::WrongNumber => {
            over(&mut v, "File not sent", "That wasn't the right number, so this computer stopped.", "The phone saw the file's name, type and size".into());
            v.rows[0] = row("warning-circle", chose(), "Not the number of this connection");
            v.rows[0].warn_icon = true;
        }
        Kind::TimeOut if m.phones == 0 => {
            over(&mut v, "Time ran out", "No phone answered in 10 minutes. The file was not sent.", answered());
            with_page(&mut v);
        }
        Kind::TimeOut => {
            let missing = if m.chosen.is_some() { "The phone didn't accept in time. The file was not sent." } else { "No number was chosen in time. The file was not sent." };
            over(&mut v, "Time ran out", missing, if m.chosen.is_some() { chose() } else { answered() });
        }
        Kind::NotTaken(why) => {
            let (title, sub) = match why {
                Why::TwoPhones => ("File not sent", "Two devices answered this code, so this computer stopped."),
                Why::Unreached => ("Phone not reached", "It answered, but no connection could be made. Some networks keep devices apart."),
                Why::NoSession => ("File not sent", "The phone answered, but the transfer could not start."),
                Why::Declined => ("Not accepted", "The phone didn't accept the file."),
                Why::NoRoom => ("No room", "The phone says it has no room for this file."),
                Why::Unsupported => ("Not accepted", "The phone says it can't take this kind of file."),
                Why::Cancelled => ("Not finished", "The phone stopped the transfer."),
            };
            over(&mut v, title, sub, if why == Why::TwoPhones { "Two devices answered".into() } else { answered() });
            if matches!(why, Why::Unreached | Why::NoSession | Why::Unsupported) {
                with_page(&mut v);
            }
        }
        Kind::NotFinished | Kind::Changed | Kind::Unreadable | Kind::PortFailed => {
            let some = m.sent > 0;
            let sub = match m.kind {
                Kind::Changed if some => "The file changed while it was being sent. Send it again.",
                Kind::Changed => "The file changed after you chose it. It was not sent.",
                Kind::Unreadable if some => "This computer couldn't read the rest of the file.",
                Kind::Unreadable => "This computer couldn't read the file. It was not sent.",
                _ if m.moved && some => "The network connection changed before the whole file was sent.",
                _ if m.moved => "The network connection changed, so the code stopped. The file was not sent.",
                Kind::PortFailed if m.url.is_some() => "This computer stopped offering the file because of a problem. It was not sent.",
                Kind::PortFailed => "This computer couldn't listen for the phone. The file was not sent.",
                _ if some && m.sent >= size => "The phone didn't confirm that the whole file arrived. Check it on the phone.",
                _ if some => "The connection ended before the whole file was sent.",
                _ => "The connection ended. The file was not sent.",
            };
            let seen = if m.moved { "Connection changed".into() } else if m.chosen.is_some() { chose() } else { answered() };
            over(&mut v, if some { "Not finished" } else { "File not sent" }, sub, seen);
            if some {
                v.rows[0] = file(format!("Stopped at {}", of_text(m.sent, size))).end(RowEnd::Warn);
                v.buttons[1].0 = "Send again";
                v.focus = Focus::Button("Send again");
            }
            if !f.readable {
                v.rows.clear();
            }
            if m.kind == Kind::PortFailed && !m.moved {
                if m.url.is_none() {
                    v.rows.pop();
                }
                with_page(&mut v);
            }
        }
        // Not reached by this way: no home network, or nothing was started.
        Kind::NotHome | Kind::Offline | Kind::TooBig => return browser(m, now, finished),
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::tests::{file, reach};
    use crate::screen::{Event, SECONDS};

    fn texts(v: &View) -> String {
        let rows: Vec<String> = v.rows.iter().map(|r| format!("{} / {}", r.title, r.sub)).collect();
        format!("{} | {} | {} | {}", v.title, v.sub, rows.join(" | "), v.foot)
    }

    fn shown() -> Model {
        let (mut m, _) = Model::by(Way::QuickShare, file(), Some(reach(true)), None);
        m.choice = true;
        m.apply(Event::Ready { url: "https://quickshare.google/qrcode#key=x".into() }, 0.0);
        m
    }

    fn asked() -> Model {
        let mut m = shown();
        m.apply(Event::Found { name: Some("Test phone".into()) }, 1.0);
        m.apply(Event::Numbers { numbers: vec![2572, 8140, 396], phones: 1 }, 2.0);
        m
    }

    #[test]
    fn the_code_says_who_it_is_for_and_what_goes_out_first() {
        let v = view(&shown(), 0.0, "");
        let all = texts(&v);
        assert!(all.contains("For Android phones.") && all.contains("sees the file's name, type and size before you choose"), "{all}");
        assert_eq!(v.under, Under::Text("If a web page opens, or it is an iPhone, choose Browser page in Other ways."));
        assert_eq!(v.ways.iter().map(|w| (w.title, w.on, w.off)).collect::<Vec<_>>(), [("Browser page", false, false), ("Quick Share", true, false)]);
        assert!(texts(&view(&shown(), 31.0, "")).contains("Home-5G / No phone yet. Is it on this network?"));
    }

    #[test]
    fn four_digits_are_four_digits() {
        let mut m = asked();
        let v = view(&m, 2.0, "");
        assert_eq!(v.numbers.iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["2572", "8140", "0396"]);
        assert_eq!(v.focus, Focus::Button("Don't send"));
        assert!(v.ways.is_empty() && texts(&v).contains("Test phone answered") && texts(&v).contains("Stops in 2:00"));
        m.apply(Event::Press(Action::Choose(396)), 3.0);
        m.apply(Event::Approved(396), 3.0);
        assert!(texts(&view(&m, 3.0, "")).contains("Home-5G / You chose 0396"));
    }

    /// The name and the size were told to the phone, so only "the file was not sent" is true.
    #[test]
    fn after_an_answer_it_is_never_nothing_sent() {
        let reasons = ["two", "unreached", "no_session", "declined", "no_room", "unsupported", "cancelled", "wrong_number", "timeout", "not_finished", "changed", "unreadable"];
        let mut all: Vec<View> = reasons.iter().flat_map(|reason| {
            [0, 5].map(|sent| {
                let mut m = asked();
                m.apply(Event::End { reason: reason.to_string(), sent }, 3.0);
                assert!(m.kind.over(), "{reason}");
                view(&m, 3.0, "")
            })
        }).collect();
        for event in [Event::Gone, Event::Moved] {
            let mut m = asked();
            m.apply(event, 3.0);
            all.push(view(&m, 3.0, ""));
        }
        for v in &all {
            let text = texts(v).to_lowercase();
            assert!(!text.contains("nothing") && !v.title.contains("Nothing"), "{text}");
            assert!(v.buttons.len() == 2 && matches!(v.focus, Focus::Button(at) if at == v.buttons[1].0), "{text}");
        }
    }

    #[test]
    fn the_page_is_one_press_away_where_quick_share_did_not_work() {
        let page = |m: &Model| view(m, 700.0, "").buttons[0] == ("Use browser page", Action::BrowserNow, false);
        let mut nobody = shown();
        nobody.apply(Event::End { reason: "timeout".into(), sent: 0 }, SECONDS as f64);
        assert!(page(&nobody) && texts(&view(&nobody, 700.0, "")).contains("No phone answered in 10 minutes."));
        let mut gone = shown();
        gone.apply(Event::Gone, 3.0);
        assert!(page(&gone));
        for (reason, wanted) in [("unreached", true), ("declined", false), ("wrong_number", false)] {
            let mut m = asked();
            m.apply(Event::End { reason: reason.into(), sent: 0 }, 3.0);
            assert_eq!(page(&m), wanted, "{reason}");
        }
    }

    #[test]
    fn no_word_that_promises_too_much() {
        let mut all = vec![view(&shown(), 0.0, ""), view(&asked(), 2.0, "")];
        let mut m = asked();
        m.apply(Event::AcceptedFirst, 2.0);
        all.push(view(&m, 2.0, ""));
        assert_eq!(all[2].rows[0].end, RowEnd::Button("New code", Action::Again));
        m.apply(Event::Press(Action::Choose(396)), 3.0);
        for event in [Event::Sending { sent: 5 }, Event::Confirming, Event::End { reason: "sent".into(), sent: 5 }] {
            m.apply(event, 4.0);
            all.push(view(&m, 4.0, "6:27 PM"));
        }
        assert!(texts(&all[4]).contains("Waiting for the phone to confirm") && all[5].title == "File sent");
        for v in all {
            let ways: String = v.ways.iter().map(|w| format!("{} {} ", w.title, w.sub)).collect();
            let text = format!("{} {ways}", texts(&v)).to_lowercase();
            for bad in ["secure", "protected", "100%", "private", "safe", "encrypted", "internet", "all phones", "every phone", "google", "airdrop"] {
                assert!(!text.contains(bad), "{bad}: {text}");
            }
        }
    }
}
