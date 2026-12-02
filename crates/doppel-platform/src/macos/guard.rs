//! Safety checks on paths that Doppel creates in or removes: the app destination and the data directory.

use std::path::{Component, Path};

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
        if home.starts_with(data_dir) {
            return refuse("it is the home folder or one of its parents");
        }
        if data_dir == home.join(OFFICIAL_DATA_DIR) {
            return refuse("it is the data directory of the official Claude app");
        }
        if data_dir == home.join("Library") || data_dir == home.join("Library/Application Support")
        {
            return refuse("it is a system folder");
        }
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
}
