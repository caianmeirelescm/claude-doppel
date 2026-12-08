//! Finding the installed Claude package (MSIX).

use std::path::{Path, PathBuf};

use doppel_core::{BaseApp, Error, Result, Version};
use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
use windows::Win32::Storage::Packaging::Appx::{
    GetPackagePathByFullName, GetPackagesByPackageFamily,
};
use windows::core::{HSTRING, PWSTR};

/// The package families of the official app: the download of the site and the Microsoft Store.
pub(super) const FAMILIES: [&str; 2] =
    ["Claude_pzs8sxrjxfjjc", "AnthropicPBC.Claude_fnn82j28hfe8t"];

/// An installed Claude package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Its family, which survives updates.
    pub family: String,
    /// The install folder of this version.
    pub path: PathBuf,
    /// Its version.
    pub version: Version,
}

impl Package {
    /// The executable inside the package.
    #[must_use]
    pub fn exe(&self) -> PathBuf {
        self.path.join("app").join("Claude.exe")
    }

    pub(super) fn base(&self) -> BaseApp {
        BaseApp {
            path: self.path.clone(),
            version: self.version.clone(),
            package_family: Some(self.family.clone()),
        }
    }
}

/// `Name_version_arch_resource_hash` split into the family (`Name_hash`) and the version.
pub(super) fn parse_full_name(full_name: &str) -> Option<(String, Version)> {
    let parts: Vec<&str> = full_name.split('_').collect();
    let [name, version, _, _, hash] = parts.as_slice() else {
        return None;
    };
    Some((format!("{name}_{hash}"), Version::parse(version).ok()?))
}

/// Whether `exe` is the main executable of a package of a Claude family, whatever its version.
pub(super) fn is_claude_exe(exe: &Path) -> bool {
    claude_exe_family(exe).is_some()
}

/// The family of the Claude package whose main executable is `exe`, or `None` when `exe` is not one.
pub(super) fn claude_exe_family(exe: &Path) -> Option<String> {
    let named = |path: Option<&Path>, name: &str| {
        path.and_then(Path::file_name)
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
    };
    let folder = exe.parent();
    if !named(Some(exe), "claude.exe") || !named(folder, "app") {
        return None;
    }
    let (family, _) = parse_full_name(folder?.parent()?.file_name()?.to_str()?)?;
    FAMILIES.contains(&family.as_str()).then_some(family)
}

fn full_names(family: &str) -> Vec<String> {
    let family = HSTRING::from(family);
    let (mut count, mut length) = (0u32, 0u32);
    // SAFETY: null buffers only ask for the sizes.
    let code =
        unsafe { GetPackagesByPackageFamily(&family, &raw mut count, None, &raw mut length, None) };
    if code != ERROR_INSUFFICIENT_BUFFER || count == 0 {
        return Vec::new();
    }
    let mut names = vec![PWSTR::null(); count as usize];
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: both buffers have the sizes the first call returned.
    let code = unsafe {
        GetPackagesByPackageFamily(
            &family,
            &raw mut count,
            Some(names.as_mut_ptr()),
            &raw mut length,
            Some(PWSTR(buffer.as_mut_ptr())),
        )
    };
    if code.0 != 0 {
        return Vec::new();
    }
    names
        .iter()
        .take(count as usize)
        // SAFETY: the call filled these pointers with NUL-terminated strings inside `buffer`, which is alive.
        .filter_map(|name| unsafe { name.to_string() }.ok())
        .collect()
}

fn path_of(full_name: &str) -> Option<PathBuf> {
    let name = HSTRING::from(full_name);
    let mut length = 0u32;
    // SAFETY: a null buffer only asks for the length.
    let code = unsafe { GetPackagePathByFullName(&name, &raw mut length, None) };
    if code != ERROR_INSUFFICIENT_BUFFER {
        return None;
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: the buffer holds `length` UTF-16 units.
    let code = unsafe {
        GetPackagePathByFullName(&name, &raw mut length, Some(PWSTR(buffer.as_mut_ptr())))
    };
    (code.0 == 0).then(|| {
        PathBuf::from(String::from_utf16_lossy(
            &buffer[..(length as usize).saturating_sub(1)],
        ))
    })
}

/// The packages installed for this user.
pub(super) fn installed() -> Vec<Package> {
    FAMILIES
        .iter()
        .flat_map(|family| full_names(family))
        .filter_map(|full_name| from_folder(&path_of(&full_name)?))
        .collect()
}

/// The package in `folder`, which is named after its full name.
pub(super) fn from_folder(folder: &Path) -> Option<Package> {
    let (family, version) = parse_full_name(folder.file_name()?.to_str()?)?;
    FAMILIES.contains(&family.as_str()).then(|| Package {
        family,
        path: folder.to_path_buf(),
        version,
    })
}

/// The package to use: the preferred family when it is installed, else the newest.
pub(super) fn choose(mut packages: Vec<Package>, preferred: Option<&str>) -> Result<Package> {
    packages.sort_by(|a, b| a.version.cmp(&b.version));
    let wanted = packages
        .iter()
        .rposition(|p| preferred == Some(p.family.as_str()));
    match wanted {
        Some(index) => Ok(packages.swap_remove(index)),
        None => packages.pop().ok_or(Error::BaseAppNotFound),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_family_is_read_from_the_folder_of_the_executable() {
        let exe = |full: &str| {
            PathBuf::from(r"C:\Program Files\WindowsApps")
                .join(full)
                .join("app")
                .join("Claude.exe")
        };
        assert_eq!(
            claude_exe_family(&exe("Claude_1.2.3.0_x64__pzs8sxrjxfjjc")).as_deref(),
            Some("Claude_pzs8sxrjxfjjc")
        );
        assert_eq!(
            claude_exe_family(&exe("AnthropicPBC.Claude_1.2.3.0_arm64__fnn82j28hfe8t")).as_deref(),
            Some("AnthropicPBC.Claude_fnn82j28hfe8t")
        );
        // Another package, another file or another folder is not Claude.
        assert_eq!(claude_exe_family(&exe("Other_1.0.0.0_x64__abc")), None);
        let wrong_file = exe("Claude_1.2.3.0_x64__pzs8sxrjxfjjc").with_file_name("Helper.exe");
        assert_eq!(claude_exe_family(&wrong_file), None);
        assert!(is_claude_exe(&exe("Claude_1.2.3.0_x64__pzs8sxrjxfjjc")));
    }

    fn package(family: &str, version: &str) -> Package {
        Package {
            family: family.to_owned(),
            path: PathBuf::from("x"),
            version: Version::parse(version).unwrap(),
        }
    }

    #[test]
    fn a_full_name_gives_the_family_and_the_version() {
        let (family, version) =
            parse_full_name("Claude_18.19841.1.0_arm64__pzs8sxrjxfjjc").unwrap();
        assert_eq!(family, FAMILIES[0]);
        assert_eq!(version.as_str(), "18.19841.1.0");
        assert!(parse_full_name("Claude_pzs8sxrjxfjjc").is_none());
        assert!(parse_full_name("Claude_x_arm64__pzs8sxrjxfjjc").is_none());
    }

    #[test]
    fn only_the_main_executable_of_a_claude_package_counts() {
        let exe = |text: &str| is_claude_exe(Path::new(text));
        assert!(exe(
            r"C:\P\Claude_1.2.3.0_x64__pzs8sxrjxfjjc\app\claude.exe"
        ));
        assert!(!exe(r"C:\P\Claude_1.2.3.0_x64__other\app\claude.exe"));
        assert!(!exe(
            r"C:\P\Claude_1.2.3.0_x64__pzs8sxrjxfjjc\app\resources\claude.exe"
        ));
        assert!(!exe(r"C:\Tools\app\claude.exe"));
        assert!(!exe(
            r"C:\P\Claude_1.2.3.0_x64__pzs8sxrjxfjjc\app\other.exe"
        ));
    }

    #[test]
    fn the_remembered_family_wins_then_the_newest() {
        let list = || vec![package(FAMILIES[0], "3.0"), package(FAMILIES[1], "2.0")];
        assert_eq!(choose(list(), None).unwrap().family, FAMILIES[0]);
        assert_eq!(
            choose(list(), Some(FAMILIES[1])).unwrap().family,
            FAMILIES[1]
        );
        assert_eq!(choose(list(), Some("gone")).unwrap().family, FAMILIES[0]);
        assert!(matches!(
            choose(Vec::new(), None),
            Err(Error::BaseAppNotFound)
        ));
    }
}
