//! Comparing folders by what they are, not by how they are spelled.
//!
//! Two paths can name the same folder through a symlinked parent, a different letter case (macOS and Windows
//! volumes are case-insensitive by default) or a trailing slash. Anything that decides "is this the same
//! profile?" before a folder is shared or trashed must go through [`same_dir`] (or [`overlaps`], when a folder inside
//! another counts too), never through string equality.

use std::path::{Component, Path, PathBuf, Prefix};

/// `path` with the symlinks of its longest existing prefix resolved and the rest appended as written, so it works
/// for folders that do not exist yet. On Windows the result has no `\\?\` prefix (see [`strip_verbatim`]).
#[must_use]
pub fn resolve(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut base = path;
    loop {
        if let Ok(real) = base.canonicalize() {
            let full = rest.iter().rev().fold(real, |acc, part| acc.join(part));
            return strip_verbatim(&full);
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

/// `path` without the verbatim prefix (`\\?\`) that `canonicalize` puts in front on Windows, when the plain path
/// means the same: many programs do not take the prefix. A path that only works with it (too long, or with a name
/// Windows would read differently) and every path without it are returned as they are.
#[must_use]
pub fn strip_verbatim(path: &Path) -> PathBuf {
    plain_form(path).unwrap_or_else(|| path.to_path_buf())
}

fn plain_form(path: &Path) -> Option<PathBuf> {
    // Classic `MAX_PATH`, minus the 8.3 file name that must still fit in a folder.
    const MAX_PLAIN: usize = 248;
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return None;
    };
    let mut plain = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => PathBuf::from(format!("{}:\\", char::from(letter))),
        Prefix::VerbatimUNC(server, share) => {
            let mut root = std::ffi::OsString::from("\\\\");
            root.push(server);
            root.push("\\");
            root.push(share);
            root.push("\\");
            PathBuf::from(root)
        }
        _ => return None,
    };
    if components.next() != Some(Component::RootDir) {
        return None;
    }
    for component in components {
        let Component::Normal(part) = component else {
            return None;
        };
        // Not valid Unicode, or not a name the plain form keeps as it is.
        if !crate::slug::is_plain_windows_file_name(part.to_str()?) {
            return None;
        }
        plain.push(part);
    }
    let length = plain.to_str()?.encode_utf16().count();
    (length < MAX_PLAIN).then_some(plain)
}

/// The drive or share of a path in one spelling, with or without the verbatim prefix.
fn prefix_name(prefix: Prefix<'_>) -> Option<String> {
    match prefix {
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            Some(format!("{}:", char::from(letter.to_ascii_lowercase())))
        }
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => Some(format!(
            "\\\\{}\\{}",
            server.to_string_lossy().to_lowercase(),
            share.to_string_lossy().to_lowercase()
        )),
        _ => None,
    }
}

/// The components of `path` that name something (a drive prefix and the folder names) in lower case: volumes are
/// case-insensitive by default on macOS and Windows, so `claude` and `Claude` must count as the same folder even
/// when the file system cannot be asked (the path does not exist). The root and `.`/`..` carry no name, and a drive
/// or share is the same with and without the `\\?\` prefix.
#[must_use]
pub fn lowercase_parts(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(part) => Some(part.to_string_lossy().to_lowercase()),
            Component::Prefix(prefix) => Some(
                prefix_name(prefix.kind())
                    .unwrap_or_else(|| prefix.as_os_str().to_string_lossy().to_lowercase()),
            ),
            _ => None,
        })
        .collect()
}

/// What the file system knows a file or folder by: device and inode on Unix, volume serial number and file id on
/// Windows. Only good for comparing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileId {
    volume: u64,
    file: u128,
}

/// Whether both paths exist and are the very same file or folder, whatever their spelling. Where the file system
/// identity cannot be read, this is `false`: callers also compare the resolved, lower-cased paths.
#[must_use]
pub fn same_file(a: &Path, b: &Path) -> bool {
    // Windows may reuse the id of a file nobody holds open, so both handles stay open until the ids are compared.
    match (identity::read(a), identity::read(b)) {
        (Some((a, _open_a)), Some((b, _open_b))) => a == b,
        _ => false,
    }
}

/// The file system identity of `path`, followed through symlinks, when it exists and the platform can tell.
/// Compare two reads of it to know that a path still names the very same folder.
#[must_use]
pub fn file_id(path: &Path) -> Option<FileId> {
    identity::read(path).map(|(id, _open)| id)
}

/// Whether `a` and `b` are the same app on disk: the same path, or the same file system object (they can differ
/// only by letter case on a case-insensitive volume). Where identities cannot be read, two existing paths that
/// differ only by letter case count as the same app, so a rename never removes the app it has just built.
#[must_use]
pub fn same_app(a: &Path, b: &Path) -> bool {
    if a == b || same_file(a, b) {
        return true;
    }
    let unknown = |path: &Path| path.exists() && file_id(path).is_none();
    unknown(a) && unknown(b) && lowercase_parts(a) == lowercase_parts(b)
}

#[cfg(unix)]
mod identity {
    use std::os::unix::fs::MetadataExt;
    use std::path::Path;

    use super::FileId;

    pub(super) fn read(path: &Path) -> Option<(FileId, ())> {
        let meta = std::fs::metadata(path).ok()?;
        let id = FileId {
            volume: meta.dev(),
            file: u128::from(meta.ino()),
        };
        Some((id, ()))
    }
}

#[cfg(windows)]
mod identity {
    use std::fs::{File, OpenOptions};
    use std::mem::{size_of, zeroed};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::Path;

    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_INFO, FileIdInfo,
        GetFileInformationByHandle, GetFileInformationByHandleEx,
    };

    use super::FileId;

    pub(super) fn read(path: &Path) -> Option<(FileId, File)> {
        // No access rights are needed to read the identity (so a file in use does not matter); the flag is what
        // lets a folder be opened.
        let file = OpenOptions::new()
            .access_mode(0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
            .open(path)
            .ok()?;
        let id = by_file_id(&file).or_else(|| by_index(&file))?;
        Some((id, file))
    }

    /// The 128-bit id (ReFS needs all of it).
    fn by_file_id(file: &File) -> Option<FileId> {
        // SAFETY: the structure is plain data, for which all zeroes is a valid value.
        let mut info: FILE_ID_INFO = unsafe { zeroed() };
        // SAFETY: the handle is open for the whole call, and the pointer and the size are those of `info`.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                file.as_raw_handle(),
                FileIdInfo,
                (&raw mut info).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        };
        let id = u128::from_le_bytes(info.FileId.Identifier);
        // All zeroes or all ones mean "no id".
        (ok != 0 && id != 0 && id != u128::MAX).then_some(FileId {
            volume: info.VolumeSerialNumber,
            file: id,
        })
    }

    /// The older 64-bit index, for file systems that do not have the other one (FAT, some network shares).
    fn by_index(file: &File) -> Option<FileId> {
        // SAFETY: the structure is plain data, for which all zeroes is a valid value.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { zeroed() };
        // SAFETY: the handle is open for the whole call and the pointer is that of `info`.
        let ok = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut info) };
        let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        (ok != 0 && index != 0 && index != u64::MAX).then_some(FileId {
            volume: u64::from(info.dwVolumeSerialNumber),
            file: u128::from(index),
        })
    }
}

#[cfg(not(any(unix, windows)))]
mod identity {
    use std::path::Path;

    use super::FileId;

    pub(super) fn read(_path: &Path) -> Option<(FileId, ())> {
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

    #[test]
    fn a_file_id_names_one_folder_under_any_spelling() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("A.app");
        let b = tmp.path().join("B.app");
        std::fs::create_dir(&a).unwrap();
        std::fs::create_dir(&b).unwrap();
        let spelled = b.join("..").join("A.app");
        assert!(file_id(&a).is_some());
        assert_eq!(file_id(&a), file_id(&spelled));
        assert_ne!(file_id(&a), file_id(&b));
        let none = tmp.path().join("none");
        assert_eq!(file_id(&none), None);
        assert!(same_file(&a, &spelled));
        assert!(!same_file(&a, &b));
        assert!(!same_file(&none, &none));
    }

    #[test]
    fn the_file_id_follows_a_renamed_file_and_not_its_path() {
        let tmp = tempfile::tempdir().unwrap();
        let (file, moved) = (tmp.path().join("f"), tmp.path().join("g"));
        std::fs::write(&file, "1").unwrap();
        let before = file_id(&file);
        std::fs::rename(&file, &moved).unwrap();
        std::fs::write(&file, "2").unwrap();
        assert_eq!(file_id(&moved), before);
        assert_ne!(file_id(&file), before);
    }

    #[test]
    fn same_app_is_the_same_path_or_the_same_object() {
        let tmp = tempfile::tempdir().unwrap();
        let work = tmp.path().join("Work.app");
        let other_case = tmp.path().join("WORK.app");
        std::fs::create_dir(&work).unwrap();
        assert!(same_app(&work, &work));
        assert!(!same_app(&work, &tmp.path().join("Other.app")));
        // Only on a case-insensitive volume does the other spelling name anything.
        assert_eq!(same_app(&work, &other_case), other_case.exists());
        let missing = tmp.path().join("none");
        assert!(same_app(&missing, &missing));
        assert!(!same_app(&missing, &tmp.path().join("NONE")));
    }

    #[cfg(unix)]
    #[test]
    fn same_app_sees_through_symlinks() {
        let tmp = tempfile::tempdir().unwrap();
        let app = tmp.path().join("A.app");
        std::fs::create_dir(&app).unwrap();
        let link = tmp.path().join("link.app");
        std::os::unix::fs::symlink(&app, &link).unwrap();
        assert!(same_app(&app, &link));
    }

    #[test]
    fn paths_without_a_verbatim_prefix_are_left_alone() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(strip_verbatim(tmp.path()), tmp.path());
        assert_eq!(strip_verbatim(Path::new("a/b")), Path::new("a/b"));
    }

    #[cfg(windows)]
    #[test]
    fn the_verbatim_prefix_is_removed_when_the_plain_path_means_the_same() {
        let strip = |path: &str| strip_verbatim(Path::new(path)).display().to_string();
        assert_eq!(strip(r"\\?\C:\Users\me"), r"C:\Users\me");
        assert_eq!(strip(r"\\?\C:\"), r"C:\");
        assert_eq!(strip(r"\\?\UNC\server\share\x"), r"\\server\share\x");
        assert_eq!(strip(r"C:\Users\me"), r"C:\Users\me");
        assert_eq!(strip(r"\\server\share\x"), r"\\server\share\x");
        let long = format!(r"\\?\C:\{}", "x\\".repeat(130) + "y");
        for kept in [
            r"\\?\C:\a.",
            r"\\?\C:\a \b",
            r"\\?\C:\NUL",
            r"\\?\C:\a?b",
            r"\\?\Volume{0}\x",
            long.as_str(),
        ] {
            assert_eq!(strip(kept), kept);
        }
    }

    #[cfg(windows)]
    #[test]
    fn the_verbatim_prefix_does_not_make_another_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let resolved = resolve(&tmp.path().join("missing"));
        assert!(!resolved.to_string_lossy().starts_with(r"\\?\"));
        let pairs = [
            (r"\\?\C:\Data\x", r"c:\data\X"),
            (r"\\?\UNC\Server\Share\x", r"\\server\share\X"),
        ];
        for (verbatim, plain) in pairs {
            assert_eq!(
                lowercase_parts(Path::new(verbatim)),
                lowercase_parts(Path::new(plain))
            );
        }
        assert_ne!(
            lowercase_parts(Path::new(r"C:\x")),
            lowercase_parts(Path::new(r"D:\x"))
        );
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
