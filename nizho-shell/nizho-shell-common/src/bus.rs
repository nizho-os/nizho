//! For our own services on D-Bus.

use std::time::Duration;
use zbus::Connection;

/// Wait until this connection answers calls; ask for the bus name only after that.
///
/// zbus starts answering in a task of its own and does not say when it is ready: a call that comes earlier is
/// lost, and whoever made it waits for an answer that never comes. So ask ourselves, again when that call was
/// the lost one, before the name brings the first caller. (`connection::Builder` with `serve_at` and `name`
/// waits by itself; this is for a connection that exists before its object does.)
pub async fn answers(conn: &Connection) -> zbus::Result<()> {
    let me = conn.unique_name().ok_or(zbus::Error::InvalidReply)?;
    for _ in 0..25 {
        let ping = conn.call_method(Some(me), "/", Some("org.freedesktop.DBus.Peer"), "Ping", &());
        if let Ok(reply) = tokio::time::timeout(Duration::from_millis(200), ping).await {
            return reply.map(|_| ());
        }
    }
    Err(zbus::Error::InvalidReply)
}
