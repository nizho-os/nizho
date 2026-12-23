//! Time for the auto-off: a clock that keeps counting while the computer is asleep and that a
//! changed date or time zone does not move (`CLOCK_BOOTTIME`), and the rule that decides.

use std::time::Duration;

#[allow(async_fn_in_trait)]
pub trait Clock {
    /// Time since the computer started, sleep included.
    fn now(&self) -> Duration;
    /// Wait until that much of the same time has passed.
    async fn sleep(&self, time: Duration);
}

/// The kernel's `CLOCK_BOOTTIME`. `sleep` uses a timer on that clock, so a wait that ends while
/// the computer is asleep is over as soon as it wakes: nothing is polled.
pub struct BootClock;

impl Clock for BootClock {
    fn now(&self) -> Duration {
        let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `ts` is a valid timespec to write to.
        unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut ts) };
        Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
    }

    async fn sleep(&self, time: Duration) {
        if boot_timer(time).await.is_err() {
            // No timer could be made: fall back to a wait that does not count sleep. The caller
            // compares `now()` afterwards, so the result is late at worst, never early.
            tokio::time::sleep(time).await;
        }
    }
}

async fn boot_timer(time: Duration) -> std::io::Result<()> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    // SAFETY: plain system calls; the descriptor is owned from the moment it is checked.
    let raw = unsafe { libc::timerfd_create(libc::CLOCK_BOOTTIME, libc::TFD_NONBLOCK | libc::TFD_CLOEXEC) };
    if raw < 0 { return Err(std::io::Error::last_os_error()); }
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    let time = time.max(Duration::from_nanos(1)); // all zeros would switch the timer off
    let spec = libc::itimerspec {
        it_interval: libc::timespec { tv_sec: 0, tv_nsec: 0 },
        it_value: libc::timespec { tv_sec: time.as_secs() as libc::time_t, tv_nsec: time.subsec_nanos() as _ },
    };
    if unsafe { libc::timerfd_settime(fd.as_raw_fd(), 0, &spec, std::ptr::null_mut()) } < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let fd = tokio::io::unix::AsyncFd::with_interest(fd, tokio::io::Interest::READABLE)?;
    loop {
        let mut guard = fd.readable().await?;
        let mut count = 0u64;
        let n = unsafe { libc::read(fd.get_ref().as_raw_fd(), (&mut count as *mut u64).cast(), 8) };
        if n == 8 { return Ok(()); }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::WouldBlock { return Err(e); }
        guard.clear_ready();
    }
}

/// How often the joined devices are counted while the hotspot is on.
pub const CHECK: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// Leave it on and look again after this long.
    Stay(Duration),
    TurnOff,
}

/// Off after `limit` with no device joined. Time asleep counts.
#[derive(Debug, Clone)]
pub struct IdleTimer {
    limit: Option<Duration>,
    last_device: Duration,
}

impl IdleTimer {
    pub fn new(limit: Option<Duration>, now: Duration) -> Self { IdleTimer { limit, last_device: now } }

    pub fn set_limit(&mut self, limit: Option<Duration>) { self.limit = limit; }

    /// `devices`: how many are joined now; `None` when they could not be counted, which counts as
    /// nobody (so a hotspot that cannot be watched still turns itself off, unless the choice is "never").
    pub fn observe(&mut self, now: Duration, devices: Option<usize>) -> Tick {
        if devices.unwrap_or(0) > 0 || now < self.last_device { self.last_device = now; }
        let Some(limit) = self.limit else { return Tick::Stay(CHECK) };
        let idle = now - self.last_device;
        if idle >= limit { Tick::TurnOff } else { Tick::Stay(CHECK.min(limit - idle)) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: fn(u64) -> Duration = Duration::from_secs;

    #[test]
    fn every_choice_turns_off_at_its_minute_and_not_before() {
        for minutes in [5u64, 10, 30, 60] {
            let mut t = IdleTimer::new(Some(S(minutes * 60)), S(1000));
            let mut now = S(1000);
            let mut ticks = 0;
            while let Tick::Stay(wait) = t.observe(now, Some(0)) {
                assert!(wait <= CHECK && wait > Duration::ZERO);
                now += wait;
                ticks += 1;
            }
            assert_eq!(now, S(1000 + minutes * 60), "{minutes} minutes");
            assert_eq!(ticks, minutes * 2);
        }
    }

    #[test]
    fn never_stays_on() {
        let mut t = IdleTimer::new(None, S(0));
        for hour in 0..1000 { assert_eq!(t.observe(S(hour * 3600), Some(0)), Tick::Stay(CHECK)); }
    }

    #[test]
    fn a_joined_device_starts_the_count_again() {
        let mut t = IdleTimer::new(Some(S(300)), S(0));
        assert_eq!(t.observe(S(290), Some(1)), Tick::Stay(CHECK));
        assert_eq!(t.observe(S(580), Some(0)), Tick::Stay(S(10)));
        assert_eq!(t.observe(S(590), Some(0)), Tick::TurnOff);
    }

    #[test]
    fn time_asleep_counts() {
        // The clock is CLOCK_BOOTTIME: after two hours asleep `now` is two hours on.
        let mut t = IdleTimer::new(Some(S(600)), S(0));
        assert_eq!(t.observe(S(30), Some(2)), Tick::Stay(CHECK));
        assert_eq!(t.observe(S(30 + 7200), Some(2)), Tick::Stay(CHECK), "devices still joined after waking: stays");
        assert_eq!(t.observe(S(60 + 7200 + 7200), Some(0)), Tick::TurnOff, "nobody for two hours asleep: off at once");
    }

    #[test]
    fn devices_that_cannot_be_counted_count_as_nobody() {
        let mut t = IdleTimer::new(Some(S(300)), S(0));
        assert_eq!(t.observe(S(299), None), Tick::Stay(S(1)));
        assert_eq!(t.observe(S(300), None), Tick::TurnOff);
    }

    #[test]
    fn changing_the_choice_while_on() {
        let mut t = IdleTimer::new(Some(S(3600)), S(0));
        assert_eq!(t.observe(S(400), Some(0)), Tick::Stay(CHECK));
        t.set_limit(Some(S(300)));
        assert_eq!(t.observe(S(401), Some(0)), Tick::TurnOff);
        t.set_limit(None);
        assert_eq!(t.observe(S(9999), Some(0)), Tick::Stay(CHECK));
    }

    #[test]
    fn a_clock_that_went_back_does_not_underflow() {
        let mut t = IdleTimer::new(Some(S(300)), S(1000));
        assert_eq!(t.observe(S(10), Some(0)), Tick::Stay(CHECK));
    }

    #[test]
    fn boot_clock_counts_and_its_timer_fires() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let c = BootClock;
            let before = c.now();
            assert!(before > Duration::ZERO);
            let started = std::time::Instant::now();
            boot_timer(Duration::from_millis(120)).await.unwrap();
            assert!(started.elapsed() >= Duration::from_millis(115) && started.elapsed() < Duration::from_secs(5));
            assert!(c.now() - before >= Duration::from_millis(115));
            c.sleep(Duration::ZERO).await;
        });
    }
}
