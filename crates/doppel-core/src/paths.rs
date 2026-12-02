//! Comparing folders by what they are, not by how they are spelled.
//!
//! Two paths can name the same folder through a symlinked parent, a different letter case (macOS and Windows
//! volumes are case-insensitive by default) or a trailing slash. Anything that decides "is this the same
//! profile?" before a folder is shared or trashed must go through [`same_dir`], never through string equality.

use std::path::{Component, Path, PathBuf};

/// `path` with the symlinks of its longest existing prefix resolved and the rest appended as written, so it works
/// for folders that do not exist yet.
#[must_use]
pub fn resolve(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut base = path;
    loop {
        if let Ok(real) = base.canonicalize() {
            return rest.iter().rev().fold(real, |acc, part| acc.join(part));
        }
        match (base.parent(), base.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_owned());
                base = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// The components of `path` that name something (a drive prefix and the folder names) in lower case: volumes are
/// case-insensitive by default on macOS and Windows, so `claude` and `Claude` must count as the same folder even
/// when the file system cannot be asked (the path does not exist). The root and `.`/`..` carry no name.
#[must_use]
pub fn lowercase_parts(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part.to_string_lossy().to_lowercase()),
            Component::Prefix(prefix) => Some(prefix.as_os_str().to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect()
}

/// Whether both paths exist and are the very same file or folder (same device and inode), whatever their
/// spelling. Where the file system identity cannot be read (not Unix), this is `false`: callers also compare the
/// resolved, lower-cased paths.
#[must_use]
pub fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        match (std::fs::metadata(a), std::fs::metadata(b)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
            _ => false,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (a, b);
        false
    }
}

/// Whether `a` and `b` are the same folder: equal after resolving symlinks and ignoring letter case, or the very
/// same file system object when both exist. Neither has to exist.
#[must_use]
pub fn same_dir(a: &Path, b: &Path) -> bool {
    let (a, b) = (resolve(a), resolve(b));
    lowercase_parts(&a) == lowercase_parts(&b) || same_file(&a, &b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_folders_are_compared_by_their_resolved_lowercase_parts() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("Data/Claude-x");
        assert!(same_dir(&a, &tmp.path().join("data/claude-X")));
        assert!(same_dir(&a, &tmp.path().join("Data/Claude-x/")));
        assert!(!same_dir(&a, &tmp.path().join("Data/Claude-y")));
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_parent_is_the_same_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir_all(real.join("Claude-x")).unwrap();
        let alias = tmp.path().join("alias");
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        assert!(same_dir(&real.join("Claude-x"), &alias.join("Claude-x")));
        // Also when the folder itself does not exist yet.
        assert!(same_dir(
            &real.join("Claude-new"),
            &alias.join("Claude-new")
        ));
        assert!(same_file(&real.join("Claude-x"), &alias.join("Claude-x")));
        assert!(!same_dir(&real.join("Claude-x"), &alias.join("Claude-y")));
    }
}
