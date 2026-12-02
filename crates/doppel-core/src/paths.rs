//! Comparing folders by what they are, not by how they are spelled.
//!
//! Two paths can name the same folder through a symlinked parent, a different letter case (macOS and Windows
//! volumes are case-insensitive by default) or a trailing slash. Anything that decides "is this the same
//! profile?" before a folder is shared or trashed must go through [`same_dir`] (or [`overlaps`], when a folder inside
//! another counts too), never through string equality.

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

/// The file system identity (device and inode) of `path`, followed through symlinks, when it exists and the
/// platform can tell. Compare two reads of it to know that a path still names the very same folder.
#[must_use]
pub fn file_id(path: &Path) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().map(|m| (m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Whether `a` and `b` are the same folder: equal after resolving symlinks and ignoring letter case, or the very
/// same file system object when both exist. Neither has to exist.
#[must_use]
pub fn same_dir(a: &Path, b: &Path) -> bool {
    let (a, b) = (resolve(a), resolve(b));
    lowercase_parts(&a) == lowercase_parts(&b) || same_file(&a, &b)
}

/// Whether `a` and `b` overlap: they are the same folder, or one is inside the other (compared like [`same_dir`]:
/// resolved symlinks, letter case ignored, and the file system identity of every folder above when it exists).
/// Neither has to exist. Two profiles whose folders overlap are not independent: removing the outer one with its
/// data takes the inner one along.
#[must_use]
pub fn overlaps(a: &Path, b: &Path) -> bool {
    let (a, b) = (resolve(a), resolve(b));
    let (parts_a, parts_b) = (lowercase_parts(&a), lowercase_parts(&b));
    if parts_a.starts_with(&parts_b) || parts_b.starts_with(&parts_a) {
        return true;
    }
    a.ancestors().any(|folder| same_file(folder, &b))
        || b.ancestors().any(|folder| same_file(folder, &a))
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

    #[test]
    fn overlapping_folders_are_equal_or_one_inside_the_other_in_both_directions() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().join("Profiles");
        let child = parent.join("Claude-x");
        assert!(overlaps(&parent, &child));
        assert!(overlaps(&child, &parent));
        assert!(overlaps(&child, &tmp.path().join("profiles/CLAUDE-X/")));
        assert!(overlaps(tmp.path(), &child));
        assert!(overlaps(&child, tmp.path()));
        // Siblings, also with a shared name prefix, do not overlap.
        assert!(!overlaps(&child, &parent.join("Claude-xy")));
        assert!(!overlaps(&parent, &tmp.path().join("Profiles-2")));
    }

    #[cfg(unix)]
    #[test]
    fn overlap_sees_through_symlinks_to_a_parent() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir_all(real.join("Claude-x")).unwrap();
        let alias = tmp.path().join("alias");
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        assert!(overlaps(&alias, &real.join("Claude-x")));
        assert!(overlaps(&real.join("Claude-x"), &alias));
        assert!(overlaps(&alias.join("Claude-x/deeper"), &real));
        assert!(!overlaps(&alias.join("Claude-y"), &real.join("Claude-x")));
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
