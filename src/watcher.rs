//! Watches folders for changes and reports (debounced) when something happened.
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

pub struct FolderWatcher {
    watcher: RecommendedWatcher,
    rx: Receiver<()>,
    last_event: Option<Instant>,
    debounce: Duration,
}

impl FolderWatcher {
    pub fn new(debounce: Duration) -> notify::Result<Self> {
        let (tx, rx) = channel();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(ev) = res {
                // Ignore pure reads/opens; create/modify/remove/rename all matter.
                if !matches!(ev.kind, EventKind::Access(_)) {
                    let _ = tx.send(());
                }
            }
        })?;
        Ok(Self { watcher, rx, last_event: None, debounce })
    }

    pub fn watch(&mut self, dir: &Path) -> notify::Result<()> {
        self.watcher.watch(dir, RecursiveMode::Recursive)
    }

    pub fn unwatch(&mut self, dir: &Path) {
        let _ = self.watcher.unwatch(dir);
    }

    /// Drain pending events. Returns true once, after changes have been quiet for `debounce`
    /// (so files that are still being copied are not picked up half-written).
    pub fn poll_ready(&mut self) -> bool {
        while self.rx.try_recv().is_ok() {
            self.last_event = Some(Instant::now());
        }
        match self.last_event {
            Some(t) if t.elapsed() >= self.debounce => {
                self.last_event = None;
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_new_file_after_debounce() {
        let dir = std::env::temp_dir().join(format!("echopad-watch-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut w = FolderWatcher::new(Duration::from_millis(50)).unwrap();
        w.watch(&dir).unwrap();
        assert!(!w.poll_ready());
        std::fs::write(dir.join("new.mp3"), b"x").unwrap();
        let start = Instant::now();
        let mut got = false;
        while start.elapsed() < Duration::from_secs(5) {
            if w.poll_ready() {
                got = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(got, "expected a change notification");
        assert!(!w.poll_ready(), "should report only once per burst");
        std::fs::remove_dir_all(dir).ok();
    }
}
