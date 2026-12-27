//! What holds the file back.
//!
//! Two answers are needed: the person chooses the phone's four digits on this computer, and the
//! phone accepts. Each is taken once. A wrong number, a refusal, a second try at either, or 120
//! seconds without both shuts the gate until the program ends.
//!
//! The order that works for a person (seen on a real phone, 23 Dec 2026): the phone shows the
//! digits only together with its question, and takes them away at the tap on Accept. So:
//!
//! 1. `channel::Session::introduce` tells the phone the file's name and size and calls `asked`. From
//!    this moment the phone asks, and the window shows its three numbers (`digits`, `three`).
//! 2. The person chooses on the computer while the phone still asks: `choose`.
//! 3. The person taps Accept; the caller reports the phone's answer: `phone_answered`.
//!
//! The phone's answer may also come first, even with no tap at all. Then the contents still
//! wait for the choice, and `standing` says `PhoneFirst`, so the window can say that the phone's
//! digits may be gone and offer a new code.

use crate::clock::Moment;

use subtle::ConstantTimeEq;

use crate::limits;

/// Four decimal digits. Printing one for debugging shows nothing.
#[derive(Clone, Copy)]
pub struct Digits([u8; 4]);

impl Digits {
    pub fn from_number(n: u16) -> Digits {
        let n = n % 10_000;
        Digits([b'0' + (n / 1000) as u8, b'0' + (n / 100 % 10) as u8, b'0' + (n / 10 % 10) as u8, b'0' + (n % 10) as u8])
    }

    /// Exactly four ASCII digits, or nothing.
    pub fn parse(text: &str) -> Option<Digits> {
        let bytes: [u8; 4] = text.as_bytes().try_into().ok()?;
        bytes.iter().all(u8::is_ascii_digit).then_some(Digits(bytes))
    }

    /// For the window, which shows it to the person. Never for a log.
    pub fn text(&self) -> String {
        self.0.iter().map(|b| *b as char).collect()
    }

    fn same(&self, other: &Digits) -> bool {
        self.0.ct_eq(&other.0).into()
    }
}

impl std::fmt::Debug for Digits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Digits(hidden)")
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Answer {
    Waiting,
    Yes,
}

/// The result of choosing a number.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Choice {
    Right,
    Wrong,
    /// A number was chosen before. The gate is now shut whatever this one was.
    Again,
    /// The phone has not been told about the file yet, so it shows no digits. Nothing changed.
    TooEarly,
    /// The time for the question is over, or the gate was shut already.
    TooLate,
}

/// Why the gate is shut for good.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Why {
    WrongNumber,
    ChosenTwice,
    /// The phone declined, or answered a second time, or answered a question it was not asked.
    Phone,
    TimeRanOut,
    /// "Don't send", "Stop", or an error on the connection.
    Stopped,
}

/// Where things stand, for the window. `until` is when the question ends.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Standing {
    /// The phone has not been told about the file: it shows no question and no digits.
    NotAsked,
    /// The phone shows its question with the digits. Now is the time to choose on the computer.
    Asking { until: Moment },
    /// The phone answered before a number was chosen here, with or without a tap. It no longer
    /// shows its digits, so the person may have nothing to compare: the window offers a new code.
    /// The contents still wait for the right number.
    PhoneFirst { until: Moment },
    /// The right number is chosen; the phone has not answered.
    NumberFirst { until: Moment },
    /// Both answers are in. The file may go.
    Open,
    Shut(Why),
}

pub(crate) struct Gate {
    digits: Digits,
    asked: Option<Moment>,
    number: Answer,
    phone: Answer,
    shut: Option<Why>,
}

impl Gate {
    pub(crate) fn new(digits: Digits) -> Gate {
        Gate { digits, asked: None, number: Answer::Waiting, phone: Answer::Waiting, shut: None }
    }

    /// The digits both sides worked out, for the window to show among its three numbers. The
    /// phone shows them only while it asks, and takes them away at the tap on Accept (seen on a
    /// real phone, 23 Dec 2026): show the three numbers as soon as `asked` is called.
    pub fn digits(&self) -> Digits {
        self.digits
    }

    /// The file's name and size have gone to the phone: from now it asks, for 120 seconds.
    /// Called once, by `channel::Session::introduce`.
    pub fn asked(&mut self, now: Moment) {
        if self.asked.is_none() {
            self.asked = Some(now);
        } else {
            self.shut(Why::Stopped);
        }
    }

    fn shut(&mut self, why: Why) {
        if self.shut.is_none() {
            self.shut = Some(why);
        }
    }

    fn until(&self) -> Option<Moment> {
        self.asked.map(|at| at + limits::QUESTION)
    }

    /// Shuts the gate if the question's time is over and it is not open yet.
    fn check_time(&mut self, now: Moment) {
        if !self.open() && self.until().is_some_and(|until| now >= until) {
            self.shut(Why::TimeRanOut);
        }
    }

    /// The person chose a number on this computer.
    pub fn choose(&mut self, chosen: &Digits, now: Moment) -> Choice {
        if self.asked.is_none() && self.shut.is_none() {
            return Choice::TooEarly;
        }
        if self.number != Answer::Waiting {
            // Also after the right one: the gate takes one choice.
            self.number = Answer::Waiting;
            self.shut = Some(self.shut.unwrap_or(Why::ChosenTwice));
            return Choice::Again;
        }
        self.check_time(now);
        if self.shut.is_some() {
            return Choice::TooLate;
        }
        if self.digits.same(chosen) {
            self.number = Answer::Yes;
            Choice::Right
        } else {
            self.shut(Why::WrongNumber);
            Choice::Wrong
        }
    }

    /// The phone answered its question. A refusal, a second answer, or an answer before the
    /// question shuts the gate.
    pub fn phone_answered(&mut self, accepted: bool, now: Moment) {
        self.check_time(now);
        if self.asked.is_none() || !accepted || self.phone != Answer::Waiting {
            self.phone = Answer::Waiting;
            self.shut(Why::Phone);
            return;
        }
        if self.shut.is_none() {
            self.phone = Answer::Yes;
        }
    }

    /// Was the right number chosen, whatever happened since?
    pub fn number_chosen(&self) -> bool {
        self.number == Answer::Yes
    }

    /// "Don't send", "Stop", or any error.
    pub fn close(&mut self) {
        self.number = Answer::Waiting;
        self.shut(Why::Stopped);
    }

    /// May the file's contents leave?
    pub fn open(&self) -> bool {
        self.shut.is_none() && self.asked.is_some() && self.number == Answer::Yes && self.phone == Answer::Yes
    }

    /// Where things stand now. The window asks this after every event and on a timer.
    pub fn standing(&mut self, now: Moment) -> Standing {
        self.check_time(now);
        if let Some(why) = self.shut {
            return Standing::Shut(why);
        }
        let Some(until) = self.until() else { return Standing::NotAsked };
        match (self.number, self.phone) {
            (Answer::Yes, Answer::Yes) => Standing::Open,
            (Answer::Yes, Answer::Waiting) => Standing::NumberFirst { until },
            (Answer::Waiting, Answer::Yes) => Standing::PhoneFirst { until },
            (Answer::Waiting, Answer::Waiting) => Standing::Asking { until },
        }
    }
}

/// Three different numbers for the window, the right one among them at a random place.
pub fn three(right: Digits) -> [Digits; 3] {
    let own = right.text().parse::<u16>().unwrap_or(0);
    let mut out = [right; 3];
    let place = crate::random::below(3);
    let mut used = vec![own];
    for (i, slot) in out.iter_mut().enumerate() {
        if i == place {
            continue;
        }
        let other = loop {
            let [a, b] = crate::random::bytes::<2>();
            let n = u16::from_be_bytes([a, b]);
            // 65,536 is not a multiple of 10,000: drop the top so that every number is as likely.
            if n < 60_000 && !used.contains(&(n % 10_000)) {
                break n % 10_000;
            }
        };
        used.push(other);
        *slot = Digits::from_number(other);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn d(text: &str) -> Digits {
        Digits::parse(text).unwrap()
    }

    fn asked() -> (Gate, Moment) {
        let now = Moment::now();
        let mut gate = Gate::new(d("2572"));
        gate.asked(now);
        (gate, now)
    }

    #[test]
    fn digits_are_four_digits() {
        assert_eq!(Digits::from_number(7).text(), "0007");
        assert_eq!(Digits::from_number(9972).text(), "9972");
        for bad in ["", "123", "12345", "12a4", " 123", "１２３４", "+123"] {
            assert!(Digits::parse(bad).is_none(), "{bad}");
        }
        assert_eq!(format!("{:?}", d("1234")), "Digits(hidden)");
    }

    #[test]
    fn the_usual_order_is_number_then_phone() {
        let (mut gate, now) = asked();
        assert_eq!(gate.standing(now), Standing::Asking { until: now + limits::QUESTION });
        assert_eq!(gate.choose(&d("2572"), now), Choice::Right);
        assert!(!gate.open());
        assert_eq!(gate.standing(now), Standing::NumberFirst { until: now + limits::QUESTION });
        gate.phone_answered(true, now);
        assert!(gate.open());
        assert_eq!(gate.standing(now), Standing::Open);
        // Once open, the question's time no longer matters: a long transfer may go on.
        assert_eq!(gate.standing(now + Duration::from_secs(3600)), Standing::Open);
        assert!(gate.open());
    }

    #[test]
    fn a_phone_that_answers_first_still_waits_for_the_number() {
        let (mut gate, now) = asked();
        gate.phone_answered(true, now);
        assert!(!gate.open());
        assert_eq!(gate.standing(now), Standing::PhoneFirst { until: now + limits::QUESTION });
        assert_eq!(gate.choose(&d("2572"), now), Choice::Right);
        assert!(gate.open());
    }

    #[test]
    fn nothing_can_be_chosen_before_the_phone_is_asked() {
        let now = Moment::now();
        let mut gate = Gate::new(d("2572"));
        assert_eq!(gate.standing(now), Standing::NotAsked);
        assert_eq!(gate.choose(&d("2572"), now), Choice::TooEarly);
        assert!(!gate.open());
        // It cost nothing: the real choice still counts.
        gate.asked(now);
        assert_eq!(gate.choose(&d("2572"), now), Choice::Right);
    }

    #[test]
    fn an_answer_to_a_question_never_asked_shuts_it() {
        let now = Moment::now();
        let mut gate = Gate::new(d("2572"));
        gate.phone_answered(true, now);
        assert_eq!(gate.standing(now), Standing::Shut(Why::Phone));
        gate.asked(now);
        assert_eq!(gate.choose(&d("2572"), now), Choice::TooLate);
        assert!(!gate.open());
    }

    #[test]
    fn a_wrong_number_shuts_it_for_good() {
        let (mut gate, now) = asked();
        gate.phone_answered(true, now);
        assert_eq!(gate.choose(&d("8140"), now), Choice::Wrong);
        assert_eq!(gate.standing(now), Standing::Shut(Why::WrongNumber));
        assert_eq!(gate.choose(&d("2572"), now), Choice::TooLate);
        assert!(!gate.open());
    }

    #[test]
    fn a_second_choice_shuts_it_even_after_the_right_one() {
        let (mut gate, now) = asked();
        gate.phone_answered(true, now);
        assert_eq!(gate.choose(&d("2572"), now), Choice::Right);
        assert!(gate.open());
        assert_eq!(gate.choose(&d("2572"), now), Choice::Again);
        assert!(!gate.open());
        assert_eq!(gate.standing(now), Standing::Shut(Why::ChosenTwice));
    }

    #[test]
    fn a_refusal_or_a_second_answer_from_the_phone_shuts_it() {
        let (mut gate, now) = asked();
        gate.choose(&d("2572"), now);
        gate.phone_answered(false, now);
        assert_eq!(gate.standing(now), Standing::Shut(Why::Phone));
        gate.phone_answered(true, now);
        assert!(!gate.open());

        let (mut gate, now) = asked();
        gate.choose(&d("2572"), now);
        gate.phone_answered(true, now);
        assert!(gate.open());
        gate.phone_answered(true, now);
        assert!(!gate.open());
        assert_eq!(gate.standing(now), Standing::Shut(Why::Phone));
    }

    #[test]
    fn the_question_ends_after_two_minutes() {
        let (mut gate, now) = asked();
        let late = now + limits::QUESTION;
        assert_eq!(gate.choose(&d("2572"), late), Choice::TooLate);
        assert_eq!(gate.standing(late), Standing::Shut(Why::TimeRanOut));

        let (mut gate, now) = asked();
        assert_eq!(gate.choose(&d("2572"), now + Duration::from_secs(119)), Choice::Right);
        gate.phone_answered(true, now + limits::QUESTION);
        assert!(!gate.open());
        assert_eq!(gate.standing(now), Standing::Shut(Why::TimeRanOut));

        let (mut gate, now) = asked();
        gate.phone_answered(true, now);
        assert_eq!(gate.standing(now + Duration::from_secs(121)), Standing::Shut(Why::TimeRanOut));
    }

    #[test]
    fn close_and_a_second_asking_shut_it() {
        let (mut gate, now) = asked();
        gate.choose(&d("2572"), now);
        gate.phone_answered(true, now);
        gate.close();
        assert!(!gate.open());
        assert_eq!(gate.standing(now), Standing::Shut(Why::Stopped));

        let (mut gate, now) = asked();
        gate.asked(now);
        assert_eq!(gate.choose(&d("2572"), now), Choice::TooLate);
    }

    #[test]
    fn no_order_of_calls_opens_it_without_the_right_number() {
        // Every sequence of up to 6 calls from a small set: open only if the first choice made
        // after asking was the right one, and the phone said yes exactly once after asking.
        let calls = 5u32;
        for length in 1..=6u32 {
            for mut code in 0..calls.pow(length) {
                let now = Moment::now();
                let mut gate = Gate::new(d("2572"));
                let (mut is_asked, mut right, mut choices, mut yes, mut other) = (false, false, 0, 0, false);
                for _ in 0..length {
                    match code % calls {
                        0 if !is_asked => {
                            gate.asked(now);
                            is_asked = true;
                        }
                        0 => {
                            gate.asked(now);
                            other = true;
                        }
                        1 => {
                            let result = gate.choose(&d("2572"), now);
                            if is_asked || other {
                                choices += 1;
                                right |= result == Choice::Right;
                            }
                        }
                        2 => {
                            gate.choose(&d("2573"), now);
                            if is_asked || other {
                                choices += 1;
                            }
                        }
                        3 => {
                            gate.phone_answered(true, now);
                            if is_asked {
                                yes += 1;
                            } else {
                                other = true;
                            }
                        }
                        _ => {
                            gate.phone_answered(false, now);
                            other = true;
                        }
                    }
                    code /= calls;
                }
                let should = is_asked && right && choices == 1 && yes == 1 && !other;
                assert_eq!(gate.open(), should, "length {length}");
            }
        }
    }

    #[test]
    fn the_three_numbers_differ_and_hold_the_right_one() {
        let mut places = [0; 3];
        for _ in 0..300 {
            let right = Digits::from_number(u16::from_be_bytes(crate::random::bytes::<2>()) % 10_000);
            let shown = three(right).map(|d| d.text());
            assert!(shown[0] != shown[1] && shown[1] != shown[2] && shown[0] != shown[2]);
            places[shown.iter().position(|t| *t == right.text()).unwrap()] += 1;
        }
        assert!(places.iter().all(|n| *n > 50), "{places:?}");
    }
}
