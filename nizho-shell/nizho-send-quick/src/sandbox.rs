//! Is this process confined, and what it gives up on top of bubblewrap.
//!
//! The same idea as nizho-send-page's `sandbox.rs`, with other lists: sockets come from outside,
//! so they still belong to the computer's network inside an empty namespace. Only the calls the
//! program needs are allowed: no new socket, no connection, no listening, no file opened, no
//! process. Sending is allowed only without an address, so a socket can reach only what the
//! window connected it to. It cannot be undone.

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

/// Which of the two runs this is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Run {
    Find,
    Send,
}

#[cfg(target_arch = "x86_64")]
pub fn lock_down(run: Run) -> Result<(), String> {
    use libc::{sock_filter, sock_fprog};
    // No crash dump: it would hold keys and part of the file.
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
    // Where seccomp_data keeps the call's arguments: 8 bytes each, the low half first.
    const fn argument(n: u32) -> u32 {
        16 + 8 * n
    }
    let op = |code, jt, jf, k| sock_filter { code, jt, jf, k };
    let allow = op(RETURN, 0, 0, libc::SECCOMP_RET_ALLOW);
    let refuse = op(RETURN, 0, 0, libc::SECCOMP_RET_ERRNO | libc::EPERM as u32);
    let mut allowed = vec![
        libc::SYS_read,
        libc::SYS_write,
        libc::SYS_recvfrom,
        libc::SYS_poll,
        libc::SYS_close,
        libc::SYS_setsockopt,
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
    if run == Run::Send {
        // The file, and saying goodbye.
        allowed.extend([libc::SYS_pread64, libc::SYS_fstat, libc::SYS_statx, libc::SYS_shutdown]);
    }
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
    // sendto, if its address (the 5th argument) is null in both halves.
    filter.extend([
        op(EQUAL, 0, 6, libc::SYS_sendto as u32),
        op(LOAD, 0, 0, argument(4)),
        op(EQUAL, 0, 3, 0),
        op(LOAD, 0, 0, argument(4) + 4),
        op(EQUAL, 0, 1, 0),
        allow,
        refuse,
    ]);
    if run == Run::Send {
        // ioctl, only to ask how much is on the way.
        filter.extend([op(EQUAL, 0, 4, libc::SYS_ioctl as u32), op(LOAD, 0, 0, argument(1)), op(EQUAL, 0, 1, libc::TIOCOUTQ as u32), allow, refuse]);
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
        Err(format!("cannot install the system call filter: {}", std::io::Error::last_os_error()))
    }
}

#[cfg(not(target_arch = "x86_64"))]
pub fn lock_down(_run: Run) -> Result<(), String> {
    Err("no system call filter for this processor".into())
}
