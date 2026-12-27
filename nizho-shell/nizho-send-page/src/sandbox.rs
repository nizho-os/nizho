//! Is this process confined, what it gives up on top of bubblewrap, and random numbers.

use std::io;

/// True only for what `bwrap --unshare-all --ro-bind /usr /usr` leaves: no /etc, no /home and no
/// network interface but loopback.
pub fn confined() -> Result<(), String> {
    for path in ["/etc", "/home", "/var/home"] {
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(format!("{path} is visible"));
        }
    }
    // SAFETY: if_nameindex returns a list ending in an entry with index 0, freed below.
    unsafe {
        let list = libc::if_nameindex();
        if list.is_null() {
            return Err("cannot list network interfaces".into());
        }
        let mut other = false;
        let mut entry = list;
        while (*entry).if_index != 0 {
            other |= std::ffi::CStr::from_ptr((*entry).if_name).to_bytes() != b"lo";
            entry = entry.add(1);
        }
        libc::if_freenameindex(list);
        if other {
            return Err("the computer's network is visible".into());
        }
    }
    Ok(())
}

/// The listening socket comes from outside, so it still belongs to the computer's network even in
/// an empty namespace: it can be freed with `connect(AF_UNSPEC)` or `shutdown()` and then connected
/// anywhere. The files are read-only descriptors, which still allow changing their mode and
/// attributes. So only the calls the program needs are allowed, and every other one is refused:
/// no new socket, connection, file, process or namespace. It cannot be undone.
#[cfg(target_arch = "x86_64")]
pub fn lock_down() -> Result<(), String> {
    use libc::{sock_filter, sock_fprog};
    // No crash dump: it would hold the session key and part of the file. Release builds only: it
    // also hides /proc/PID/fd from the same user, where the window's tests count what was inherited.
    // SAFETY: a plain prctl call on this process.
    if !cfg!(debug_assertions) && unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) } != 0 {
        return Err("could not turn crash dumps off".into());
    }
    const LOAD: u16 = (libc::BPF_LD | libc::BPF_W | libc::BPF_ABS) as u16;
    const EQUAL: u16 = (libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K) as u16;
    const AT_LEAST: u16 = (libc::BPF_JMP | libc::BPF_JGE | libc::BPF_K) as u16;
    const RETURN: u16 = (libc::BPF_RET | libc::BPF_K) as u16;
    const AUDIT_ARCH_X86_64: u32 = 0xC000_003E;
    const X32_BIT: u32 = 0x4000_0000;
    const SECOND_ARGUMENT: u32 = 24; // seccomp_data.args[1], low half
    let op = |code, jt, jf, k| sock_filter { code, jt, jf, k };
    let allow = op(RETURN, 0, 0, libc::SECCOMP_RET_ALLOW);
    let refuse = op(RETURN, 0, 0, libc::SECCOMP_RET_ERRNO | libc::EPERM as u32);
    let allowed = [
        // serving
        libc::SYS_read,
        libc::SYS_write,
        libc::SYS_pread64,
        libc::SYS_poll,
        libc::SYS_accept4,
        libc::SYS_shutdown,
        libc::SYS_close,
        libc::SYS_setsockopt,
        libc::SYS_getsockopt,
        libc::SYS_fstat,
        libc::SYS_newfstatat,
        libc::SYS_getrandom,
        libc::SYS_clock_gettime,
        // memory, and what Rust and glibc do on the way out or in a panic
        libc::SYS_brk,
        libc::SYS_mmap,
        libc::SYS_munmap,
        libc::SYS_mremap,
        libc::SYS_mprotect,
        libc::SYS_madvise,
        libc::SYS_futex,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_sigaltstack,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_restart_syscall,
        libc::SYS_exit,
        libc::SYS_exit_group,
    ];
    // These two do far more than the program needs, so only the listed requests pass.
    let limited: [(libc::c_long, &[u32]); 2] = [
        (libc::SYS_ioctl, &[libc::TIOCOUTQ as u32]),
        (libc::SYS_fcntl, &[libc::F_GETFD as u32, libc::F_GETFL as u32, libc::F_SETFL as u32]),
    ];
    let mut filter = vec![
        op(LOAD, 0, 0, 4), // seccomp_data.arch
        op(EQUAL, 1, 0, AUDIT_ARCH_X86_64),
        op(RETURN, 0, 0, libc::SECCOMP_RET_KILL_PROCESS),
        op(LOAD, 0, 0, 0), // seccomp_data.nr
        op(AT_LEAST, 0, 1, X32_BIT),
        op(RETURN, 0, 0, libc::SECCOMP_RET_KILL_PROCESS),
    ];
    for nr in allowed {
        filter.extend([op(EQUAL, 0, 1, nr as u32), allow]);
    }
    for (nr, requests) in limited {
        // Skip the whole block when it is another call.
        filter.extend([op(EQUAL, 0, requests.len() as u8 * 2 + 2, nr as u32), op(LOAD, 0, 0, SECOND_ARGUMENT)]);
        for request in requests {
            filter.extend([op(EQUAL, 0, 1, *request), allow]);
        }
        filter.push(refuse);
    }
    filter.push(refuse);
    let program = sock_fprog { len: filter.len() as u16, filter: filter.as_mut_ptr() };
    // SAFETY: `program` points at `filter`, which outlives both calls.
    let done = unsafe {
        libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0
            && libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) == 0
    };
    if done {
        Ok(())
    } else {
        Err(format!("cannot install the system call filter: {}", io::Error::last_os_error()))
    }
}

#[cfg(not(target_arch = "x86_64"))]
pub fn lock_down() -> Result<(), String> {
    Err("no system call filter for this processor".into())
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    // SAFETY: the buffer is N bytes long. Up to 256 bytes are returned in one piece.
    let got = unsafe { libc::getrandom(out.as_mut_ptr().cast(), N, 0) };
    // Guessable codes are worse than no page.
    assert_eq!(got, N as isize, "no random numbers");
    out
}

/// 0 to `n` - 1, each as likely as the others (`n` up to 256).
pub fn below(n: usize) -> usize {
    let limit = 256 - 256 % n;
    loop {
        let byte = random::<1>()[0] as usize;
        if byte < limit {
            return byte % n;
        }
    }
}

/// Without 0, 1, i, l and o.
pub const ALPHABET: &[u8] = b"23456789abcdefghjkmnpqrstuvwxyz";

/// The key in the code on the screen: 20 letters, about 99 bits.
pub fn key() -> String {
    (0..crate::nz::KEY_LETTERS).map(|_| ALPHABET[below(ALPHABET.len())] as char).collect()
}

/// 128 bits, in hex.
pub fn token() -> String {
    random::<16>().iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_have_no_look_alikes_and_do_not_repeat() {
        let codes: std::collections::HashSet<String> = (0..200).map(|_| key()).collect();
        assert_eq!(codes.len(), 200);
        for c in &codes {
            assert_eq!(c.len(), 20);
            assert!(!c.contains(['0', '1', 'i', 'l', 'o']), "{c}");
        }
        assert_eq!(token().len(), 32);
    }
}
