//! An invented computer for the Overview's preview and tests.

use nizho_dashboard::checks::now_secs;

/// A computer that does not exist, for the Overview.
pub struct Machine {
    view: String,
}

impl Machine {
    /// `good`, `attention` (little space, an update waiting), `desktop` (no battery) or `unread`.
    pub fn new(view: &str) -> Machine {
        Machine { view: view.into() }
    }
}

impl crate::overview::Machine for Machine {
    fn has_battery(&self) -> bool {
        self.view != "desktop"
    }
    fn read(&self) -> crate::overview::Computer {
        use nizho_update::status::{Deployment, UpdateStatus};
        if self.view == "unread" {
            return crate::overview::Computer { updates: Some(Err("preview".into())), ..Default::default() };
        }
        let waiting = self.view == "attention";
        let deployment = |v: &str| Deployment { version: Some(v.into()), image: None, download_only: false };
        let status = UpdateStatus {
            installed: deployment("44.20261222.0"),
            staged: waiting.then(|| deployment("44.20261225.0")),
            restart_needed: waiting,
            rollback_available: true,
            rollback_queued: false,
            read_only: false,
            available: None,
            next_digest: None,
            previous_digest: None,
            newest_built: None, running_digest: None, running_built: None, previous_built: None, waiting_built: None, older: None,
        };
        let day = now_secs() - 86_400;
        crate::overview::Computer {
            updates: Some(Ok((status, std::time::SystemTime::now() - std::time::Duration::from_secs(1800)))),
            failed: None,
            left: None,
            apps: crate::app_update::parse_record(&format!("time={day}\nresult=updated\ncount=3\n")),
            battery: (self.view != "desktop").then(|| crate::overview::Battery {
                percent: Some(72.0), state: 2, to_empty: 11_400, to_full: 0, capacity: Some(91.0), limit: Some(80),
            }),
            space: Some((if waiting { 6_000_000_000 } else { 148_000_000_000 }, 476_000_000_000)),
        }
    }
}
