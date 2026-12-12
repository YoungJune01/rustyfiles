//! Serialize Next requests so a slow connect cannot send an older selection after a newer one.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use rf_win::quicklook_next::{Action, send, valid_executable};

#[derive(Default)]
struct Queue {
    running: bool,
    config: u64,
    revision: u64,
    used: bool,
    last: Option<PathBuf>,
    toggles: VecDeque<(PathBuf, PathBuf)>,
    switch: Option<(PathBuf, PathBuf)>,
}

static QUEUE: LazyLock<parking_lot::Mutex<Queue>> = LazyLock::new(|| parking_lot::Mutex::new(Queue::default()));

impl Queue {
    fn toggle(&mut self, path: PathBuf, exe: PathBuf) {
        self.used = true;
        self.last = Some(path.clone());
        self.revision += 1;
        self.switch = None;
        self.toggles.push_back((path, exe));
    }

    fn select(&mut self, path: Option<&Path>, exe: &Path) {
        if self.used && self.last.as_deref() != path {
            self.revision += 1;
            self.last = path.map(Path::to_path_buf);
            self.switch = path.map(|p| (p.to_path_buf(), exe.to_path_buf()));
        }
    }

    fn next(&mut self) -> Option<(Action, PathBuf, PathBuf)> {
        if let Some((path, exe)) = self.toggles.pop_front() {
            Some((Action::Toggle, path, exe))
        } else {
            self.switch.take().map(|(path, exe)| (Action::Switch, path, exe))
        }
    }
}

pub fn reset() {
    let mut q = QUEUE.lock();
    *q = Queue { running: q.running, config: q.config + 1, ..Queue::default() };
}

pub fn space(path: PathBuf, exe: &Path) {
    if !valid_executable(exe) {
        log::info!("QuickLook Next: select QuickLook.Next.App.exe in Settings first");
        return;
    }
    let mut q = QUEUE.lock();
    q.toggle(path, exe.to_path_buf());
    wake(&mut q);
}

pub fn selection_is(path: Option<&Path>, exe: &Path) {
    let mut q = QUEUE.lock();
    q.select(path, exe);
    if q.switch.is_some() {
        wake(&mut q);
    }
}

fn wake(q: &mut Queue) {
    if !q.running {
        q.running = true;
        std::thread::spawn(work);
    }
}

fn work() {
    loop {
        let (action, path, exe, config, revision) = {
            let mut q = QUEUE.lock();
            let Some((action, path, exe)) = q.next() else {
                q.running = false;
                return;
            };
            (action, path, exe, q.config, q.revision)
        };
        let current = || {
            let q = QUEUE.lock();
            q.config == config && (action == Action::Toggle || q.revision == revision)
        };
        // Archive members have no path Next can open; distinguishing one from a real path can ask the disk.
        if !current() || crate::archive_view::split_inside(&path).is_some() {
            continue;
        }
        let sent = send(action, &path, &exe, current);
        if action == Action::Toggle {
            log::info!("QuickLook Next: Space on {} -> {}", path.display(), if sent { "sent" } else { "delivery not confirmed" });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_follows_space_and_only_the_latest_selection_is_sent() {
        let exe = Path::new(r"C:\QuickLook.Next.App.exe");
        let a = Path::new(r"C:\a");
        let b = Path::new(r"C:\b");
        let c = Path::new(r"C:\c");
        let mut q = Queue::default();
        q.select(Some(a), exe);
        assert!(q.next().is_none());
        q.toggle(a.into(), exe.into());
        q.select(Some(b), exe);
        let old = q.revision;
        q.select(Some(c), exe);
        assert_ne!(q.revision, old);
        assert_eq!(q.next(), Some((Action::Toggle, a.into(), exe.into())));
        assert_eq!(q.next(), Some((Action::Switch, c.into(), exe.into())));
        q.select(Some(c), exe);
        assert!(q.next().is_none());
        q.select(Some(b), exe);
        q.select(None, exe);
        assert!(q.next().is_none(), "no real selection cancels a pending Switch");
    }

    #[test]
    fn space_presses_are_not_coalesced() {
        let exe = Path::new(r"C:\QuickLook.Next.App.exe");
        let a = Path::new(r"C:\a");
        let b = Path::new(r"C:\b");
        let mut q = Queue::default();
        q.toggle(a.into(), exe.into());
        q.select(Some(b), exe);
        q.toggle(a.into(), exe.into());
        assert_eq!(q.next(), Some((Action::Toggle, a.into(), exe.into())));
        assert_eq!(q.next(), Some((Action::Toggle, a.into(), exe.into())));
        assert!(q.next().is_none());
    }
}
