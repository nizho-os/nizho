//! Made-up values for the Desktop and General pages: nothing is read or changed.

use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gtk4::prelude::*;

use crate::bar::Bar;
use crate::desktop_page::{Desktop, Projects, Rest, Switch, TopBar, COPIED, COPIED_SUB};
use crate::general_page::{General, Open};
use crate::{desktop, general, sign_in};

/// A switch that starts `on`; with `works` false a change is refused.
pub fn switch(title: &'static str, subtitle: &'static str, on: bool, works: bool) -> Switch {
    let value = Arc::new(AtomicBool::new(on));
    let read = value.clone();
    Switch {
        title,
        subtitle,
        get: Arc::new(move || read.load(Ordering::SeqCst)),
        set: Arc::new(move |to| {
            if works { value.store(to, Ordering::SeqCst) }
            works
        }),
    }
}

/// The page as drawn; with `refuse` the privacy notices cannot be changed.
pub fn desktop(refuse: bool) -> Desktop {
    let programs = desktop::AUTOSTARTS.iter().map(|a| switch(a.title, a.subtitle, true, !(refuse && a.file == "nizho-privacy-tray.desktop"))).collect();
    let helpers = desktop::SCRIPTS.iter().map(|s| switch(s.title, s.subtitle, true, true)).collect();
    // NIZHO_DEMO_BAR=chosen: the bar hidden and Crest always there, as in the drawing of 25 Dec; else as they start
    let chosen = std::env::var("NIZHO_DEMO_BAR").is_ok_and(|v| v == "chosen");
    let hidden = Arc::new(AtomicBool::new(chosen));
    let read = hidden.clone();
    let top_bar = Some(TopBar {
        now: Arc::new(move || Some(if read.load(Ordering::SeqCst) { Bar::Hidden } else { Bar::Shown })),
        set: Arc::new(move |to, _| { hidden.store(to, Ordering::SeqCst); true }),
        opens_crest: Arc::new(|| true),
        dots: Arc::new(|| true),
        watch: None,
        missing: Arc::new(|| Some((0, 1))),
        back: Arc::new(|| true),
    });
    let always = Arc::new(AtomicBool::new(chosen));
    let read = always.clone();
    let rest = Some(Rest { always: Arc::new(move || read.load(Ordering::SeqCst)), set: Arc::new(move |to| { always.store(to, Ordering::SeqCst); true }) });
    let copied = Some(switch(COPIED, COPIED_SUB, false, true));
    let projects = Some(Projects { folders: Arc::new(|| vec!["/nowhere/kolam".into()]), add: Arc::new(|_| Ok(())), remove: Arc::new(|_| true), choose: Rc::new(|_, _| {}) });
    Desktop { top_bar, rest, programs, crest: Some(switch(desktop::CREST_TITLE, desktop::CREST_SUBTITLE, true, true)), copied, projects, helpers, change_key: Rc::new(|| {}) }
}

fn open(rows: &[crate::devices::Device]) -> Vec<Open> {
    rows.iter().map(|d| Open { title: d.title, sub: d.opens, now: None, run: Rc::new(|| {}) }).collect()
}

pub fn general() -> General {
    let starts = sign_in::SignIn::new();
    let facts = [("Name", "nizho"), ("Model", "Example Book 14"), ("Nizho version", "0.1.0-dp1"), ("Build", "44.20261225.0"), ("Kernel", "7.1.8-200.fc44.x86_64"),
        ("Processor", "13th Gen Intel Core i5-13420H"), ("Memory", "16.4 GB usable"), ("Storage", "20 GB free of 34 GB")];
    General {
        still_asks: Some("When the screen is locked and after sleep."),
        language: open(general::LANGUAGE_AND_TIME),
        accounts: open(general::ACCOUNTS_AND_APPS),
        screen: open(general::SCREEN_AND_POWER),
        starts: Rc::new(move || starts.view().upcast()),
        facts: facts.iter().map(|(k, v)| (*k, v.to_string())).collect(),
        guides: Rc::new(|| {}),
        report: Rc::new(|| {}),
    }
}
