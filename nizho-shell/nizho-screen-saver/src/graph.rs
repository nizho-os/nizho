//! Is something capturing? PipeWire's graph is read with `pw-dump` when `pw-dump --monitor` says that it
//! changed, not twice a second: each read is a process of its own that prints the whole graph.

use std::future::Future;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Notify;

use crate::state::Answer;

/// Read all the same after this long, so that a PipeWire that stopped answering is noticed.
const AGAIN: Duration = Duration::from_secs(4);

fn exe_of(pid: u32) -> Option<String> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok().and_then(|p| p.to_str().map(String::from))
}

pub struct Graph {
    changed: Arc<AtomicBool>,
    news: Arc<Notify>,
    watching: Arc<AtomicBool>,
    monitor: Option<Child>,
    /// The last answer that nothing captures, and when it was asked.
    clear: Option<Instant>,
}

impl Graph {
    /// Starts `pw-dump --monitor`. Where it does not run, every question is a read of its own.
    pub fn watch(pw_dump: &Path) -> Graph {
        let (changed, watching) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let news = Arc::new(Notify::new());
        let mut command = Command::new(pw_dump);
        command.arg("--monitor").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        // SAFETY: prctl is async-signal-safe and touches only the child.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut command, || {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let mut monitor = command.spawn().ok();
        if let Some(out) = monitor.as_mut().and_then(|child| child.stdout.take()) {
            watching.store(true, Ordering::SeqCst);
            let (changed, watching, news) = (changed.clone(), watching.clone(), news.clone());
            std::thread::spawn(move || {
                // Its own reads come and go in the graph as clients; `Monitor` leaves those out.
                let mut graph = nizho_sensors::Monitor::default();
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    if graph.push_line(&line, &exe_of) != nizho_sensors::Change::Nothing {
                        changed.store(true, Ordering::SeqCst);
                        news.notify_one();
                    }
                }
                watching.store(false, Ordering::SeqCst);
                news.notify_one();
            });
        }
        Graph { changed, news, watching, monitor, clear: None }
    }

    /// Waits until the graph changes, so that a recording is heard of before the next question is due.
    pub async fn news(&self) {
        self.news.notified().await;
    }

    /// The answer of `read`, or "nothing captures" again while the graph has not changed since it said so.
    pub async fn captured<F: Future<Output = Answer>>(&mut self, read: impl FnOnce() -> F) -> Answer {
        let now = Instant::now();
        if self.watching.load(Ordering::SeqCst)
            && !self.changed.swap(false, Ordering::SeqCst)
            && self.clear.is_some_and(|asked| now.duration_since(asked) < AGAIN)
        {
            return Some(false);
        }
        let answer = read().await;
        self.clear = (answer == Some(false)).then_some(now);
        answer
    }
}

impl Drop for Graph {
    fn drop(&mut self) {
        if let Some(mut child) = self.monitor.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::AtomicUsize;

    /// A stand-in `pw-dump --monitor`: prints what appears in `say`, ends when `stop` appears.
    const MONITOR: &str = r#"#!/bin/sh
cd "$(dirname "$0")"
while [ ! -e stop ]; do
    [ -e say ] && { cat say; rm say; }
    sleep 0.05
done
"#;
    const LINK: &str = "[\n  {\n    \"id\": 77,\n    \"type\": \"PipeWire:Interface:Link\",\n    \"info\": { \"state\": \"active\" }\n  }\n]\n";

    fn stand_in(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nizho-graph-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let program = dir.join("pw-dump");
        std::fs::write(&program, MONITOR).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        dir
    }

    /// Asks `times`, 50 ms apart, as the saver does while it shows; returns how often the graph was read.
    async fn ask(graph: &mut Graph, times: usize, says: Answer) -> usize {
        let reads = AtomicUsize::new(0);
        for _ in 0..times {
            std::thread::sleep(Duration::from_millis(50));
            let answer = graph
                .captured(|| {
                    reads.fetch_add(1, Ordering::SeqCst);
                    std::future::ready(says)
                })
                .await;
            assert_eq!(answer, says);
        }
        reads.into_inner()
    }

    #[test]
    fn a_pipewire_that_hangs_is_noticed_within_seven_seconds() {
        // The next read, the question it waits for and the time the read may take; the view then needs under 0.5 s.
        assert!(AGAIN + crate::EVERY + crate::LIMIT <= Duration::from_millis(6500));
    }

    #[tokio::test]
    async fn the_graph_is_read_when_it_changes() {
        let dir = stand_in("changes");
        let mut graph = Graph::watch(&dir.join("pw-dump"));
        assert_eq!(ask(&mut graph, 10, Some(false)).await, 1, "one read, then nothing changed");
        std::fs::write(dir.join("say"), LINK).unwrap();
        tokio::time::timeout(Duration::from_secs(2), graph.news()).await.expect("a change is told at once");
        assert_eq!(ask(&mut graph, 10, Some(false)).await, 1, "a change: read once more");
        graph.clear = Instant::now().checked_sub(AGAIN);
        assert_eq!(ask(&mut graph, 3, Some(false)).await, 1, "and again after a while");
        // something captures, or nobody can tell: that is never repeated from memory
        for says in [Some(true), None] {
            graph.changed.store(true, Ordering::SeqCst);
            assert_eq!(ask(&mut graph, 3, says).await, 3);
        }
        std::fs::write(dir.join("stop"), "").unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(ask(&mut graph, 4, Some(false)).await, 4, "without the monitor, every question is a read");
        drop(graph);
        let _ = std::fs::remove_dir_all(dir);
    }
}
