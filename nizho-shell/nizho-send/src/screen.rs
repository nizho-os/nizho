//! Which screen is shown, decided from what happened. The window feeds events in and carries out
//! the effects that come back.

use crate::net::Reach;
use crate::way::{self, Way};

/// How long a code works, in seconds. The page program counts the same ten minutes.
pub const SECONDS: u64 = 600;

/// The largest file that is sent. The phone's browser holds the decrypted file in memory until it
/// is saved, and a larger one is not sent any other way. The page program is given the same number.
pub const LIMIT: u64 = 500 * 1024 * 1024;

/// How long the phone asks "Accept?", in seconds. The Quick Share program counts the same two minutes.
pub const QUESTION: u64 = 120;
/// A code nobody has scanned for this long gets a hint.
const QUIET: f64 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    NotHome,
    Offline,
    /// The port and the page are being set up; no code yet.
    Starting,
    Waiting,
    /// Quick Share only: a phone answered, and its number is on the way.
    Found,
    /// "Your phone?" or, with more than one phone, "Which phone?". For Quick Share "Check the number".
    Choose,
    TapDownload,
    Sending,
    Sent,
    WrongNumber,
    TimeOut,
    NotFinished,
    Changed,
    Unreadable,
    PortFailed,
    /// Quick Share only.
    NotTaken(Why),
    /// Over `LIMIT`: nothing is started.
    TooBig,
}

/// Why a phone that Quick Share found did not get the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    TwoPhones,
    /// It answered, but no connection to it could be made.
    Unreached,
    /// Connected, and then the two did not come to terms.
    NoSession,
    Declined,
    NoRoom,
    Unsupported,
    /// Stopped on the phone.
    Cancelled,
}

impl Kind {
    /// A code is up or coming.
    pub fn live(self) -> bool {
        matches!(self, Kind::Starting | Kind::Waiting | Kind::Found | Kind::Choose | Kind::TapDownload | Kind::Sending)
    }

    pub fn over(self) -> bool {
        matches!(self, Kind::Sent | Kind::WrongNumber | Kind::TimeOut | Kind::NotFinished | Kind::Changed
            | Kind::Unreadable | Kind::PortFailed | Kind::NotTaken(_) | Kind::TooBig)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub name: String,
    /// "JPEG image".
    pub kind: String,
    pub mime: String,
    pub size: u64,
    /// False if it could not be opened.
    pub readable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    SendHere,
    MarkHome,
    OpenWifi,
    Choose(u16),
    /// "Stop" and "Don't send".
    Stop,
    /// "Close" and "Done".
    Close,
    /// "Send again" and "Make a new code".
    Again,
    /// Picked under "Other ways", and remembered for next time.
    Use(Way),
    /// "Browser page" on a screen where Quick Share did not work out. Only for this file.
    BrowserNow,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// What the network is now, while the window is waiting for one it can use.
    Network(Option<Reach>),
    /// The home-network helper has ended with this exit code, and this is the network read after it.
    Marked { code: Option<i32>, net: Option<Reach> },
    Ready { url: String },
    Numbers { numbers: Vec<u16>, phones: u8 },
    Approved(u16),
    /// Quick Share: a phone answered the code, and what it calls itself.
    Found { name: Option<String> },
    /// Quick Share: Accept was tapped before a number was chosen here. The phone shows its number no longer.
    AcceptedFirst,
    /// Quick Share: everything went out, and the phone's word is still missing.
    Confirming,
    Sending { sent: u64 },
    Broken { sent: u64 },
    End { reason: String, sent: u64 },
    /// The port could not be opened or the page did not start.
    PortFailed,
    /// This computer is not on that network any more, or has another address there.
    Moved,
    /// The page program has exited.
    Gone,
    Press(Action),
    /// The window's close button.
    CloseWindow,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Open a port and start the page on this network.
    Start(Reach),
    /// Tell the page which number was chosen.
    Choose(u16),
    /// Write the chosen way down.
    Remember(Way),
    /// Tell the page to stop. It and the port stay for their 15 seconds.
    TellStop,
    /// Give up on a page that is not up yet.
    Cancel,
    MarkHome(Reach),
    OpenWifi,
    /// Start over with the same file.
    Again,
    /// Hide the window; the program ends when the page has.
    Hide,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub kind: Kind,
    pub file: File,
    pub net: Option<Reach>,
    pub url: Option<String>,
    pub numbers: Vec<u16>,
    pub phones: u8,
    pub chosen: Option<u16>,
    /// Bytes handed to the network.
    pub sent: u64,
    /// The download dropped and the phone may ask again.
    pub broken: bool,
    /// The phone's page refused the file: it did not arrive as it left.
    pub damaged: bool,
    /// When the code stops, in seconds since boot.
    pub deadline: f64,
    /// Where this download was first seen: (time, bytes).
    first: Option<(f64, u64)>,
    latest: f64,
    pub finished_at: f64,
    pub hidden: bool,
    /// The network on which the user chose to send although it is not marked as home.
    pub allowed: Option<String>,
    /// The home-network helper is running: what is read about the network meanwhile may be half done.
    marking: bool,
    /// It ran and the network is not marked.
    pub mark_failed: bool,
    /// It ended because this computer left the network.
    pub moved: bool,
    /// Whether Nizho shows its hotspot, so that what names it can be named here.
    pub hotspot: bool,
    /// The way this code goes.
    pub way: Way,
    /// The way that was asked for. Quick Share is used at home only, so the two can differ.
    pub wanted: Way,
    /// Whether the person can choose between ways.
    pub choice: bool,
    /// Quick Share: the name the phone gave.
    pub phone: Option<String>,
    pub accepted_first: bool,
    pub confirming: bool,
}

impl Model {
    pub fn new(file: File, net: Option<Reach>, allowed: Option<String>) -> (Model, Vec<Effect>) {
        Model::by(Way::Browser, file, net, allowed)
    }

    /// The same, by this way where it can be used.
    pub fn by(wanted: Way, file: File, net: Option<Reach>, allowed: Option<String>) -> (Model, Vec<Effect>) {
        let too_big = file.readable && file.size > LIMIT;
        let readable = file.readable && !too_big;
        let mut model = Model {
            kind: if too_big { Kind::TooBig } else if readable { Kind::Offline } else { Kind::Unreadable },
            file,
            net: None,
            url: None,
            numbers: Vec::new(),
            phones: 0,
            chosen: None,
            sent: 0,
            broken: false,
            damaged: false,
            deadline: 0.0,
            first: None,
            latest: 0.0,
            finished_at: 0.0,
            hidden: false,
            allowed,
            marking: false,
            mark_failed: false,
            moved: false,
            hotspot: crate::hotspot::OFFERED,
            way: Way::Browser,
            wanted,
            choice: way::OFFERED,
            phone: None,
            accepted_first: false,
            confirming: false,
        };
        let effects = if readable {
            model.network(net)
        } else {
            model.net = net;
            Vec::new()
        };
        (model, effects)
    }

    fn network(&mut self, net: Option<Reach>) -> Vec<Effect> {
        self.net = net;
        self.mark_failed = false;
        self.way = if self.at_home() { self.wanted } else { Way::Browser };
        match &self.net {
            None => self.kind = Kind::Offline,
            Some(n) if n.home || self.allowed.as_deref() == Some(n.uuid.as_str()) => {
                self.kind = Kind::Starting;
                return vec![Effect::Start(n.clone())];
            }
            Some(_) => self.kind = Kind::NotHome,
        }
        Vec::new()
    }

    /// Phones are listened for on no other network, so Quick Share needs one.
    pub fn at_home(&self) -> bool {
        self.net.as_ref().is_some_and(|n| n.home)
    }

    /// The ways are offered while no phone has answered.
    pub fn can_choose_way(&self) -> bool {
        self.choice && matches!(self.kind, Kind::Starting | Kind::Waiting)
    }

    /// Nobody has scanned this code for half a minute.
    pub fn quiet(&self, now: f64) -> bool {
        self.kind == Kind::Waiting && self.deadline - SECONDS as f64 + QUIET <= now
    }

    /// Screens of one kind that look different.
    pub fn look(&self) -> u8 {
        self.phones + if self.accepted_first { 10 } else { 0 }
    }

    /// Sleep is held off only while bytes are going.
    pub fn keep_awake(&self) -> bool {
        self.kind == Kind::Sending && !self.hidden
    }

    /// Whether another launch may put its file here: no phone has opened this one, or it is over.
    pub fn replaceable(&self) -> bool {
        self.hidden || self.kind.over() || self.phones == 0
    }

    /// Seconds until the code stops.
    pub fn remaining(&self, now: f64) -> u64 {
        (self.deadline - now).ceil().clamp(0.0, SECONDS as f64) as u64
    }

    /// Seconds until the file is through, once there is enough to judge by.
    pub fn eta(&self) -> Option<u64> {
        let (at, sent) = self.first?;
        let (time, bytes) = (self.latest - at, self.sent.saturating_sub(sent));
        (time >= 1.0 && bytes > 0).then(|| (self.file.size.saturating_sub(self.sent) as f64 * time / bytes as f64).ceil() as u64)
    }

    fn close(&mut self) -> Vec<Effect> {
        if self.hidden {
            return Vec::new();
        }
        self.hidden = true;
        match self.kind {
            Kind::Starting => vec![Effect::Cancel, Effect::Hide],
            k if k.live() => vec![Effect::TellStop, Effect::Hide],
            _ => vec![Effect::Hide],
        }
    }

    /// `now` is in seconds since boot.
    pub fn apply(&mut self, event: Event, now: f64) -> Vec<Effect> {
        use Kind::*;
        if event == Event::CloseWindow {
            return self.close();
        }
        if self.hidden {
            return Vec::new();
        }
        match (event, self.kind) {
            (Event::Network(net), NotHome | Offline) if !self.marking && net != self.net => return self.network(net),
            (Event::Marked { code, net }, kind) if self.marking => {
                self.marking = false;
                if matches!(kind, NotHome | Offline) {
                    if net != self.net {
                        return self.network(net);
                    }
                    // 126 is the password dialog closed by the person: nothing to tell them.
                    self.mark_failed = !matches!(code, Some(0 | 126));
                }
            }
            (Event::Ready { url }, Starting) => {
                self.url = Some(url);
                self.deadline = now + SECONDS as f64;
                self.kind = Waiting;
            }
            (Event::Found { name }, Waiting) if self.way == Way::QuickShare => {
                self.phone = name;
                self.phones = 1;
                self.kind = Found;
            }
            (Event::Numbers { numbers, phones }, Found) if numbers.len() == 3 => {
                self.numbers = numbers;
                self.phones = phones;
                self.deadline = now + QUESTION as f64;
                self.kind = Choose;
            }
            (Event::AcceptedFirst, Choose) => self.accepted_first = true,
            (Event::Confirming, Sending) => {
                self.sent = self.file.size;
                self.confirming = true;
            }
            (Event::Numbers { numbers, phones }, Waiting | Choose) if numbers.len() == 3 && (1..=3).contains(&phones) => {
                self.numbers = numbers;
                self.phones = phones;
                self.kind = Choose;
            }
            (Event::Approved(number), Choose) => {
                self.chosen = Some(number);
                self.kind = TapDownload;
            }
            // The phone accepted first, so choosing the number was the last step.
            (Event::Sending { sent }, Choose) if self.accepted_first && self.chosen.is_some() => {
                self.kind = Sending;
                return self.apply(Event::Sending { sent }, now);
            }
            (Event::Sending { sent }, TapDownload | Sending) => {
                // A download that starts again is judged from its new start.
                if self.first.is_none() || self.broken || sent < self.sent {
                    self.first = Some((now, sent));
                }
                self.latest = now;
                self.sent = sent;
                self.broken = false;
                self.kind = Sending;
            }
            (Event::Broken { sent }, TapDownload | Sending) => {
                self.sent = sent;
                self.broken = true;
                self.first = None;
                self.kind = Sending;
            }
            (Event::End { reason, sent }, k) if k.live() => {
                self.sent = sent;
                self.finished_at = now;
                self.damaged = reason == "damaged";
                self.kind = match reason.as_str() {
                    "sent" => Sent,
                    "wrong_number" => WrongNumber,
                    "timeout" => TimeOut,
                    "changed" => Changed,
                    "unreadable" => Unreadable,
                    // Only the window stops a code, and then it is hidden already.
                    "stopped" => return self.close(),
                    "two" => NotTaken(Why::TwoPhones),
                    "unreached" => NotTaken(Why::Unreached),
                    "no_session" => NotTaken(Why::NoSession),
                    "declined" => NotTaken(Why::Declined),
                    "no_room" => NotTaken(Why::NoRoom),
                    "unsupported" => NotTaken(Why::Unsupported),
                    "cancelled" => NotTaken(Why::Cancelled),
                    _ => NotFinished,
                };
            }
            (Event::PortFailed, Starting) => self.kind = PortFailed,
            (Event::Gone, Starting | Waiting | Found | Choose | TapDownload) => self.kind = PortFailed,
            (Event::Gone, Sending) => self.kind = NotFinished,
            // The address may exist on the next network too, where the person was not asked.
            (Event::Moved, k) if k.live() => {
                self.moved = true;
                self.finished_at = now;
                self.kind = if k == Sending { NotFinished } else { PortFailed };
                return vec![Effect::Cancel];
            }
            (Event::Press(action), kind) => return self.press(action, kind),
            _ => {}
        }
        Vec::new()
    }

    fn press(&mut self, action: Action, kind: Kind) -> Vec<Effect> {
        use Kind::*;
        match (action, kind) {
            (Action::SendHere, NotHome) => {
                self.allowed = self.net.as_ref().map(|n| n.uuid.clone());
                return self.network(self.net.clone());
            }
            (Action::MarkHome, NotHome) if !self.marking && self.net.as_ref().is_some_and(|n| n.barred.is_none()) => {
                self.marking = true;
                self.mark_failed = false;
                return self.net.clone().map(Effect::MarkHome).into_iter().collect();
            }
            (Action::OpenWifi, Offline | NotHome) => return vec![Effect::OpenWifi],
            (Action::Choose(n), Choose) if self.numbers.contains(&n) && self.chosen.is_none() => {
                self.chosen = Some(n);
                return vec![Effect::Choose(n)];
            }
            (Action::Stop, Waiting | Found | Choose | TapDownload | Sending) => return self.close(),
            (Action::Close, k) if k.over() => return self.close(),
            (Action::Again, k) if k.over() => return vec![Effect::Again],
            // The number is gone from the phone, so nobody can compare it any more.
            (Action::Again, Choose) if self.accepted_first && self.chosen.is_none() => return vec![Effect::Again],
            (Action::Use(way), _) if self.can_choose_way() && (way == Way::Browser || self.at_home()) => {
                self.wanted = way;
                let mut effects = vec![Effect::Remember(way)];
                if way != self.way {
                    effects.push(Effect::Again);
                }
                return effects;
            }
            (Action::BrowserNow, k) if k.over() && self.way == Way::QuickShare => {
                self.wanted = Way::Browser;
                return vec![Effect::Again];
            }
            _ => {}
        }
        Vec::new()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn reach(home: bool) -> Reach {
        Reach { name: "Home-5G".into(), interface: "wlp2s0".into(), address: [192, 168, 1, 20].into(), home, barred: None, wired: false, uuid: "u".into() }
    }

    pub fn file() -> File {
        File { name: "lake.jpg".into(), kind: "JPEG image".into(), mime: "image/jpeg".into(), size: 632_730, readable: true }
    }

    fn end(reason: &str) -> Event {
        Event::End { reason: reason.into(), sent: 0 }
    }

    fn numbers(phones: u8) -> Event {
        Event::Numbers { numbers: vec![12, 47, 83], phones }
    }

    fn started() -> Model {
        let (mut m, effects) = Model::new(file(), Some(reach(true)), None);
        assert_eq!(effects, [Effect::Start(reach(true))]);
        assert_eq!(m.kind, Kind::Starting);
        m.apply(Event::Ready { url: "http://192.168.1.20:40000/#k7qm4xpt9wrd5hcv3tnk".into() }, 100.0);
        assert_eq!(m.kind, Kind::Waiting);
        m
    }

    #[test]
    fn the_whole_way() {
        let mut m = started();
        m.apply(numbers(1), 101.0);
        assert_eq!((m.kind, m.phones), (Kind::Choose, 1));
        assert!(!m.replaceable());
        assert_eq!(m.apply(Event::Press(Action::Choose(47)), 102.0), [Effect::Choose(47)]);
        assert!(m.apply(Event::Press(Action::Choose(12)), 102.0).is_empty(), "one choice only");
        m.apply(Event::Approved(47), 102.0);
        assert_eq!(m.kind, Kind::TapDownload);
        assert!(!m.keep_awake());
        m.apply(Event::Sending { sent: 0 }, 103.0);
        assert!(m.keep_awake());
        m.apply(Event::Sending { sent: 63_273 }, 104.0);
        assert_eq!(m.eta(), Some(9));
        m.apply(Event::Broken { sent: 70_000 }, 105.0);
        assert!(m.broken && m.kind == Kind::Sending && m.keep_awake());
        assert_eq!(m.eta(), None);
        m.apply(end("sent"), 106.0);
        assert_eq!(m.kind, Kind::Sent);
        assert!(!m.keep_awake() && m.replaceable());
    }

    #[test]
    fn second_and_third_phone() {
        let mut m = started();
        for phones in 1..=3 {
            m.apply(numbers(phones), 101.0);
            assert_eq!((m.kind, m.phones), (Kind::Choose, phones));
        }
        m.apply(numbers(4), 101.0);
        assert_eq!(m.phones, 3);
        m.apply(Event::Approved(47), 101.0);
        m.apply(numbers(1), 101.0);
        assert_eq!(m.kind, Kind::TapDownload, "no going back");
    }

    #[test]
    fn end_from_any_live_state() {
        let steps = [numbers(1), Event::Approved(47), Event::Sending { sent: 5 }];
        let ends = [("sent", Kind::Sent), ("wrong_number", Kind::WrongNumber), ("timeout", Kind::TimeOut),
            ("changed", Kind::Changed), ("unreadable", Kind::Unreadable), ("not_finished", Kind::NotFinished)];
        for upto in 0..=steps.len() {
            for (reason, kind) in ends {
                let mut m = started();
                for step in &steps[..upto] {
                    m.apply(step.clone(), 101.0);
                }
                m.apply(end(reason), 102.0);
                assert_eq!(m.kind, kind, "{upto} {reason}");
                assert_eq!(m.apply(Event::Press(Action::Again), 103.0), [Effect::Again]);
                assert_eq!(m.apply(Event::Press(Action::Close), 103.0), [Effect::Hide]);
            }
        }
    }

    fn quick() -> Model {
        let (mut m, effects) = Model::by(Way::QuickShare, file(), Some(reach(true)), None);
        assert_eq!(effects, [Effect::Start(reach(true))]);
        assert_eq!(m.way, Way::QuickShare);
        m.choice = true;
        m.apply(Event::Ready { url: "https://quickshare.google/qrcode#key=x".into() }, 100.0);
        assert_eq!(m.kind, Kind::Waiting);
        m
    }

    fn asked() -> Model {
        let mut m = quick();
        m.apply(Event::Found { name: Some("Test phone".into()) }, 105.0);
        assert!(m.kind == Kind::Found && !m.replaceable() && !m.can_choose_way());
        m.apply(Event::Numbers { numbers: vec![2572, 8140, 396], phones: 1 }, 106.0);
        assert_eq!((m.kind, m.remaining(106.0)), (Kind::Choose, 120));
        m
    }

    #[test]
    fn quick_share_the_whole_way_in_both_orders() {
        for accepted_first in [false, true] {
            let mut m = asked();
            if accepted_first {
                m.apply(Event::AcceptedFirst, 107.0);
                assert!(m.apply(Event::Sending { sent: 5 }, 107.0).is_empty() && m.kind == Kind::Choose, "not before the number");
            }
            assert_eq!(m.apply(Event::Press(Action::Choose(396)), 108.0), [Effect::Choose(396)]);
            if !accepted_first {
                m.apply(Event::Approved(396), 108.0);
                assert_eq!(m.kind, Kind::TapDownload);
            }
            m.apply(Event::Sending { sent: 5 }, 109.0);
            assert!(m.kind == Kind::Sending && m.keep_awake());
            m.apply(Event::Confirming, 110.0);
            assert!(m.confirming && m.sent == m.file.size && m.kind == Kind::Sending, "not sent yet");
            m.apply(end("sent"), 111.0);
            assert_eq!(m.kind, Kind::Sent);
        }
    }

    #[test]
    fn quick_share_ends() {
        for (reason, kind) in [("two", Kind::NotTaken(Why::TwoPhones)), ("unreached", Kind::NotTaken(Why::Unreached)), ("no_session", Kind::NotTaken(Why::NoSession)),
            ("declined", Kind::NotTaken(Why::Declined)), ("no_room", Kind::NotTaken(Why::NoRoom)), ("unsupported", Kind::NotTaken(Why::Unsupported)),
            ("cancelled", Kind::NotTaken(Why::Cancelled)), ("wrong_number", Kind::WrongNumber), ("timeout", Kind::TimeOut), ("not_finished", Kind::NotFinished)]
        {
            let mut m = asked();
            m.apply(end(reason), 107.0);
            assert_eq!(m.kind, kind);
            assert!(m.kind.over() && !m.kind.live() && m.replaceable());
            assert_eq!(m.clone().apply(Event::Press(Action::Again), 108.0), [Effect::Again]);
            assert_eq!(m.wanted, Way::QuickShare, "a new code goes the same way");
            assert_eq!(m.apply(Event::Press(Action::BrowserNow), 108.0), [Effect::Again], "and nothing is written down");
            assert_eq!(m.wanted, Way::Browser);
        }
    }

    #[test]
    fn the_ways_are_chosen_while_nobody_answered() {
        // The other way: written down, and a new code.
        let mut m = started();
        m.choice = true;
        assert_eq!(m.apply(Event::Press(Action::Use(Way::QuickShare)), 101.0), [Effect::Remember(Way::QuickShare), Effect::Again]);
        assert_eq!(m.wanted, Way::QuickShare);
        // The same one: written down, and the code stays.
        assert_eq!(quick().apply(Event::Press(Action::Use(Way::QuickShare)), 101.0), [Effect::Remember(Way::QuickShare)]);
        let mut m = asked();
        assert!(m.apply(Event::Press(Action::Use(Way::Browser)), 107.0).is_empty(), "not once a phone answered");
        assert!(m.apply(Event::Press(Action::BrowserNow), 107.0).is_empty());
        let mut m = started();
        m.choice = false;
        assert!(m.apply(Event::Press(Action::Use(Way::QuickShare)), 101.0).is_empty(), "not in a window without it");
    }

    #[test]
    fn away_from_home_it_is_the_browser_page() {
        let (mut m, effects) = Model::by(Way::QuickShare, file(), Some(reach(false)), None);
        assert!(effects.is_empty() && m.kind == Kind::NotHome);
        assert_eq!(m.apply(Event::Press(Action::SendHere), 1.0), [Effect::Start(reach(false))]);
        assert_eq!((m.way, m.wanted), (Way::Browser, Way::QuickShare));
        m.choice = true;
        m.apply(Event::Ready { url: "u".into() }, 1.0);
        assert!(m.apply(Event::Press(Action::Use(Way::QuickShare)), 2.0).is_empty());
        // Marked as home, it is the way that was asked for.
        let (mut m, _) = Model::by(Way::QuickShare, file(), Some(reach(false)), None);
        m.apply(Event::Press(Action::MarkHome), 1.0);
        m.apply(Event::Marked { code: Some(0), net: Some(reach(true)) }, 2.0);
        assert_eq!((m.kind, m.way), (Kind::Starting, Way::QuickShare));
    }

    #[test]
    fn a_new_code_only_when_the_number_is_gone() {
        let mut m = asked();
        assert!(m.apply(Event::Press(Action::Again), 107.0).is_empty());
        m.apply(Event::AcceptedFirst, 107.0);
        assert_eq!(m.clone().apply(Event::Press(Action::Again), 107.0), [Effect::Again]);
        m.apply(Event::Press(Action::Choose(2572)), 108.0);
        assert!(m.apply(Event::Press(Action::Again), 108.0).is_empty(), "the choice is on its way");
    }

    #[test]
    fn the_hint_comes_after_half_a_minute() {
        let m = quick();
        assert!(!m.quiet(129.9) && m.quiet(130.0));
        assert!(!asked().quiet(500.0));
    }

    /// Every sequence of up to five events: once over it stays over, a hidden window stays hidden,
    /// and nothing reaches a later screen without the steps before it.
    #[test]
    fn every_short_sequence() {
        let alphabet = [
            Event::Network(None), Event::Network(Some(reach(true))), Event::Network(Some(reach(false))),
            Event::Ready { url: "u".into() }, numbers(1), numbers(2), Event::Approved(47), Event::Sending { sent: 1 },
            Event::Broken { sent: 1 }, end("sent"), end("timeout"), end("stopped"), Event::PortFailed, Event::Gone,
            Event::Press(Action::SendHere), Event::Press(Action::Stop), Event::Press(Action::Choose(47)), Event::CloseWindow,
        ];
        let n = alphabet.len();
        let mut count = 0u32;
        for net in [None, Some(reach(true)), Some(reach(false))] {
            for mut word in 0..n.pow(5) {
                let (mut m, _) = Model::new(file(), net.clone(), None);
                let (mut approved, mut ready, mut hidden) = (false, false, false);
                for _ in 0..5 {
                    let event = alphabet[word % n].clone();
                    word /= n;
                    let before = m.kind;
                    let effects = m.apply(event.clone(), 1.0);
                    ready |= m.kind == Kind::Waiting;
                    approved |= m.kind == Kind::TapDownload;
                    if before.over() {
                        assert_eq!(m.kind, before, "{event:?}");
                    }
                    if hidden {
                        assert!(effects.is_empty() && m.kind == before && !m.keep_awake());
                    }
                    hidden |= m.hidden;
                    if matches!(m.kind, Kind::Choose | Kind::TapDownload | Kind::Sending) {
                        assert!(ready);
                    }
                    if m.kind == Kind::Sending {
                        assert!(approved);
                    }
                    assert_eq!(effects.iter().any(|e| matches!(e, Effect::Start(_))), m.kind == Kind::Starting && before != Kind::Starting);
                    count += 1;
                }
            }
        }
        assert!(count > 1_000_000);
    }

    #[test]
    fn another_network_ends_the_code() {
        for (steps, kind) in [(0, Kind::PortFailed), (1, Kind::PortFailed), (2, Kind::PortFailed), (3, Kind::NotFinished)] {
            let mut m = started();
            for step in &[numbers(1), Event::Approved(47), Event::Sending { sent: 5 }][..steps] {
                m.apply(step.clone(), 101.0);
            }
            assert_eq!(m.apply(Event::Moved, 102.0), [Effect::Cancel], "the port closes now, not in 15 seconds");
            assert!(m.kind == kind && m.moved);
            assert!(m.apply(Event::Gone, 103.0).is_empty() && m.kind == kind);
        }
    }

    #[test]
    fn stop_and_close() {
        for stop in [Event::Press(Action::Stop), Event::CloseWindow] {
            let mut m = started();
            m.apply(numbers(1), 1.0);
            assert_eq!(m.apply(stop, 1.0), [Effect::TellStop, Effect::Hide]);
            assert!(m.replaceable(), "a launch during the 15 seconds starts fresh");
            assert!(m.apply(Event::Gone, 1.0).is_empty());
            assert_eq!(m.kind, Kind::Choose);
        }
        let (mut m, _) = Model::new(file(), Some(reach(true)), None);
        assert_eq!(m.apply(Event::CloseWindow, 1.0), [Effect::Cancel, Effect::Hide]);
    }

    #[test]
    fn not_home_and_offline() {
        let (mut m, effects) = Model::new(file(), Some(reach(false)), None);
        assert!(effects.is_empty() && m.kind == Kind::NotHome);
        assert_eq!(m.apply(Event::Press(Action::MarkHome), 1.0), [Effect::MarkHome(reach(false))]);
        assert_eq!(m.apply(Event::Marked { code: Some(0), net: Some(reach(true)) }, 1.0), [Effect::Start(reach(true))]);
        let (mut m, _) = Model::new(file(), Some(reach(false)), None);
        assert_eq!(m.apply(Event::Press(Action::SendHere), 1.0), [Effect::Start(reach(false))]);
        assert_eq!(m.allowed.as_deref(), Some("u"));
        let (mut m, _) = Model::new(file(), None, None);
        assert_eq!(m.kind, Kind::Offline);
        assert_eq!(m.apply(Event::Press(Action::OpenWifi), 1.0), [Effect::OpenWifi]);
        assert_eq!(m.apply(Event::Network(Some(reach(true))), 1.0), [Effect::Start(reach(true))]);
    }

    #[test]
    fn marking_home_waits_for_the_helper() {
        let press = |m: &mut Model| m.apply(Event::Press(Action::MarkHome), 1.0);
        let marked = |code, home| Event::Marked { code, net: Some(reach(home)) };
        let marking = || {
            let (mut m, _) = Model::new(file(), Some(reach(false)), None);
            assert_eq!(press(&mut m), [Effect::MarkHome(reach(false))]);
            m
        };
        let mut m = marking();
        assert!(press(&mut m).is_empty(), "one helper at a time");
        for half in [Some(reach(true)), None] {
            assert!(m.apply(Event::Network(half), 1.0).is_empty() && m.kind == Kind::NotHome);
        }
        assert_eq!(m.apply(marked(Some(0), true), 2.0), [Effect::Start(reach(true))]);

        let mut m = marking();
        assert!(m.apply(marked(Some(126), false), 2.0).is_empty());
        assert!(m.kind == Kind::NotHome && !m.mark_failed);

        for code in [Some(1), Some(127), None] {
            let mut m = marking();
            assert!(m.apply(marked(code, false), 2.0).is_empty());
            assert!(m.kind == Kind::NotHome && m.mark_failed, "{code:?}");
            assert_eq!(press(&mut m).len(), 1, "try again");
            assert!(!m.mark_failed);
        }
    }

    #[test]
    fn ten_minutes_count_from_ready() {
        let m = started();
        assert_eq!(m.remaining(100.0), 600);
        assert_eq!(m.remaining(148.0), 552);
        assert_eq!(m.remaining(5000.0), 0, "after a sleep");
    }

    #[test]
    fn a_file_over_the_limit_starts_nothing() {
        let (m, effects) = Model::new(File { size: LIMIT + 1, ..file() }, Some(reach(true)), None);
        assert!(effects.is_empty(), "no port, no page, no code");
        assert_eq!(m.kind, Kind::TooBig);
        let (mut m, effects) = Model::new(File { size: LIMIT + 1, ..file() }, Some(reach(false)), Some("test".into()));
        assert!(effects.is_empty() && m.kind == Kind::TooBig, "on any network");
        assert!(m.apply(Event::Network(Some(reach(true))), 1.0).is_empty() && m.kind == Kind::TooBig);
        assert_eq!(Model::new(File { size: LIMIT, ..file() }, Some(reach(true)), None).0.kind, Kind::Starting);
    }

    #[test]
    fn an_unreadable_file_starts_nothing() {
        let (m, effects) = Model::new(File { readable: false, ..file() }, Some(reach(true)), None);
        assert!(effects.is_empty());
        assert_eq!(m.kind, Kind::Unreadable);
    }
}
