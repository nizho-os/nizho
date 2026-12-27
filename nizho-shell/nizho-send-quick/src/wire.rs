//! Frames on the connection: a 4-byte big-endian length, then that many bytes.
//!
//! Ported from quickie-core's `transport.rs` (`read_frame`, `write_frame`), with these changes:
//! blocking instead of tokio; the limit is given by the caller (64 KiB before the session is
//! encrypted, 1 MiB after) instead of 5 MiB for everything; every read and write has a moment
//! by which it must be done, so a phone that sends one byte a second cannot hold the program.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::net::UnixStream;
use std::time::Duration;

use crate::clock::Moment;

use crate::Error;

/// A connected stream whose reads and writes can be given a time limit.
pub trait Link: Read + Write + AsFd {
    fn wait_at_most(&mut self, time: Duration) -> std::io::Result<()>;

    /// Hands over what fits right now, without waiting.
    fn write_now(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        // SAFETY: the pointer and the length describe `bytes`.
        let done = unsafe { libc::send(self.as_fd().as_raw_fd(), bytes.as_ptr().cast(), bytes.len(), libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL) };
        usize::try_from(done).map_err(|_| std::io::Error::last_os_error())
    }

    /// Bytes handed over that the other side's computer has not acknowledged yet.
    fn on_the_way(&self) -> std::io::Result<usize> {
        let mut count: libc::c_int = 0;
        // SAFETY: TIOCOUTQ writes one int.
        if unsafe { libc::ioctl(self.as_fd().as_raw_fd(), libc::TIOCOUTQ, &mut count) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(usize::try_from(count).unwrap_or(0))
    }

    /// No more from us. The other side can still finish what it was saying.
    fn finish_writing(&mut self) {
        // SAFETY: plain shutdown(2) on our own descriptor.
        unsafe { libc::shutdown(self.as_fd().as_raw_fd(), libc::SHUT_WR) };
    }
}

impl Link for TcpStream {
    fn wait_at_most(&mut self, time: Duration) -> std::io::Result<()> {
        self.set_read_timeout(Some(time))?;
        self.set_write_timeout(Some(time))
    }
}

impl Link for UnixStream {
    fn wait_at_most(&mut self, time: Duration) -> std::io::Result<()> {
        self.set_read_timeout(Some(time))?;
        self.set_write_timeout(Some(time))
    }
}

/// Time left, in steps of at most 5 seconds: a timer in the kernel stands still while the
/// computer sleeps, so the clock is looked at again after each step.
fn time_left(until: Moment) -> Result<Duration, Error> {
    match until.since(Moment::now()) {
        Duration::ZERO => Err(Error::Timeout),
        left => Ok(left.clamp(Duration::from_millis(1), Duration::from_secs(5))),
    }
}

fn fill<L: Link>(link: &mut L, out: &mut [u8], until: Moment) -> Result<(), Error> {
    let mut done = 0;
    while done < out.len() {
        link.wait_at_most(time_left(until)?).map_err(|_| Error::Io)?;
        match link.read(&mut out[done..]) {
            Ok(0) => return Err(Error::Closed),
            Ok(n) => done += n,
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) if matches!(e.kind(), ErrorKind::ConnectionReset | ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof) => {
                return Err(Error::Closed)
            }
            Err(_) => return Err(Error::Io),
        }
    }
    Ok(())
}

/// One frame of at most `most` bytes, complete before `until`. A longer one is refused on its
/// length alone: none of it is read.
pub fn read_frame<L: Link>(link: &mut L, most: usize, until: Moment) -> Result<Vec<u8>, Error> {
    let mut length = [0u8; 4];
    fill(link, &mut length, until)?;
    let length = u32::from_be_bytes(length) as usize;
    if length > most {
        return Err(Error::TooBig);
    }
    let mut frame = vec![0u8; length];
    fill(link, &mut frame, until)?;
    Ok(frame)
}

/// Sends one frame, all of it before `until`.
pub fn write_frame<L: Link>(link: &mut L, frame: &[u8], until: Moment) -> Result<(), Error> {
    let length = u32::try_from(frame.len()).map_err(|_| Error::TooBig)?;
    let whole = [&length.to_be_bytes()[..], frame].concat();
    let mut done = 0;
    while done < whole.len() {
        link.wait_at_most(time_left(until)?).map_err(|_| Error::Io)?;
        match link.write(&whole[done..]) {
            Ok(0) => return Err(Error::Closed),
            Ok(n) => done += n,
            Err(e) if matches!(e.kind(), ErrorKind::Interrupted | ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(e) if matches!(e.kind(), ErrorKind::ConnectionReset | ErrorKind::BrokenPipe | ErrorKind::ConnectionAborted) => {
                return Err(Error::Closed)
            }
            Err(_) => return Err(Error::Io),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair() -> (UnixStream, UnixStream) {
        UnixStream::pair().unwrap()
    }

    fn soon() -> Moment {
        Moment::now() + Duration::from_millis(300)
    }

    #[test]
    fn a_frame_comes_back_as_sent() {
        let (mut a, mut b) = pair();
        for frame in [&b""[..], b"x", &[7u8; 70_000]] {
            let frame = frame.to_vec();
            let copy = frame.clone();
            let writer = std::thread::spawn(move || {
                write_frame(&mut a, &copy, Moment::now() + Duration::from_secs(5)).unwrap();
                a
            });
            assert_eq!(read_frame(&mut b, 1 << 20, Moment::now() + Duration::from_secs(5)).unwrap(), frame);
            a = writer.join().unwrap();
        }
    }

    #[test]
    fn an_oversized_frame_is_refused_unread() {
        let (mut a, mut b) = pair();
        a.write_all(&(65_537u32).to_be_bytes()).unwrap();
        assert_eq!(read_frame(&mut b, 65_536, soon()), Err(Error::TooBig));
        a.write_all(&u32::MAX.to_be_bytes()).unwrap();
        assert_eq!(read_frame(&mut b, 65_536, soon()), Err(Error::TooBig));
        a.write_all(&(65_536u32).to_be_bytes()).unwrap();
        a.write_all(&[1; 65_536]).unwrap();
        assert_eq!(read_frame(&mut b, 65_536, soon()).unwrap().len(), 65_536);
    }

    #[test]
    fn a_cut_frame_is_a_closed_connection() {
        for cut in [0usize, 2, 4, 9] {
            let (mut a, mut b) = pair();
            let whole = [&10u32.to_be_bytes()[..], &[5; 10]].concat();
            a.write_all(&whole[..cut]).unwrap();
            drop(a);
            assert_eq!(read_frame(&mut b, 100, soon()), Err(Error::Closed), "cut at {cut}");
        }
    }

    #[test]
    fn silence_and_slow_drips_end_at_the_time_limit() {
        let (a, mut b) = pair();
        let start = Moment::now();
        assert_eq!(read_frame(&mut b, 100, soon()), Err(Error::Timeout));
        assert!(start.passed() < Duration::from_secs(2));

        // One byte every 50 ms would take 5 s for this frame; the limit is 300 ms.
        let mut slow = a;
        let drip = std::thread::spawn(move || {
            let whole = [&96u32.to_be_bytes()[..], &[5; 96]].concat();
            for byte in whole {
                if slow.write_all(&[byte]).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let start = Moment::now();
        assert_eq!(read_frame(&mut b, 100, soon()), Err(Error::Timeout));
        assert!(start.passed() < Duration::from_secs(2));
        drop(b);
        drip.join().unwrap();
    }

    #[test]
    fn a_write_nobody_reads_ends_at_the_time_limit() {
        let (mut a, _b) = pair();
        let start = Moment::now();
        assert_eq!(write_frame(&mut a, &vec![0u8; 8 << 20], soon()), Err(Error::Timeout));
        assert!(start.passed() < Duration::from_secs(2));
    }
}
