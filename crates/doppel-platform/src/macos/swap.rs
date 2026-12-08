//! Replacing an app with its rebuilt version, and moving things to the Trash.

use std::ffi::CString;
use std::fmt::Debug;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use doppel_core::{Error, Result};
use trash::macos::{DeleteMethod, TrashContextExtMacos};

use super::copy::clone_tree;

/// Where deleted apps and data go. The real one is the user's Trash; tests inject [`MoveToDir`] so they never
/// fill it with 600 MB apps.
pub trait Trasher: Send + Sync + Debug {
    /// Moves `path` out of the way without destroying it.
    fn trash(&self, path: &Path) -> Result<()>;
}

/// The user's Trash, through `NSFileManager` (no Finder automation permission needed).
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemTrash;

impl Trasher for SystemTrash {
    fn trash(&self, path: &Path) -> Result<()> {
        let mut context = trash::TrashContext::default();
        context.set_delete_method(DeleteMethod::NsFileManager);
        context.delete(path).map_err(|e| {
            Error::Platform(format!("cannot move {} to the Trash: {e}", path.display()))
        })
    }
}

/// Moves items into a folder instead of the Trash (nothing is ever deleted). Name clashes get a numeric suffix.
#[derive(Debug, Clone)]
pub struct MoveToDir(pub PathBuf);

impl Trasher for MoveToDir {
    fn trash(&self, path: &Path) -> Result<()> {
        fs::create_dir_all(&self.0).map_err(|e| Error::io(&self.0, e))?;
        let name = path
            .file_name()
            .ok_or_else(|| Error::Platform(format!("{} has no file name", path.display())))?;
        let mut target = self.0.join(name);
        let mut n = 1;
        while target.symlink_metadata().is_ok() {
            n += 1;
            let mut numbered = name.to_os_string();
            numbered.push(format!(" {n}"));
            target = self.0.join(numbered);
        }
        fs::rename(path, &target).map_err(|e| Error::io(path, e))
    }
}

/// Puts `new` at `final_path`. A previous app at `final_path` goes to `trasher` (see [`retire`]).
///
/// When `final_path` exists, both folders are exchanged in one step with `renamex_np(RENAME_SWAP)`, so there is no
/// moment without an app there; the old app then sits at `new`'s path and is trashed. Where the file system lacks
/// the exchange, the old app is renamed aside first and put back if the final rename fails.
///
/// Returns warnings (the swap itself succeeded, but the old copy could not be trashed and stays at `new`).
pub fn swap_in(new: &Path, final_path: &Path, trasher: &dyn Trasher) -> Result<Vec<String>> {
    if final_path.symlink_metadata().is_err() {
        fs::rename(new, final_path).map_err(|e| Error::io(final_path, e))?;
        return Ok(Vec::new());
    }

    match exchange(new, final_path) {
        Ok(()) => {}
        Err(code) if code == libc::EINVAL || code == libc::ENOTSUP => {
            rename_aside(new, final_path)?;
            // `new` is gone (it is the final app now); the old app is at the aside path.
            return Ok(retire(&aside_path(final_path), final_path, trasher));
        }
        Err(code) => {
            return Err(Error::io(
                final_path,
                std::io::Error::from_raw_os_error(code),
            ));
        }
    }
    // The old app is now at `new`.
    Ok(retire(new, final_path, trasher))
}

/// Sends the old app, now at `old`, to the Trash: a clone of it, and then the folder itself is removed.
///
/// A pinned Dock item follows its app by file identity, not by path. Trashing the old folder itself keeps its
/// identity, so after a rebuild the Dock would point at the copy in the Trash and show the new app, when it runs,
/// as a second icon. A clone (`cp -c`, nearly free on APFS) is a new file, so the Dock finds nothing by identity and
/// goes back to the path, where the new app is. When the clone cannot be made, the old folder itself is trashed, as
/// before. Returns warnings; the new app is in place either way.
fn retire(old: &Path, final_path: &Path, trasher: &dyn Trasher) -> Vec<String> {
    let stem = final_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let clone = final_path.with_file_name(format!(".{stem}.doppel-replaced.app"));
    if clone.symlink_metadata().is_err() && clone_tree(old, &clone).is_ok() {
        if let Err(e) = trasher.trash(&clone) {
            let _ = fs::remove_dir_all(&clone);
            return vec![not_trashed(old, &e)];
        }
        return match fs::remove_dir_all(old) {
            Ok(()) => Vec::new(),
            Err(e) => vec![format!(
                "the new app is in place and a copy of the old one is in the Trash, but {} could not be removed: {e}",
                old.display()
            )],
        };
    }
    match trasher.trash(old) {
        Ok(()) => Vec::new(),
        Err(e) => vec![not_trashed(old, &e)],
    }
}

fn not_trashed(old: &Path, e: &Error) -> String {
    format!(
        "the new app is in place, but the old one could not be moved to the Trash and was left at {}: {e}",
        old.display()
    )
}

fn aside_path(final_path: &Path) -> PathBuf {
    let name = final_path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    final_path.with_file_name(format!(".{name}.doppel-old.app"))
}

/// Fallback without the atomic exchange.
fn rename_aside(new: &Path, final_path: &Path) -> Result<()> {
    let aside = aside_path(final_path);
    if aside.symlink_metadata().is_ok() {
        return Err(Error::Platform(format!(
            "a leftover {} is in the way; remove it and retry",
            aside.display()
        )));
    }
    fs::rename(final_path, &aside).map_err(|e| Error::io(final_path, e))?;
    if let Err(e) = fs::rename(new, final_path) {
        // Put the old app back so the instance is never left without an app.
        let _ = fs::rename(&aside, final_path);
        return Err(Error::io(final_path, e));
    }
    Ok(())
}

/// `renamex_np(a, b, RENAME_SWAP)`; `Err` carries the errno.
fn exchange(a: &Path, b: &Path) -> std::result::Result<(), i32> {
    let (Ok(a), Ok(b)) = (
        CString::new(a.as_os_str().as_bytes()),
        CString::new(b.as_os_str().as_bytes()),
    ) else {
        return Err(libc::EINVAL);
    };
    // SAFETY: both pointers are valid NUL-terminated strings that outlive the call.
    let rc = unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) };
    if rc == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error()
            .raw_os_error()
            .unwrap_or(libc::EIO))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(dir: &Path, name: &str, content: &str) -> PathBuf {
        let path = dir.join(name);
        fs::create_dir_all(path.join("Contents")).unwrap();
        fs::write(path.join("Contents/marker"), content).unwrap();
        path
    }

    fn marker(path: &Path) -> String {
        fs::read_to_string(path.join("Contents/marker")).unwrap()
    }

    #[test]
    fn first_build_is_a_plain_rename() {
        let dir = tempfile::tempdir().unwrap();
        let new = app(dir.path(), ".X.doppel-tmp.app", "new");
        let final_path = dir.path().join("X.app");
        let trash = MoveToDir(dir.path().join("trash"));
        assert!(swap_in(&new, &final_path, &trash).unwrap().is_empty());
        assert_eq!(marker(&final_path), "new");
        assert!(!new.exists());
        assert!(!dir.path().join("trash").exists());
    }

    fn inode(path: &Path) -> u64 {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(path).unwrap().ino()
    }

    /// The one item in the fake Trash.
    fn trashed(dir: &Path) -> PathBuf {
        let items: Vec<PathBuf> = fs::read_dir(dir.join("trash"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(items.len(), 1, "{items:?}");
        items.into_iter().next().unwrap()
    }

    #[test]
    fn rebuild_exchanges_and_trashes_a_copy_of_the_old_app() {
        let dir = tempfile::tempdir().unwrap();
        let final_path = app(dir.path(), "X.app", "old");
        let old_identity = inode(&final_path);
        let new = app(dir.path(), ".X.doppel-tmp.app", "new");
        let trash = MoveToDir(dir.path().join("trash"));
        assert!(swap_in(&new, &final_path, &trash).unwrap().is_empty());
        assert_eq!(marker(&final_path), "new");
        assert!(!new.exists(), "the temporary path is free again");
        // The old app is in the Trash, but not as the folder a pinned Dock item follows by identity.
        let in_trash = trashed(dir.path());
        assert_eq!(marker(&in_trash), "old");
        assert_ne!(inode(&in_trash), old_identity);
        // Nothing is left next to the app.
        let mut names: Vec<String> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["X.app", "trash"]);
    }

    #[test]
    fn the_fallback_path_also_replaces_and_trashes() {
        let dir = tempfile::tempdir().unwrap();
        let final_path = app(dir.path(), "X.app", "old");
        let new = app(dir.path(), ".X.doppel-tmp.app", "new");
        rename_aside(&new, &final_path).unwrap();
        assert_eq!(marker(&final_path), "new");
        let trash = MoveToDir(dir.path().join("trash"));
        let old_identity = inode(&aside_path(&final_path));
        assert!(retire(&aside_path(&final_path), &final_path, &trash).is_empty());
        let in_trash = trashed(dir.path());
        assert_eq!(marker(&in_trash), "old");
        assert_ne!(inode(&in_trash), old_identity);
        assert!(!aside_path(&final_path).exists());
    }

    #[test]
    fn the_fallback_restores_the_old_app_when_the_rename_fails() {
        let dir = tempfile::tempdir().unwrap();
        let final_path = app(dir.path(), "X.app", "old");
        let missing = dir.path().join(".X.doppel-tmp.app");
        assert!(rename_aside(&missing, &final_path).is_err());
        assert_eq!(marker(&final_path), "old");
        assert!(!aside_path(&final_path).exists());
    }

    #[test]
    fn a_failing_trash_is_a_warning_not_an_error() {
        #[derive(Debug)]
        struct Broken;
        impl Trasher for Broken {
            fn trash(&self, _: &Path) -> Result<()> {
                Err(Error::Platform("no trash".into()))
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let final_path = app(dir.path(), "X.app", "old");
        let new = app(dir.path(), ".X.doppel-tmp.app", "new");
        let warnings = swap_in(&new, &final_path, &Broken).unwrap();
        assert_eq!(warnings.len(), 1);
        assert_eq!(marker(&final_path), "new");
        assert_eq!(marker(&new), "old");
        // The copy made for the Trash does not stay behind.
        assert!(!dir.path().join(".X.doppel-replaced.app").exists());
    }

    #[test]
    fn move_to_dir_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let trash = MoveToDir(dir.path().join("trash"));
        for n in 0..3 {
            let item = app(dir.path(), "X.app", &n.to_string());
            trash.trash(&item).unwrap();
        }
        let mut contents: Vec<String> = fs::read_dir(dir.path().join("trash"))
            .unwrap()
            .map(|e| marker(&e.unwrap().path()))
            .collect();
        contents.sort();
        assert_eq!(contents, ["0", "1", "2"]);
    }
}
