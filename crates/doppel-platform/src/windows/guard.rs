//! Which folders an instance may use as its data directory.

use std::path::{Component, Path, PathBuf};

use doppel_core::paths::{lowercase_parts, overlaps, resolve, same_dir, same_file};
use doppel_core::{Error, Result};

use super::package::FAMILIES;

/// The user's folders the checks are about.
#[derive(Debug, Clone)]
pub(super) struct Roots {
    pub home: PathBuf,
    pub local: PathBuf,
    pub roaming: PathBuf,
}

fn inside(path: &Path, protected: &Path) -> bool {
    let (path, protected) = (resolve(path), resolve(protected));
    lowercase_parts(&path).starts_with(&lowercase_parts(&protected))
        || path.ancestors().any(|folder| same_file(folder, &protected))
}

/// Refuses the official profiles (and anything inside them), system folders and the home folder with its parents.
pub(super) fn check_data_dir(data_dir: &Path, roots: &Roots) -> Result<()> {
    let refuse = |why: &str| {
        Err(Error::Platform(format!(
            "refusing to use {} as an instance data directory: {why}",
            data_dir.display()
        )))
    };
    if !data_dir.is_absolute() {
        return refuse("it is not an absolute path");
    }
    if data_dir
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return refuse("it contains `..`");
    }
    let depth = data_dir
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if depth < 3 {
        return refuse("it is too close to the root of the disk");
    }
    let (local, roaming) = (&roots.local, &roots.roaming);
    let mut official = vec![
        roaming.join("Claude"),
        roaming.join("Claude-3p"),
        local.join("Claude"),
        local.join("Claude-3p"),
    ];
    for family in FAMILIES {
        official.push(local.join("Claude-Data").join(family));
        official.push(local.join("Packages").join(family));
    }
    if official.iter().any(|folder| inside(data_dir, folder)) {
        return refuse("it belongs to the official Claude app");
    }
    if official.iter().any(|folder| inside(folder, data_dir)) {
        return refuse("it contains the folders of the official Claude app");
    }
    let doppel = [local.join("Doppel"), roaming.join("Doppel")];
    if doppel.iter().any(|folder| overlaps(data_dir, folder)) {
        return refuse("it holds the files of Doppel itself");
    }
    let system = [
        local.join("Claude-Data"),
        local.join("Packages"),
        local.clone(),
        roaming.clone(),
        roots.home.join("Documents"),
        roots.home.join("Desktop"),
        roots.home.join("Downloads"),
    ];
    if system.iter().any(|folder| same_dir(data_dir, folder)) {
        return refuse("it is a system folder");
    }
    if roots
        .home
        .ancestors()
        .any(|folder| same_dir(data_dir, folder))
    {
        return refuse("it is the home folder or one of its parents");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_folder_of_its_own_is_accepted() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().join("me");
        let roots = Roots {
            local: home.join(r"AppData\Local"),
            roaming: home.join(r"AppData\Roaming"),
            home: home.clone(),
        };
        std::fs::create_dir_all(roots.roaming.join("Claude")).unwrap();
        let (local, roaming) = (&roots.local, &roots.roaming);
        let fine = [
            local.join(r"Claude-Data\Doppel-work"),
            roaming.join("Claude-work"),
            home.join(r"Profiles\work"),
        ];
        for path in fine {
            check_data_dir(&path, &roots).unwrap();
        }
        let refused = [
            roaming.join("CLAUDE"),
            roaming.join(r"Claude\sub"),
            roaming.join("Claude-3p"),
            local.join(r"Claude-Data\Claude_pzs8sxrjxfjjc"),
            local.join(r"claude-data\claude_pzs8sxrjxfjjc\x"),
            local.join("Claude-Data"),
            local.join(r"Packages\Claude_pzs8sxrjxfjjc\LocalCache\Local\x"),
            local.clone(),
            roaming.clone(),
            home.clone(),
            home.join("AppData"),
            home.join("Documents"),
            roaming.join("Doppel"),
            local.join(r"Doppel\bin"),
            tmp.path().to_path_buf(),
            home.join(r"a\..\..\b"),
            PathBuf::from(r"C:\x"),
            PathBuf::from("relative"),
        ];
        for path in refused {
            assert!(check_data_dir(&path, &roots).is_err(), "{path:?}");
        }
    }
}
