//! Random bytes from the kernel.

/// Fills `out`. Guessable keys are worse than no transfer, so a failure ends the program.
pub fn fill(out: &mut [u8]) {
    let mut done = 0;
    while done < out.len() {
        // SAFETY: the pointer and the length describe the unfilled rest of `out`.
        let got = unsafe { libc::getrandom(out[done..].as_mut_ptr().cast(), out.len() - done, 0) };
        if got > 0 {
            done += got as usize;
        } else if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
            panic!("no random numbers");
        }
    }
}

pub fn bytes<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    fill(&mut out);
    out
}

/// 0 to `n` - 1, each as likely as the others (`n` from 1 to 256).
pub fn below(n: usize) -> usize {
    assert!((1..=256).contains(&n));
    let limit = 256 - 256 % n;
    loop {
        let [byte] = bytes::<1>();
        if (byte as usize) < limit {
            return byte as usize % n;
        }
    }
}

/// A payload or message number: positive, never 0.
pub fn id() -> i64 {
    loop {
        let n = i64::from_be_bytes(bytes::<8>()) & i64::MAX;
        if n != 0 {
            return n;
        }
    }
}
