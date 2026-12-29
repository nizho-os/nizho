//! nizho-install: the Nizho installer backend.
//!
//!   nizho-install probe                      list the disks and what is on them (JSON)
//!   nizho-install check                      what can be read about this computer (JSON)
//!   nizho-install chip                       whether this computer's chip can open a disk with a PIN: tries it in memory (JSON)
//!   nizho-install plan --disk D --mode M     plan an install with systemd-repart's dry run (JSON)
//!   nizho-install apply --plan FILE --disk /dev/X --size BYTES [--serial S] [--wwn W] --mode M --encrypt yes|no [--shares /dev/Xn]
//!                                           carry out a reviewed plan for exactly that disk and way (disk password or PIN on stdin)
//!   nizho-install follow                     say what the install that runs, or the last one, says (for a window that comes later)
//!   nizho-install seen                       forget the last install's words and its recovery key
//!
//! One install at a time: while one runs, probe, check, chip, plan and apply are refused (running.rs).
//! A disk that does not answer in 90 seconds is named and can't be chosen; writing has no time limit.
//! probe, check and plan write nothing to any disk. apply writes only after checking that the disk is
//! exactly as it was when the plan was made. Exit codes: 0 done, 1 error, 2 usage, 3 refused.

mod apply;
mod check;
mod chip_test;
mod disk;
mod plan;
mod run;
mod running;

use std::process::ExitCode;

const DEFAULT_TARGET_IMGREF: &str = "ghcr.io/nizho-os/nizho:latest";

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  nizho-install probe\n  nizho-install check\n  nizho-install chip\n  nizho-install plan --disk /dev/X --mode free|empty|erase --image IMAGE [--target-imgref REF] [--no-encrypt | --tpm] [--keymap us] [--out FILE]\n  nizho-install apply --plan FILE --disk /dev/X --size BYTES [--serial SERIAL] [--wwn WWN] --mode free|empty|erase --encrypt yes|no [--shares /dev/Xn]\n  nizho-install follow | seen   (a running or just ended install)\n\napply: (what the plan must be for; reads the disk password, or with --tpm the PIN, from stdin when the plan encrypts)"
    );
    ExitCode::from(2)
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// What the person confirmed, as the caller of `apply` names it: the disk, and the way to install.
#[derive(Debug, PartialEq)]
struct Confirmed {
    path: String,
    size: u64,
    serial: Option<String>,
    /// Only compared when it is given: a script need not know it.
    wwn: Option<String>,
    /// Free space, an empty disk, or erasing the whole disk.
    mode: plan::Mode,
    encrypt: bool,
    /// The start partition that is there and is kept and used; None when Nizho makes its own.
    shares: Option<String>,
}

/// `--disk /dev/X --size BYTES [--serial S] [--wwn W] --mode free|empty|erase --encrypt yes|no [--shares /dev/Xn]`;
/// None when one that is needed is missing or can't be read.
fn confirmed(args: &[String]) -> Option<Confirmed> {
    let number = |name: &str| disk::norm_serial(flag(args, name).as_deref());
    let (serial, wwn) = (number("--serial"), number("--wwn"));
    let encrypt = match flag(args, "--encrypt")?.as_str() {
        "yes" => true,
        "no" => false,
        _ => return None,
    };
    Some(Confirmed {
        path: flag(args, "--disk")?,
        size: flag(args, "--size")?.parse().ok()?,
        serial,
        wwn,
        mode: plan::Mode::parse(&flag(args, "--mode")?)?,
        encrypt,
        shares: flag(args, "--shares"),
    })
}

/// Why this plan must not run: it installs in another way than the confirmed one. None when it is the same.
fn other_layout(c: &Confirmed, mode: plan::Mode, encrypt: bool, shares: Option<&str>) -> Option<String> {
    let what = if c.mode != mode {
        "the way to install (free space, an empty disk, or erasing the disk)"
    } else if c.encrypt != encrypt {
        "encryption"
    } else if c.shares.as_deref() != shares {
        "the start partition"
    } else {
        return None;
    };
    Some(format!("This plan differs from what was confirmed in {what}. Nothing was written; plan again."))
}

/// Why this plan must not run: it is for another disk than the confirmed one. None when it is the same.
fn other_disk(c: &Confirmed, path: &str, size: u64, serial: Option<&str>, wwn: Option<&str>) -> Option<String> {
    if c.path != path {
        return Some(format!("This plan is for {path}, and the disk that was confirmed is {}. Nothing was written; plan again.", c.path));
    }
    let serial = serial.map(str::trim).filter(|s| !s.is_empty());
    if c.size != size || c.serial.as_deref() != serial || c.wwn.is_some() && c.wwn != disk::norm_serial(wwn) {
        return Some(format!("The disk {path} in this plan is not the disk that was confirmed (another size, serial number or disk number). Nothing was written; plan again."));
    }
    None
}

fn fail(code: u8, msg: &str) -> ExitCode {
    run::say(serde_json::json!({"event": if code == 3 { "refused" } else { "error" }, "message": msg}));
    run::log(&format!("{}: {msg}", if code == 3 { "refused" } else { "error" }));
    ExitCode::from(code)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { return usage() };
    if !run::is_root() {
        return fail(1, "nizho-install must run as root (it reads partition tables and EFI partitions). Run it with sudo, or start Install Nizho, which asks for the password.");
    }
    let _ = std::fs::create_dir_all(plan::PLAN_DIR);
    let dir = std::path::Path::new(plan::PLAN_DIR);
    // Looking at the disks now would mount and hold what the install works on.
    if matches!(cmd.as_str(), "probe" | "check" | "chip" | "plan") && running::busy(dir) {
        return fail(3, running::BUSY);
    }
    match cmd.as_str() {
        "follow" => match running::follow(dir, &mut std::io::stdout(), &mut std::io::stderr()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::from(1),
        },
        "seen" => match running::seen(dir) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => fail(3, &e),
        },
        "probe" => match disk::probe() {
            Ok(d) => {
                println!("{}", serde_json::to_string_pretty(&d).unwrap_or_default());
                ExitCode::SUCCESS
            }
            Err(e) => fail(1, &e),
        },
        // Only for `probe` itself, see disk::Asked.
        "look" => match disk::look(args.get(1).map_or("", |s| s), args.get(2).is_some_and(|a| a == "in-use")) {
            Ok(d) => {
                println!("{}", serde_json::to_string(&d).unwrap_or_default());
                ExitCode::SUCCESS
            }
            Err(e) => fail(1, &e),
        },
        "chip" => {
            let why = chip_test::why_not(None);
            println!("{}", serde_json::json!({"works": why.is_none(), "why": why}));
            ExitCode::SUCCESS
        }
        "check" => {
            println!("{}", serde_json::to_string_pretty(&check::evaluate(&check::collect())).unwrap_or_default());
            ExitCode::SUCCESS
        }
        "plan" => {
            let (Some(d), Some(m), Some(image)) = (flag(&args, "--disk"), flag(&args, "--mode"), flag(&args, "--image")) else {
                return usage();
            };
            let Some(mode) = plan::Mode::parse(&m) else { return usage() };
            let out = flag(&args, "--out");
            // Through pkexec this writes as root for somebody who is not: into its own folder only.
            if std::env::var_os("PKEXEC_UID").is_some() && out.as_deref().is_some_and(|o| std::path::Path::new(o).parent() != Some(dir)) {
                return usage();
            }
            let req = plan::Request {
                disk: d,
                mode,
                encrypt: !args.iter().any(|a| a == "--no-encrypt"),
                tpm: args.iter().any(|a| a == "--tpm"),
                keymap: flag(&args, "--keymap").unwrap_or_else(|| "us".into()),
                image,
                target_imgref: flag(&args, "--target-imgref").unwrap_or_else(|| DEFAULT_TARGET_IMGREF.into()),
            };
            match plan::make(&req) {
                Ok(p) => {
                    let json = serde_json::to_string_pretty(&p).unwrap_or_default();
                    let out = out.unwrap_or_else(|| format!("{}/plan.json", plan::PLAN_DIR));
                    if let Err(e) = std::fs::write(&out, &json) {
                        return fail(1, &format!("could not save the plan to {out}: {e}. Choose a place that can be written to with --out and plan again."));
                    }
                    println!("{json}");
                    ExitCode::SUCCESS
                }
                Err(plan::Refusal(why)) => fail(3, &why),
            }
        }
        "apply" => {
            let (Some(path), Some(sure)) = (flag(&args, "--plan"), confirmed(&args)) else { return usage() };
            let lock = match running::lock(dir) {
                Ok(l) => l,
                Err(e) => return fail(3, &e),
            };
            let p: plan::Plan = match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
                Ok(p) => p,
                Err(e) => return fail(1, &format!("could not read the plan {path}: {e}. Make a new one with nizho-install plan.")),
            };
            // Before anything is written: a plan file that is not the one that was reviewed stops here.
            let shares = p.esp_node.as_deref().filter(|_| matches!(p.esp_choice, Some(plan::EspChoice::Shared { .. })));
            let why = other_disk(&sure, &p.disk.path, p.disk.size_bytes, p.disk.serial.as_deref(), p.disk.wwn.as_deref()).or_else(|| other_layout(&sure, p.mode, p.encrypt, shares));
            if let Some(why) = why {
                return fail(3, &why);
            }
            run::is_the_install(lock, running::events(dir));
            run::keep(serde_json::json!({"event": "plan", "plan": p}));
            match apply::apply(&p) {
                Ok(o) => {
                    run::say(serde_json::json!({"event": "done", "result": o}));
                    ExitCode::SUCCESS
                }
                Err(e) => fail(1, &e),
            }
        }
        _ => usage(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    const B: &[&str] = &["apply", "--plan", "p.json", "--disk", "/dev/sdb", "--size", "250000000000"];

    fn sure(more: &[&str]) -> Option<Confirmed> {
        confirmed(&args(&[B, more].concat()))
    }

    #[test]
    fn apply_wants_the_confirmed_disk_and_way_named() {
        assert_eq!(confirmed(&args(&["apply", "--plan", "p.json"])), None);
        assert_eq!(confirmed(&args(&["apply", "--plan", "p.json", "--disk", "/dev/sdb", "--mode", "erase", "--encrypt", "yes"])), None, "no size");
        assert_eq!(confirmed(&args(&["apply", "--plan", "p.json", "--disk", "/dev/sdb", "--size", "many", "--mode", "erase", "--encrypt", "yes"])), None);
        assert_eq!(sure(&[]), None, "no way to install");
        assert_eq!(sure(&["--mode", "erase"]), None, "no word about encryption");
        assert_eq!(sure(&["--mode", "all", "--encrypt", "yes"]), None);
        assert_eq!(sure(&["--mode", "erase", "--encrypt", "maybe"]), None);
        let b = Confirmed { path: "/dev/sdb".into(), size: 250_000_000_000, serial: None, wwn: None, mode: plan::Mode::Erase, encrypt: true, shares: None };
        assert_eq!(sure(&["--mode", "erase", "--encrypt", "yes"]), Some(b));
        assert_eq!(
            sure(&["--serial", " S3Z9 ", "--mode", "free", "--encrypt", "no", "--shares", "/dev/sdb1"]),
            Some(Confirmed { path: "/dev/sdb".into(), size: 250_000_000_000, serial: Some("S3Z9".into()), wwn: None, mode: plan::Mode::Free, encrypt: false, shares: Some("/dev/sdb1".into()) })
        );
    }

    #[test]
    fn a_plan_that_installs_another_way_than_the_confirmed_one_is_refused() {
        use plan::Mode::*;
        let beside = sure(&["--mode", "free", "--encrypt", "yes", "--shares", "/dev/sdb1"]).unwrap();
        assert_eq!(other_layout(&beside, Free, true, Some("/dev/sdb1")), None);
        let why = |mode, encrypt, shares| other_layout(&beside, mode, encrypt, shares).expect("refused");
        // Confirmed beside Windows; the plan in the file erases.
        assert_eq!(why(Erase, true, None), "This plan differs from what was confirmed in the way to install (free space, an empty disk, or erasing the disk). Nothing was written; plan again.");
        assert!(why(Empty, true, Some("/dev/sdb1")).contains("the way to install"));
        assert_eq!(why(Free, false, Some("/dev/sdb1")), "This plan differs from what was confirmed in encryption. Nothing was written; plan again.");
        assert_eq!(why(Free, true, None), "This plan differs from what was confirmed in the start partition. Nothing was written; plan again.");
        assert!(why(Free, true, Some("/dev/sdb2")).contains("the start partition"));
        let erase = sure(&["--mode", "erase", "--encrypt", "no"]).unwrap();
        assert_eq!(other_layout(&erase, Erase, false, None), None);
        assert!(other_layout(&erase, Erase, true, None).is_some());
    }

    #[test]
    fn a_plan_for_another_disk_than_the_confirmed_one_is_refused() {
        let b = sure(&["--serial", "S3Z9", "--mode", "erase", "--encrypt", "yes"]).unwrap();
        assert_eq!(other_disk(&b, "/dev/sdb", 250_000_000_000, Some("S3Z9 "), None), None);
        // The plan a late answer left behind is for the other disk.
        let why = other_disk(&b, "/dev/sda", 500_000_000_000, Some("A111"), None).expect("refused");
        assert_eq!(why, "This plan is for /dev/sda, and the disk that was confirmed is /dev/sdb. Nothing was written; plan again.");
        // The same name, but not the same disk: the names can move when a disk is plugged in.
        for (size, serial) in [(250_000_000_001, Some("S3Z9")), (250_000_000_000, Some("OTHER")), (250_000_000_000, None)] {
            let why = other_disk(&b, "/dev/sdb", size, serial, None).expect("refused");
            assert_eq!(why, "The disk /dev/sdb in this plan is not the disk that was confirmed (another size, serial number or disk number). Nothing was written; plan again.");
        }
        let numbered = sure(&["--serial", "S3Z9", "--wwn", "0x5000c500a1b2c3d4", "--mode", "erase", "--encrypt", "yes"]).unwrap();
        assert_eq!(other_disk(&numbered, "/dev/sdb", 250_000_000_000, Some("S3Z9"), Some("0x5000c500a1b2c3d4")), None);
        assert!(other_disk(&numbered, "/dev/sdb", 250_000_000_000, Some("S3Z9"), Some("0x5000c500ffffffff")).is_some());
        assert!(other_disk(&numbered, "/dev/sdb", 250_000_000_000, Some("S3Z9"), None).is_some());
        let plain = sure(&["--mode", "erase", "--encrypt", "yes"]).unwrap();
        assert_eq!(other_disk(&plain, "/dev/sdb", 250_000_000_000, None, None), None);
        assert_eq!(other_disk(&plain, "/dev/sdb", 250_000_000_000, Some("  "), None), None, "an empty serial number is none");
        assert!(other_disk(&plain, "/dev/sdb", 250_000_000_000, Some("S3Z9"), None).is_some());
    }
}
