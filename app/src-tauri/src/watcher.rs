//! Watches the usual install folders so the app notices Claude Desktop appearing or disappearing.
//!
//! [`spawn`] watches folders (non-recursively) for changes to apps with certain names and calls a callback once
//! things settle. [`start`] wires it to the app: on a change it recomputes the status and emits
//! `base-app-changed` when the base app really changed.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::events::{self, EventSink};
use crate::service;
use crate::state::AppState;
use crate::types::BaseInfo;

/// File name of the official app in the install folders.
pub const OFFICIAL_APP_FILE: &str = "Claude.app";
/// How long the folders must be quiet before the callback runs (a copy produces many events).
pub const SETTLE: Duration = Duration::from_millis(700);

/// Keeps the watch alive; dropping it stops watching.
pub struct WatchHandle {
    _watcher: RecommendedWatcher,
}

/// The folders where Claude Desktop is usually installed: `/Applications` and `~/Applications`.
#[must_use]
pub fn default_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join("Applications"));
    }
    dirs
}

/// Whether `path` is (or is inside) `<dir>/<app_name>` for one of the watched folders.
#[must_use]
pub fn is_relevant(dirs: &[PathBuf], app_name: &str, path: &Path) -> bool {
    dirs.iter().any(|dir| {
        path.strip_prefix(dir)
            .ok()
            .and_then(|rest| rest.components().next())
            .is_some_and(|first| first.as_os_str() == app_name)
    })
}

fn is_change(event: &Event) -> bool {
    matches!(
        event.kind,
        EventKind::Create(_) | EventKind::Remove(_) | EventKind::Modify(_) | EventKind::Any
    )
}

/// Watches `dirs` (those that exist) and calls `on_change` after changes to `app_name` settle.
///
/// The callback runs on a background thread. Folders that cannot be watched are skipped; the error is returned
/// only when none could be.
pub fn spawn<F>(
    dirs: &[PathBuf],
    app_name: &'static str,
    settle: Duration,
    on_change: F,
) -> notify::Result<WatchHandle>
where
    F: Fn() + Send + 'static,
{
    // Event paths are canonical (`/private/var/...`), so compare against canonical folders.
    let dirs: Vec<PathBuf> = dirs
        .iter()
        .filter_map(|dir| dir.canonicalize().ok())
        .collect();
    let (tx, rx) = mpsc::channel::<Event>();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        if let Ok(event) = event {
            let _ = tx.send(event);
        }
    })?;
    let mut last_error = None;
    let mut watching = 0;
    for dir in &dirs {
        match watcher.watch(dir, RecursiveMode::NonRecursive) {
            Ok(()) => watching += 1,
            Err(e) => last_error = Some(e),
        }
    }
    if watching == 0 {
        return Err(last_error
            .unwrap_or_else(|| notify::Error::generic("none of the install folders exists")));
    }

    let relevant_dirs = dirs;
    thread::spawn(move || {
        // Ends when the watcher (and with it the sender) is dropped.
        while let Ok(event) = rx.recv() {
            let mut touched = is_change(&event)
                && event
                    .paths
                    .iter()
                    .any(|path| is_relevant(&relevant_dirs, app_name, path));
            loop {
                match rx.recv_timeout(settle) {
                    Ok(event) => {
                        touched |= is_change(&event)
                            && event
                                .paths
                                .iter()
                                .any(|path| is_relevant(&relevant_dirs, app_name, path));
                    }
                    Err(RecvTimeoutError::Timeout) => break,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            if touched {
                on_change();
            }
        }
    });
    Ok(WatchHandle { _watcher: watcher })
}

/// Remembers the last base app that was reported and says whether a new reading is a change.
#[derive(Debug, Default)]
pub struct BaseTracker {
    last: Option<Option<BaseInfo>>,
}

impl BaseTracker {
    /// A tracker that starts from `current`.
    #[must_use]
    pub fn starting_at(current: Option<BaseInfo>) -> Self {
        Self {
            last: Some(current),
        }
    }

    /// Records `now`; returns whether it differs from the previous reading.
    pub fn changed(&mut self, now: &Option<BaseInfo>) -> bool {
        let changed = self.last.as_ref() != Some(now);
        self.last = Some(now.clone());
        changed
    }
}

/// Starts watching the install folders of the real app and emits `base-app-changed` through `sink`.
pub fn start(state: &AppState, sink: impl EventSink + 'static) -> notify::Result<WatchHandle> {
    let initial = state
        .context()
        .and_then(|ctx| service::status(&ctx))
        .ok()
        .and_then(|status| status.base);
    let tracker = std::sync::Mutex::new(BaseTracker::starting_at(initial));
    let state = state.clone();
    spawn(&default_dirs(), OFFICIAL_APP_FILE, SETTLE, move || {
        let Ok(status) = state.context().and_then(|ctx| service::status(&ctx)) else {
            return;
        };
        let changed = tracker
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .changed(&status.base);
        if changed {
            sink.emit(events::Event::BaseAppChanged(status));
        }
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn only_the_official_app_in_a_watched_folder_is_relevant() {
        let dirs = [
            PathBuf::from("/Applications"),
            PathBuf::from("/home/u/Applications"),
        ];
        for yes in [
            "/Applications/Claude.app",
            "/Applications/Claude.app/Contents/Info.plist",
            "/home/u/Applications/Claude.app",
        ] {
            assert!(is_relevant(&dirs, "Claude.app", Path::new(yes)), "{yes}");
        }
        for no in [
            "/Applications/Other.app",
            "/Applications/Other.app/Claude.app",
            "/Applications",
            "/elsewhere/Claude.app",
            "/Applications/Claude.app.zip",
        ] {
            assert!(!is_relevant(&dirs, "Claude.app", Path::new(no)), "{no}");
        }
    }

    fn base(version: &str) -> Option<BaseInfo> {
        Some(BaseInfo {
            path: "/Applications/Claude.app".into(),
            version: version.to_owned(),
        })
    }

    #[test]
    fn the_tracker_reports_only_real_changes() {
        let mut tracker = BaseTracker::starting_at(None);
        assert!(!tracker.changed(&None));
        assert!(tracker.changed(&base("1.0.0")));
        assert!(!tracker.changed(&base("1.0.0")));
        assert!(tracker.changed(&base("1.1.0")));
        assert!(tracker.changed(&None));
        let mut fresh = BaseTracker::default();
        assert!(fresh.changed(&None));
    }

    #[test]
    fn a_missing_folder_is_an_error() {
        let result = spawn(
            &[PathBuf::from("/nonexistent/doppel-test")],
            "Claude.app",
            Duration::from_millis(50),
            || {},
        );
        assert!(result.is_err());
    }

    #[test]
    fn the_callback_runs_when_the_app_appears_and_disappears() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (tx, rx) = mpsc::channel();
        let _watch = spawn(
            std::slice::from_ref(&root),
            "Claude.app",
            Duration::from_millis(200),
            move || {
                let _ = tx.send(());
            },
        )
        .unwrap();
        thread::sleep(Duration::from_millis(500));
        let wait = Duration::from_secs(20);

        // An unrelated app does not count.
        fs::create_dir_all(root.join("Other.app/Contents")).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(2)).is_err());

        fs::create_dir_all(root.join("Claude.app/Contents")).unwrap();
        assert!(rx.recv_timeout(wait).is_ok(), "no event after the install");

        // Drain anything that trailed the install, then remove the app.
        while rx.recv_timeout(Duration::from_secs(1)).is_ok() {}
        fs::remove_dir_all(root.join("Claude.app")).unwrap();
        assert!(rx.recv_timeout(wait).is_ok(), "no event after the removal");
    }
}
