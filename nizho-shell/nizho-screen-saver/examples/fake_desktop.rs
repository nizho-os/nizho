//! Stands in, on a private bus, for the lock screen, PowerDevil and meeting mode in
//! scripts/test-screen-saver-gate.py. The test sets the state with files in `$FAKE_DIR`:
//! `locked`, `inhibited`, `meeting` (present = on), `about-to-lock` (emits the signal once),
//! `sending` (Phone Transfer is busy; `sending-over`: its window is open and nothing is sent),
//! `error-locked` (GetActive fails), `locked-quietly` (locked, without the signal) and
//! `hang-inhibited` (HasInhibition never answers).

use std::path::PathBuf;
use std::time::Duration;
use zbus::object_server::SignalEmitter;

fn has(name: &str) -> bool {
    std::env::var_os("FAKE_DIR").is_some_and(|d| PathBuf::from(d).join(name).exists())
}

struct Lock;

#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl Lock {
    fn get_active(&self) -> zbus::fdo::Result<bool> {
        if has("error-locked") {
            return Err(zbus::fdo::Error::Failed("no".into()));
        }
        Ok(has("locked"))
    }

    #[zbus(signal)]
    async fn active_changed(emitter: &SignalEmitter<'_>, active: bool) -> zbus::Result<()>;
}

struct KdeLock;

#[zbus::interface(name = "org.kde.screensaver")]
impl KdeLock {
    #[zbus(signal)]
    async fn about_to_lock(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

struct Agent;

#[zbus::interface(name = "org.kde.Solid.PowerManagement.PolicyAgent")]
impl Agent {
    async fn has_inhibition(&self, types: u32) -> bool {
        if has("hang-inhibited") {
            std::future::pending::<()>().await;
        }
        types & 4 != 0 && has("inhibited")
    }
}

struct Transfer;

#[zbus::interface(name = "org.gtk.Application")]
impl Transfer {
    #[zbus(property)]
    fn busy(&self) -> bool {
        has("sending")
    }
}

#[tokio::main]
async fn main() -> zbus::Result<()> {
    let conn = zbus::connection::Builder::session()?
        .serve_at("/ScreenSaver", Lock)?
        .serve_at("/ScreenSaver", KdeLock)?
        .serve_at("/org/kde/Solid/PowerManagement/PolicyAgent", Agent)?
        .serve_at("/org/nizho/send", Transfer)?
        .name("org.freedesktop.ScreenSaver")?
        .name("org.kde.Solid.PowerManagement.PolicyAgent")?
        .build()
        .await?;
    println!("ready");
    let screensaver = conn.object_server().interface::<_, Lock>("/ScreenSaver").await?;
    let kde = conn.object_server().interface::<_, KdeLock>("/ScreenSaver").await?;
    let (mut locked, mut about, mut meeting, mut sending) = (false, false, false, false);
    loop {
        tokio::time::sleep(Duration::from_millis(30)).await;
        // `locked-quietly` changes what GetActive says without the signal.
        let now = has("locked") && !has("locked-quietly");
        if now != locked {
            locked = now;
            Lock::active_changed(screensaver.signal_emitter(), now).await?;
        }
        if has("about-to-lock") != about {
            about = !about;
            if about {
                KdeLock::about_to_lock(kde.signal_emitter()).await?;
            }
        }
        if (has("sending") || has("sending-over")) != sending {
            sending = !sending;
            if sending {
                conn.request_name("org.nizho.send").await?;
            } else {
                conn.release_name("org.nizho.send").await?;
            }
        }
        if has("meeting") != meeting {
            meeting = !meeting;
            if meeting {
                conn.request_name("org.nizho.Meeting1").await?;
            } else {
                conn.release_name("org.nizho.Meeting1").await?;
            }
        }
    }
}
