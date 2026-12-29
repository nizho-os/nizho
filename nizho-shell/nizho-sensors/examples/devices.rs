//! Prints who opens a camera or a recording device without PipeWire, and at the end how often this program woke
//! up: `cargo run --example devices -- 60` (seconds). It opens none of them itself.
use nizho_sensors::devices::{is_pipewire, Places, Watcher};
use std::path::Path;
use std::time::{Duration, Instant};

fn main() -> std::io::Result<()> {
    let secs = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(60);
    let end = Instant::now() + Duration::from_secs(secs);
    let mut w = Watcher::new(Places::default(), |pid| is_pipewire(Path::new("/proc"), pid))?;
    while Instant::now() < end {
        let begun = Instant::now();
        if let Some(n) = w.step(Some(end.saturating_duration_since(begun)))? {
            println!("began {:?}\n  now {:?}", n.began, n.now);
        }
    }
    println!("woke up {} times in {secs} s", w.wakeups);
    Ok(())
}
