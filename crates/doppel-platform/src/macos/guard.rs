//! Safety checks on paths that Doppel creates in or removes: the app destination and the data directory.

use std::fs;
use std::path::{Component, Path, PathBuf};

use doppel_core::{Error, Result};

/// The official app keeps its (work) data in `~/Library/Application Support/Claude`; no instance may ever use or
/// delete it.
const OFFICIAL_DATA_DIR: &str = "Library/Application Support/Claude";

fn has_parent_refs(path: &Path) -> bool {
    path.components().any(|c| matches!(c, Component::ParentDir))
}

/// The folder that receives instances must be absolute and must not be inside the base app (copying an app into
/// itself would never finish).
pub fn check_destination(dest: &Path, base_app: &Path) -> Result<()> {
    if !dest.is_absolute() || has_parent_refs(dest) {
        return Err(Error::Platform(format!(
            "the destination folder must be an absolute path without `..`: {}",
            dest.display()
        )));
    }
    let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if canonical(dest).starts_with(canonical(base_app)) {
        return Err(Error::Platform(format!(
            "the destination folder {} is inside the base app",
            dest.display()
        )));
    }
    Ok(())
}

/// `path` with the symlinks of its longest existing prefix resolved and the rest appended as written, so it works
/// for folders that do not exist yet.
fn resolve(path: &Path) -> PathBuf {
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

/// The normal components of `path` in lower case: macOS volumes are case-insensitive by default, so `claude` and
/// `Claude` must count as the same folder even when the file system cannot be asked (the path does not exist).
fn lowercase_parts(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect()
}

/// Whether both paths exist and are the very same file or folder (same device and inode), whatever their spelling.
pub(super) fn same_file(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    match (fs::metadata(a), fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
        _ => false,
    }
}

/// Whether `path` is `protected`, compared by identity when both exist and by case-insensitive components after
/// resolving symlinks otherwise. With `or_inside`, anything below `protected` counts too.
fn is_protected(path: &Path, protected: &Path, or_inside: bool) -> bool {
    let (path, protected) = (resolve(path), resolve(protected));
    let (path_parts, protected_parts) = (lowercase_parts(&path), lowercase_parts(&protected));
    if or_inside {
        if path_parts.starts_with(&protected_parts) {
            return true;
        }
        // Identity of the path itself or of any folder above it (a different spelling of the same folder).
        path.ancestors().any(|folder| same_file(folder, &protected))
    } else {
        path_parts == protected_parts || same_file(&path, &protected)
    }
}

/// Refuses the official profile (and anything inside it), the system folders and the home folder with its
/// parents. Everything is compared as the folders themselves, never as text: a legacy wrapper may spell the
/// official profile `.../claude` or reach it through a symlink.
fn check_protected(data_dir: &Path, home: &Path) -> Result<()> {
    let refuse = |why: &str| {
        Err(Error::Platform(format!(
            "refusing to use {} as an instance data directory: {why}",
            data_dir.display()
        )))
    };
    if is_protected(data_dir, &home.join(OFFICIAL_DATA_DIR), true) {
        return refuse("it is the data directory of the official Claude app, or inside it");
    }
    if is_protected(data_dir, &home.join("Library"), false)
        || is_protected(data_dir, &home.join("Library/Application Support"), false)
    {
        return refuse("it is a system folder");
    }
    // The home folder or one of its parents, under either spelling of the home folder.
    let resolved_home = resolve(home);
    let is_home_or_parent = [home, resolved_home.as_path()]
        .into_iter()
        .flat_map(Path::ancestors)
        .any(|folder| is_protected(data_dir, folder, false));
    if is_home_or_parent {
        return refuse("it is the home folder or one of its parents");
    }
    Ok(())
}

/// A data directory is only ever moved to the Trash if it is clearly a folder of its own: absolute, not too close
/// to the root, not the home folder or one of its ancestors, and not the official app's data directory.
pub fn check_data_dir(data_dir: &Path, home: Option<&Path>) -> Result<()> {
    let refuse = |why: &str| {
        Err(Error::Platform(format!(
            "refusing to use {} as an instance data directory: {why}",
            data_dir.display()
        )))
    };
    if !data_dir.is_absolute() {
        return refuse("it is not an absolute path");
    }
    if has_parent_refs(data_dir) {
        return refuse("it contains `..`");
    }
    let depth = data_dir
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if depth < 3 {
        return refuse("it is too close to the root of the disk");
    }
    if let Some(home) = home {
        check_protected(data_dir, home)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_must_be_absolute_and_outside_the_base_app() {
        let base = Path::new("/Applications/Claude.app");
        assert!(check_destination(Path::new("/Applications"), base).is_ok());
        assert!(check_destination(Path::new("/Users/x/Applications"), base).is_ok());
        assert!(check_destination(Path::new("relative/dir"), base).is_err());
        assert!(check_destination(Path::new("/tmp/../etc"), base).is_err());
        assert!(check_destination(Path::new("/Applications/Claude.app"), base).is_err());
        assert!(check_destination(Path::new("/Applications/Claude.app/Contents"), base).is_err());
    }

    #[test]
    fn data_dirs_that_must_never_be_removed_are_refused() {
        let home = Path::new("/Users/someone");
        let ok = [
            "/Users/someone/Library/Application Support/Claude-work",
            "/Users/someone/Library/Application Support/Claude-Personal",
            "/Volumes/Data/Claude-work",
        ];
        for path in ok {
            assert!(
                check_data_dir(Path::new(path), Some(home)).is_ok(),
                "{path}"
            );
        }
        let refused = [
            "",
            "relative",
            "/",
            "/Users",
            "/Users/someone",
            "/Users/someone/Library",
            "/Users/someone/Library/Application Support",
            "/Users/someone/Library/Application Support/Claude",
            "/Users/someone/Library/Application Support/Claude-work/../Claude",
            "/Applications",
        ];
        for path in refused {
            assert!(
                check_data_dir(Path::new(path), Some(home)).is_err(),
                "{path}"
            );
        }
        assert!(check_data_dir(Path::new("/Users/someone"), None).is_err());
    }

    /// A fake home with the official profile in it, under the temp folder (a case-insensitive APFS volume by
    /// default, which is exactly where the text comparison used to fail).
    fn fake_home() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("home");
        let support = home.join("Library/Application Support");
        fs::create_dir_all(support.join("Claude")).unwrap();
        fs::create_dir_all(support.join("Claude-Personal")).unwrap();
        (tmp, home, support)
    }

    #[test]
    fn the_official_profile_is_refused_under_any_spelling_or_alias() {
        let (_tmp, home, support) = fake_home();
        // Another letter case of the official folder (the same folder on a case-insensitive volume).
        for spelling in ["claude", "CLAUDE", "Claude/"] {
            let path = support.join(spelling);
            assert!(
                check_data_dir(&path, Some(&home)).is_err(),
                "{} must be refused",
                path.display()
            );
        }
        let lowercase_library = home.join("library/application support/claude");
        assert!(check_data_dir(&lowercase_library, Some(&home)).is_err());
        // A symlink to the official profile, and one to a protected parent.
        let alias = support.join("Claude-alias");
        std::os::unix::fs::symlink(support.join("Claude"), &alias).unwrap();
        assert!(check_data_dir(&alias, Some(&home)).is_err());
        let parent_alias = home.join("support-alias");
        std::os::unix::fs::symlink(&support, &parent_alias).unwrap();
        assert!(check_data_dir(&parent_alias, Some(&home)).is_err());
        // A path through a symlink that lands inside the official profile.
        assert!(check_data_dir(&alias.join("Sessions"), Some(&home)).is_err());
        // A symlinked home: the same profile reached through the other spelling of the home folder.
        let home_alias = _tmp.path().join("home-alias");
        std::os::unix::fs::symlink(&home, &home_alias).unwrap();
        let through_alias = home_alias.join("Library/Application Support/Claude");
        assert!(check_data_dir(&through_alias, Some(&home)).is_err());
        assert!(check_data_dir(&home_alias, Some(&home)).is_err());
    }

    #[test]
    fn an_ordinary_profile_next_to_the_official_one_is_still_accepted() {
        let (_tmp, home, support) = fake_home();
        for name in ["Claude-Personal", "Claude-work", "Claude-claude"] {
            let path = support.join(name);
            assert!(check_data_dir(&path, Some(&home)).is_ok(), "{name}");
        }
        // A symlink to an ordinary folder elsewhere.
        let elsewhere = _tmp.path().join("elsewhere/Claude-x");
        fs::create_dir_all(&elsewhere).unwrap();
        let link = support.join("Claude-link");
        std::os::unix::fs::symlink(&elsewhere, &link).unwrap();
        assert!(check_data_dir(&link, Some(&home)).is_ok());
    }
}
