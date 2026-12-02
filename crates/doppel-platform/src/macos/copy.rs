//! Copying the base app: an APFS clone (copy on write) wherever the volume supports it.

use std::fs;
use std::path::Path;

use doppel_core::{Error, Result};

use super::cmd::{self, CP, LONG, XATTR};

/// Copies the bundle `src` to the new path `dst`.
///
/// `cp -c` clones the whole tree on APFS, which costs almost no disk space or time (the 660 MB of the app are
/// shared with the original until a file is written); on other volumes it silently falls back to a normal copy.
pub fn clone_tree(src: &Path, dst: &Path) -> Result<()> {
    if dst.symlink_metadata().is_ok() {
        return Err(Error::Platform(format!("{} already exists", dst.display())));
    }
    let attempt = cmd::run_ok(
        "copying the app",
        CP,
        [
            "-c".as_ref(),
            "-R".as_ref(),
            src.as_os_str(),
            dst.as_os_str(),
        ],
        LONG,
    );
    if attempt.is_ok() {
        return Ok(());
    }
    // Retry as a plain copy that keeps modes and links, after removing whatever the clone left behind.
    if dst.symlink_metadata().is_ok() {
        fs::remove_dir_all(dst).map_err(|e| Error::io(dst, e))?;
    }
    cmd::run_ok(
        "copying the app",
        CP,
        [
            "-p".as_ref(),
            "-R".as_ref(),
            src.as_os_str(),
            dst.as_os_str(),
        ],
        LONG,
    )
    .map(|_| ())
}

/// `xattr -cr`: removes quarantine and Finder metadata that would end up in the signature's seal.
pub fn clear_xattrs(app: &Path) -> Result<()> {
    cmd::run_ok(
        "clearing extended attributes",
        XATTR,
        ["-cr".as_ref(), app.as_os_str()],
        LONG,
    )
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_tree_is_copied_with_links_and_modes() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("Src.app");
        fs::create_dir_all(src.join("Contents/MacOS")).unwrap();
        fs::write(src.join("Contents/MacOS/bin"), "binary").unwrap();
        fs::set_permissions(
            src.join("Contents/MacOS/bin"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        std::os::unix::fs::symlink("bin", src.join("Contents/MacOS/link")).unwrap();

        let dst = dir.path().join("Dst.app");
        clone_tree(&src, &dst).unwrap();
        assert_eq!(
            fs::read_to_string(dst.join("Contents/MacOS/bin")).unwrap(),
            "binary"
        );
        let mode = fs::metadata(dst.join("Contents/MacOS/bin"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o755);
        assert!(
            fs::symlink_metadata(dst.join("Contents/MacOS/link"))
                .unwrap()
                .file_type()
                .is_symlink()
        );

        // The copy is independent: writing to it leaves the source alone.
        fs::write(dst.join("Contents/MacOS/bin"), "changed").unwrap();
        assert_eq!(
            fs::read_to_string(src.join("Contents/MacOS/bin")).unwrap(),
            "binary"
        );
        // An existing destination is never overwritten.
        assert!(clone_tree(&src, &dst).is_err());
    }
}
