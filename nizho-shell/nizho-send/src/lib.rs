//! "Send to phone", without the screen: what is shown when, the file, the network, the code and the
//! two programs the window runs. Nothing here needs GTK.

pub mod code;
pub mod files;
pub mod hotspot;
pub mod net;
pub mod screen;
pub mod session;
pub mod view;
pub mod way;

/// Seconds since the computer started, counting the time it slept.
pub fn since_boot() -> f64 {
    // SAFETY: clock_gettime fills the struct.
    let t = unsafe {
        let mut t: libc::timespec = std::mem::zeroed();
        libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut t);
        t
    };
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}
