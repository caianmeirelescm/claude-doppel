//! The cross-process lock of a build.
//!
//! The GUI, the CLI and a launcher-spawned rebuild can all build the same instance at the same time, and the
//! staging folder of a build sits next to the final app, so one process could clean up or swap the other's work.
//! Every build therefore holds an exclusive `fs4` lock on `<lock dir>/<instance id>.lock` from the start of its
//! validation to the end of the swap (and the caller's metadata update; see `Platform::lock_instance`, which a
//! delete takes too, so it cannot remove an app that a rebuild is copying or signing). A second builder does **not wait**: it fails at once with a clear
//! "already being built" error, because the first build is about to replace exactly what the second would build.
//!
//! The lock is released when the guard drops, or by the system when the process dies, so a crashed build never
//! leaves a stale lock behind (the empty `.lock` file stays, on purpose: removing it would race with a builder
//! that has just opened it).

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use doppel_core::{Error, Instance, InstanceLock, Result};
use fs4::{FileExt, TryLockError};

/// Folder (inside the Doppel home) that holds the lock files.
pub(crate) const LOCK_DIR_NAME: &str = "locks";

/// What an instance's lock and staging names are keyed by: its id without dashes (32 hex digits).
pub(crate) fn id_key(instance: &Instance) -> String {
    instance.id.simple().to_string()
}

/// Whether `key` is an [`id_key`]; staging folders are parsed back to one, and it ends up in a file name.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn is_id_key(key: &str) -> bool {
    key.len() == 32 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

fn lock_path(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.lock"))
}

fn open(dir: &Path, key: &str) -> Result<(File, PathBuf)> {
    fs::create_dir_all(dir).map_err(|e| Error::io(dir, e))?;
    let path = lock_path(dir, key);
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| Error::io(&path, e))?;
    Ok((file, path))
}

/// Holds the build lock of one instance until dropped.
#[derive(Debug)]
pub(crate) struct BuildLock {
    file: File,
}

impl Drop for BuildLock {
    fn drop(&mut self) {
        // Closing the file releases the lock anyway; unlocking first is just explicit.
        let _ = FileExt::unlock(&self.file);
    }
}

impl InstanceLock for BuildLock {}

/// Takes the build lock of `instance`, or fails at once when another build of it is running.
pub(crate) fn acquire(dir: &Path, instance: &Instance) -> Result<BuildLock> {
    let (file, path) = open(dir, &id_key(instance))?;
    match FileExt::try_lock(&file) {
        Ok(()) => Ok(BuildLock { file }),
        Err(TryLockError::WouldBlock) => Err(Error::Platform(format!(
            "{} is already being built by another Doppel process; wait for it to finish and try again (lock: {})",
            instance.name,
            path.display()
        ))),
        Err(TryLockError::Error(e)) => Err(Error::io(&path, e)),
    }
}

/// Whether a live build holds the lock of the instance with this id key. Errors count as "yes": when in doubt,
/// whatever belongs to that build is left alone.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn is_held(dir: &Path, key: &str) -> bool {
    let Ok((file, _)) = open(dir, key) else {
        return true;
    };
    match FileExt::try_lock(&file) {
        Ok(()) => {
            let _ = FileExt::unlock(&file);
            false
        }
        Err(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use doppel_core::{DataLayout, IconSpec, NewInstance, Placement, Store};

    fn instance(dir: &Path, name: &str) -> Instance {
        Store::in_dir(dir.join("store"))
            .add(NewInstance {
                name: name.to_owned(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                placement: Placement::Derived {
                    app_path: dir.join(format!("{name}.app")),
                    data: DataLayout::new(dir.join("data")),
                },
            })
            .unwrap()
    }

    #[test]
    fn a_second_builder_of_the_same_instance_fails_fast_until_the_first_is_done() {
        let tmp = tempfile::tempdir().unwrap();
        let locks = tmp.path().join("locks");
        let work = instance(tmp.path(), "Work");

        let first = acquire(&locks, &work).unwrap();
        let started = std::time::Instant::now();
        let err = acquire(&locks, &work).unwrap_err().to_string();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(1),
            "must not wait"
        );
        assert!(err.contains("already being built"), "{err}");
        assert!(err.contains("Work"), "{err}");
        assert!(is_held(&locks, &id_key(&work)));

        drop(first);
        assert!(!is_held(&locks, &id_key(&work)));
        let again = acquire(&locks, &work).unwrap();
        drop(again);
    }

    #[test]
    fn different_instances_do_not_block_each_other() {
        let tmp = tempfile::tempdir().unwrap();
        let locks = tmp.path().join("locks");
        let a = instance(tmp.path(), "A");
        let b = instance(tmp.path(), "B");
        let _a = acquire(&locks, &a).unwrap();
        let _b = acquire(&locks, &b).unwrap();
        assert!(is_held(&locks, &id_key(&a)) && is_held(&locks, &id_key(&b)));
    }

    #[test]
    fn id_keys_are_32_hex_digits() {
        let tmp = tempfile::tempdir().unwrap();
        let key = id_key(&instance(tmp.path(), "A"));
        assert!(is_id_key(&key), "{key}");
        for bad in ["", "../etc", "zz".repeat(16).as_str(), &"a".repeat(31)] {
            assert!(!is_id_key(bad), "{bad:?}");
        }
    }
}
