//! The computer name. A name the person gave this computer stays, however it was given: with
//! hostnamectl, in another program or in the file. nizhod sets a name only where there is none
//! that can be used, and once when setup chose one (nizho-oobe-apply writes it into nizhod.toml).

use std::path::{Path, PathBuf};

use crate::config::{is_host_name, Config, HostnameConfig};
use crate::error::NizhodError;
use crate::record::{Entry, Is, Store};
use crate::state::SharedState;
use super::AsyncEnforcer;

const STATIC_HOSTNAME_FILE: &str = "/etc/hostname";

pub struct HostnameEnforcer {
    /// The name chosen in setup, else "nizho".
    default: String,
    /// Where the static name is stored. Reading it directly costs no process;
    /// `hostnamectl --static` read the same file and woke systemd-hostnamed.
    file: PathBuf,
    tool: String,
    record: Store,
}

impl HostnameEnforcer {
    pub fn new(cfg: &Config) -> Self {
        Self { default: cfg.hostname.name.clone(), file: STATIC_HOSTNAME_FILE.into(), tool: "hostnamectl".into(), record: crate::record::store() }
    }

    /// The name in use when it is to stay. None when nizhod has to set one: the file is missing or
    /// empty, holds no host name or "localhost", or setup chose a name that was not set yet.
    fn kept(&self) -> Option<String> {
        let name = static_name(&self.file).filter(|n| is_host_name(n) && !is_localhost(n))?;
        let from_setup = name != self.default && match self.record.name_set() {
            Some(set) => set != self.default,
            // Nothing is known, as after an update: only the name every computer starts with goes.
            None => name == HostnameConfig::default().name,
        };
        (!from_setup).then_some(name)
    }

    /// Sets the name in the file and the one in use now. The pretty name is the person's.
    async fn set(&self, name: &str) -> Result<(), NizhodError> {
        crate::command::run(&self.tool, &["set-hostname", "--static", "--transient", name]).await?;
        Ok(())
    }

    async fn set_default(&self) -> Result<(), NizhodError> {
        self.set(&self.default).await?;
        self.record.set_name(&self.default);
        Ok(())
    }
}

fn is_localhost(name: &str) -> bool {
    name.eq_ignore_ascii_case("localhost") || name.eq_ignore_ascii_case("localhost.localdomain")
}

/// The first line of the file, trimmed; None when it is missing or empty.
fn static_name(file: &Path) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let name = text.lines().next().unwrap_or("").trim();
    (!name.is_empty()).then(|| name.to_owned())
}

#[async_trait::async_trait]
impl AsyncEnforcer for HostnameEnforcer {
    fn name(&self) -> &'static str { "hostname" }

    /// Also run when somebody asks for all settings again: a name that is to stay stays then too.
    async fn enforce(&self) -> Result<(), NizhodError> {
        if self.kept().is_some() { return Ok(()); }
        self.set_default().await
    }

    async fn update_state(&self, state: &SharedState) {
        let kept = self.kept();
        // Seen once: a name given from now on is the person's.
        if kept.is_some() { self.record.set_name(&self.default); }
        let mut st = state.write().await;
        st.hostname_privacy = kept.is_some();
        st.settings.retain(|e| e.id != "hostname");
        if let Some(name) = kept {
            let chosen = name != self.default;
            st.settings.push(Entry {
                id: "hostname", scope: String::new(), label: String::new(), default: self.default.clone(), in_use: name, chosen,
                state: if chosen { Is::Changed } else { Is::Right },
                more: [("setup", if self.default == HostnameConfig::default().name { "no" } else { "yes" }.to_string())].into(),
            });
        }
    }

    /// The person asked for it: their name goes and the default comes back.
    async fn put_back(&self) -> Result<(), NizhodError> {
        self.set_default().await?;
        crate::log::log_event("hostname", "put-back", &format!("Changed back to \u{201c}{}\u{201d}", self.default));
        Ok(())
    }

    async fn use_again(&self) -> Result<(), NizhodError> {
        match self.record.missing("hostname").filter(|n| is_host_name(n) && !is_localhost(n)) {
            Some(name) => self.set(&name).await,
            None => Err(NizhodError::Enforce("no name to use again".into())),
        }
    }

    // check_covers_repair stays false: the check reads /etc/hostname, not the name in use now.

    /// enforce() sets everything the check reads: if that is wrong again, somebody else changed it.
    fn finding(&self) -> Option<String> { None }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::NizhodState;
    use std::sync::Arc;

    /// A computer with a stand-in for hostnamectl that writes the name into the file.
    struct Computer { dir: PathBuf, state: SharedState }

    impl Computer {
        fn new(tag: &str, name: Option<&str>) -> Self {
            let dir = std::env::temp_dir().join(format!("nizhod-hostname-test-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let tool = dir.join("hostnamectl");
            crate::command::write_program(&tool, &format!("#!/bin/sh\necho \"$*\" >> '{0}/calls'\necho \"$4\" > '{0}/hostname'\n", dir.display()));
            let c = Computer { dir, state: Arc::new(tokio::sync::RwLock::new(NizhodState::default())) };
            if let Some(name) = name { c.write(name); }
            c
        }
        fn write(&self, name: &str) { std::fs::write(self.dir.join("hostname"), name).unwrap(); }
        /// nizhod as it starts, with this name in nizhod.toml.
        fn nizhod(&self, chosen: &str) -> HostnameEnforcer {
            HostnameEnforcer { default: chosen.into(), file: self.dir.join("hostname"), tool: self.dir.join("hostnamectl").display().to_string(), record: Store::at(&self.dir.join("record.toml")) }
        }
        /// One check as reconcile.rs does it. Returns the name afterwards.
        async fn check(&self, e: &HostnameEnforcer) -> String {
            e.update_state(&self.state).await;
            if !self.state.read().await.hostname_privacy {
                e.enforce().await.unwrap();
                e.update_state(&self.state).await;
            }
            assert!(self.state.read().await.hostname_privacy);
            static_name(&self.dir.join("hostname")).unwrap()
        }
        fn calls(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.join("calls")).unwrap_or_default().lines().map(String::from).collect()
        }
        async fn entry(&self) -> std::collections::HashMap<String, String> {
            let st = self.state.read().await;
            let mine: Vec<_> = st.settings.iter().filter(|e| e.id == "hostname").collect();
            assert_eq!(mine.len(), 1);
            mine[0].map()
        }
    }

    #[tokio::test]
    async fn a_name_an_administrator_gives_stays_over_a_restart_and_an_update() {
        let c = Computer::new("stays", Some("nizho\n"));
        let e = c.nizhod("nizho");
        assert_eq!(c.check(&e).await, "nizho");
        assert_eq!(["default", "in_use", "chosen", "state"].map(|k| c.entry_value(k)), ["nizho", "nizho", "no", "right"]);
        c.write("asha-laptop\n");
        for _ in 0..3 { assert_eq!(c.check(&e).await, "asha-laptop"); }
        // Somebody asks for all settings again: that is not about the name.
        e.enforce().await.unwrap();
        assert_eq!(["default", "in_use", "chosen", "state"].map(|k| c.entry_value(k)), ["nizho", "asha-laptop", "yes", "changed"]);
        // A restart, and an update from a nizhod that kept no record.
        assert_eq!(c.check(&c.nizhod("nizho")).await, "asha-laptop");
        std::fs::remove_file(c.dir.join("record.toml")).unwrap();
        assert_eq!(c.check(&c.nizhod("nizho")).await, "asha-laptop");
        assert!(c.calls().is_empty(), "{:?}", c.calls());
        // A name with capitals or with a domain is one too.
        for name in ["Asha-PC", "laptop.example.net", "a", "4711"] {
            c.write(name);
            assert_eq!(c.check(&e).await, name);
        }
    }

    #[tokio::test]
    async fn a_name_is_set_where_there_is_none_to_use() {
        for (i, name) in [None, Some(""), Some("\n  \n"), Some("localhost\n"), Some("LocalHost.localdomain"), Some("no good"), Some("-x"), Some("a..b"), Some("\u{e4}pfel")].into_iter().enumerate() {
            let c = Computer::new(&format!("none{i}"), name);
            assert_eq!(c.check(&c.nizhod("nizho")).await, "nizho", "{name:?}");
            // The pretty name is left alone.
            assert_eq!(c.calls(), ["set-hostname --static --transient nizho"], "{name:?}");
        }
    }

    #[tokio::test]
    async fn the_name_chosen_in_setup_is_set_once() {
        // The first start, then setup writes a name into nizhod.toml and restarts the computer.
        let c = Computer::new("setup", None);
        assert_eq!(c.check(&c.nizhod("nizho")).await, "nizho");
        assert_eq!(c.check(&c.nizhod("kitchen")).await, "kitchen");
        assert_eq!((c.entry_value("default"), c.entry_value("chosen"), c.entry_value("setup")), ("kitchen".into(), "no".into(), "yes".into()));
        // Changed later: that one stays.
        c.write("study");
        assert_eq!(c.check(&c.nizhod("kitchen")).await, "study");
        // The record could not be written, or is gone: a name every computer starts with is not a choice.
        let c = Computer::new("setup-norecord", Some("nizho"));
        assert_eq!(c.check(&c.nizhod("kitchen")).await, "kitchen");
    }

    #[tokio::test]
    async fn put_back_sets_the_default_and_it_is_told_again_when_it_changes_again() {
        let c = Computer::new("back", Some("asha-laptop"));
        let e = c.nizhod("nizho");
        c.check(&e).await;
        e.put_back().await.unwrap();
        assert_eq!(c.check(&e).await, "nizho");
        assert_eq!(c.entry_value("chosen"), "no");
        assert_eq!(c.calls().len(), 1);
    }

    impl Computer {
        fn entry_value(&self, key: &str) -> String {
            futures_now(self.entry()).remove(key).unwrap()
        }
    }
    /// The lock is free here, so the future is ready at once.
    fn futures_now<T>(f: impl std::future::Future<Output = T>) -> T {
        let mut f = std::pin::pin!(f);
        match f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) {
            std::task::Poll::Ready(v) => v,
            std::task::Poll::Pending => panic!("the lock is held"),
        }
    }
}
