//! Where this process runs: package identity, redirected AppData and the Windows build.

use std::fs;
use std::path::Path;

use doppel_core::paths::same_file;
use doppel_core::{Error, Result};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::core::PWSTR;

use super::package::FAMILIES;

/// First build of Windows 11.
const MIN_BUILD: u32 = 22000;

/// The package family this process belongs to, if any.
fn own_package_family() -> Option<String> {
    let mut length = 0u32;
    // SAFETY: a null buffer with length 0 only asks for the length.
    let _ = unsafe { GetCurrentPackageFamilyName(&raw mut length, None) };
    if length == 0 {
        return None;
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: the buffer holds `length` UTF-16 units.
    let code =
        unsafe { GetCurrentPackageFamilyName(&raw mut length, Some(PWSTR(buffer.as_mut_ptr()))) };
    (code.0 == 0).then(|| String::from_utf16_lossy(&buffer[..(length as usize).saturating_sub(1)]))
}

/// Whether `%APPDATA%` is really the private copy of a Claude package. A child of Claude Desktop sees that copy
/// even though it has no package identity: the same folder (by file id) then shows up at both paths.
pub(super) fn is_virtualized(local: &Path, roaming: &Path) -> bool {
    FAMILIES.iter().any(|family| {
        let cache = local
            .join("Packages")
            .join(family)
            .join("LocalCache")
            .join("Roaming");
        fs::read_dir(cache).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|entry| same_file(&entry.path(), &roaming.join(entry.file_name())))
        })
    })
}

/// Fails when Doppel would read and write a package's private copy of AppData instead of the real one.
pub(super) fn ensure_real_app_data(local: &Path, roaming: &Path) -> Result<()> {
    let inside = own_package_family().is_some_and(|own| FAMILIES.contains(&own.as_str()));
    if inside || is_virtualized(local, roaming) {
        return Err(Error::Platform(
            "Doppel was started from inside Claude, where Windows redirects its files. Open it from the Start menu, or from a terminal you opened yourself."
                .to_owned(),
        ));
    }
    Ok(())
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn RtlGetVersion(info: *mut OSVERSIONINFOW) -> i32;
}

/// Fails on anything older than Windows 11.
pub(super) fn ensure_supported_windows() -> Result<()> {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..OSVERSIONINFOW::default()
    };
    // SAFETY: `info` is a valid structure with its size set.
    let status = unsafe { RtlGetVersion(&raw mut info) };
    if status == 0 && info.dwBuildNumber < MIN_BUILD {
        return Err(Error::Unsupported(format!(
            "Doppel for Claude needs Windows 11 (build {MIN_BUILD} or newer); this is build {}",
            info.dwBuildNumber
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirected_folder_is_the_same_file_at_both_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let (local, roaming) = (tmp.path().join("Local"), tmp.path().join("Roaming"));
        let cache = local
            .join("Packages")
            .join(FAMILIES[0])
            .join(r"LocalCache\Roaming");
        fs::create_dir_all(cache.join("Microsoft")).unwrap();
        fs::create_dir_all(roaming.join("Microsoft")).unwrap();
        assert!(!is_virtualized(&local, &roaming));
        // The private copy standing in for the real folder, as a redirected process sees it.
        assert!(is_virtualized(&local, &cache));
    }

    #[test]
    fn this_windows_is_supported() {
        ensure_supported_windows().unwrap();
    }
}
