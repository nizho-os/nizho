mod command;
mod config;
mod recheck;
mod reconcile;
mod record;
mod enforcers;
mod error;
mod firewalld_ask;
mod firewalld_watch;
mod ipc;
pub mod log;
mod score;
mod sleep_watch;
mod state;

use std::sync::Arc;
use std::time::Duration;
use tracing::info;

use ipc::NizhodIface;
use state::{NizhodState, SharedState};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_target(false)
        .without_time()
        .init();

    info!("nizhod starting");
    log::log_event("system", "started", "Nizho privacy daemon started");

    let cfg = config::Config::load();

    let firewall = enforcers::firewall::FirewallEnforcer::new(&cfg);
    let firewall_changed = firewall.changed_flag();
    let firewall_watching = firewall.watching_flag();
    let enforcers: Arc<Vec<Box<dyn enforcers::AsyncEnforcer>>> = Arc::new(vec![
        Box::new(enforcers::mac::MacEnforcer::new(&cfg)),
        Box::new(enforcers::dns::DnsEnforcer::new(&cfg)),
        Box::new(enforcers::hostname::HostnameEnforcer::new(&cfg)),
        Box::new(enforcers::ipv6::Ipv6Enforcer::new(&cfg)),
        Box::new(firewall),
        Box::new(enforcers::sandbox::SandboxEnforcer::new()),
    ]);

    let shared: SharedState = Arc::new(tokio::sync::RwLock::new(NizhodState::default()));

    let enforcement_lock = Arc::new(tokio::sync::Mutex::new(()));
    let failed = reconcile::reconcile_at_start(&enforcers, &shared).await;
    // Plain counts only: Nizho never presents privacy as a score.
    log::log_event("system", "ready", &match failed.len() {
        0 if shared.read().await.real_mac_chosen =>
            "Startup check finished: every setting confirmed, except that a network set to use the real address sees it".to_string(),
        0 => "Startup check finished: every setting confirmed".to_string(),
        1 => "Startup check finished: 1 setting not confirmed".to_string(),
        n => format!("Startup check finished: {n} settings not confirmed"),
    });

    let recheck = Arc::new(tokio::sync::Notify::new());
    // Register D-Bus service
    let _conn = zbus::connection::Builder::system()?
        .name("org.nizho.nizhod")?
        .serve_at("/org/nizho/nizhod", NizhodIface {
            state:     shared.clone(),
            enforcers: enforcers.clone(),
            enforcement_lock: enforcement_lock.clone(),
            recheck: recheck.clone(),
        })?
        .build()
        .await?;

    // Nobody listened to firewalld until now, so what the first pass could not confirm is looked at once more.
    if failed.iter().any(|name| name == "firewall") {
        firewall_changed.store(true, std::sync::atomic::Ordering::SeqCst);
    }
    // Check the firewall when firewalld reports a change (the full check also runs every 10 minutes).
    firewalld_watch::spawn(enforcers.clone(), shared.clone(), enforcement_lock.clone(), firewall_changed, firewall_watching);

    // Check DNS when a network comes up. Until now nobody could say so, so look once.
    recheck.notify_one();
    tokio::spawn(recheck::run(recheck, enforcers.clone(), shared.clone(), enforcement_lock.clone()));

    // Where the clock runs on during sleep, systemd's watchdog would end nizhod at waking (sleep_watch.rs).
    sleep_watch::spawn();

    // Notify systemd we're ready. unset_env must stay false — unsetting
    // NOTIFY_SOCKET here would silence every later watchdog keepalive and
    // systemd would kill us on schedule (WatchdogSec) forever.
    let _ = sd_notify::notify(false, &[sd_notify::NotifyState::Ready]);

    info!(unconfirmed = failed.len(), "nizhod ready");

    // Fixed, bounded retry cadence avoids spinning on small machines. Each
    // control is checked independently; healthy controls are not reapplied.
    let interval = Duration::from_secs(cfg.check_interval_secs.clamp(10, 60));
    // Right after boot a slow control (firewalld on a USB stick) can miss its
    // first check. Re-check quickly a few times so a transient miss clears in
    // seconds, not after a full interval. Healthy controls are not reapplied.
    let mut quick_rechecks = if failed.is_empty() { 0 } else { 4 };
    loop {
        if quick_rechecks > 0 {
            quick_rechecks -= 1;
            tokio::time::sleep(Duration::from_secs(5)).await;
        } else {
            tokio::time::sleep(interval).await;
        }
        let _guard = enforcement_lock.lock().await;
        reconcile::reconcile(&enforcers, &shared, false).await;
        let _ = sd_notify::notify(false, &[sd_notify::NotifyState::Watchdog]);
    }
}
