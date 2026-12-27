//! A clock that also runs while the computer sleeps.
//!
//! `std::time::Instant` stands still during suspend. A question of two minutes would then still
//! be open the next morning. This one is the kernel's CLOCK_BOOTTIME: it never goes back, no
//! change of the date moves it, and it counts the time asleep.

use std::ops::Add;
use std::time::Duration;

/// A moment, as the time since the computer started.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Moment(Duration);

impl Moment {
    pub fn now() -> Moment {
        let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: the pointer is to a local timespec.
        let done = unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &mut now) };
        // Every Linux since 2.6.39 has it. Without a clock no limit would hold.
        assert_eq!(done, 0, "no clock");
        Moment(Duration::new(now.tv_sec as u64, now.tv_nsec as u32))
    }

    /// How long after `earlier` this is, or zero.
    pub fn since(self, earlier: Moment) -> Duration {
        self.0.saturating_sub(earlier.0)
    }

    pub fn passed(self) -> Duration {
        Moment::now().since(self)
    }

    #[cfg(test)]
    pub fn before(self, time: Duration) -> Moment {
        Moment(self.0.saturating_sub(time))
    }
}

impl Add<Duration> for Moment {
    type Output = Moment;

    fn add(self, time: Duration) -> Moment {
        Moment(self.0.saturating_add(time))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_runs_forward_and_counts_from_the_start_of_the_computer() {
        let first = Moment::now();
        std::thread::sleep(Duration::from_millis(20));
        let second = Moment::now();
        assert!(second > first && second.since(first) >= Duration::from_millis(20));
        assert_eq!(first.since(second), Duration::ZERO);
        // Field 1 of /proc/uptime counts the time asleep too.
        let uptime: f64 = std::fs::read_to_string("/proc/uptime").unwrap().split(' ').next().unwrap().parse().unwrap();
        assert!((uptime - second.0.as_secs_f64()).abs() < 1.0);
        assert_eq!(first + Duration::MAX, Moment(Duration::MAX));
    }
}
