//! Detects an instance that is already open.
//!
//! Chromium keeps a `SingletonLock` symlink in the data dir whose target is `<hostname>-<pid>`. The lock is
//! left behind when the app crashes, so presence alone is not enough: the pid must belong to a live process.
//! A lock whose target cannot be parsed is treated as live (we cannot prove it stale), which only skips the
//! update check for that launch.

use std::path::Path;

/// Name of the Chromium singleton lock inside the data dir.
pub const SINGLETON_LOCK: &str = "SingletonLock";

/// Whether the instance with this data dir is already running.
#[must_use]
pub fn is_running(data_dir: &Path) -> bool {
    let lock = data_dir.join(SINGLETON_LOCK);
    if std::fs::symlink_metadata(&lock).is_err() {
        return false;
    }
    match std::fs::read_link(&lock).ok().as_deref().and_then(lock_pid) {
        Some(pid) => process_alive(pid),
        None => true,
    }
}

/// The pid in a `SingletonLock` target such as `my-mac.local-4242`.
fn lock_pid(target: &Path) -> Option<i32> {
    let text = target.to_str()?;
    let (_, pid) = text.rsplit_once('-')?;
    pid.parse::<i32>().ok().filter(|pid| *pid > 0)
}

#[cfg(unix)]
fn process_alive(pid: i32) -> bool {
    // SAFETY: `kill` with signal 0 only checks that the process exists and may be signalled.
    let rc = unsafe { libc::kill(pid, 0) };
    rc == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM)
}

#[cfg(not(unix))]
fn process_alive(_pid: i32) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pid_from_lock_target() {
        assert_eq!(lock_pid(Path::new("my-mac.local-4242")), Some(4242));
        assert_eq!(lock_pid(Path::new("host-with-dashes-7")), Some(7));
        assert_eq!(lock_pid(Path::new("garbage")), None);
        assert_eq!(lock_pid(Path::new("host-0")), None);
        assert_eq!(lock_pid(Path::new("host-abc")), None);
    }

    #[test]
    fn no_lock_means_not_running() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_running(dir.path()));
    }

    #[cfg(unix)]
    #[test]
    fn live_pid_means_running_and_dead_pid_means_stale() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join(SINGLETON_LOCK);
        std::os::unix::fs::symlink(format!("host-{}", std::process::id()), &lock).unwrap();
        assert!(is_running(dir.path()));
        std::fs::remove_file(&lock).unwrap();
        // pid_max is far below this on every platform we run on.
        std::os::unix::fs::symlink("host-2147483646", &lock).unwrap();
        assert!(!is_running(dir.path()));
    }

    #[cfg(unix)]
    #[test]
    fn unparseable_lock_counts_as_running() {
        let dir = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink("garbage", dir.path().join(SINGLETON_LOCK)).unwrap();
        assert!(is_running(dir.path()));
    }
}
