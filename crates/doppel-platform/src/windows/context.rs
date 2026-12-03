//! Where this process runs: package identity, redirected AppData and the Windows build.

use std::fs::{self, File};
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use doppel_core::paths::same_file;
use doppel_core::{Error, Result};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    GETFINALPATHNAMEBYHANDLE_FLAGS, GetFinalPathNameByHandleW,
};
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

/// Whether AppData is really the private copy of a package. A child of Claude Desktop sees that copy even though it
/// has no package identity: the same folder (by file id) then shows up at both paths.
pub(super) fn is_virtualized(local: &Path, roaming: &Path) -> bool {
    let packages = fs::read_dir(local.join("Packages")).into_iter().flatten();
    packages.flatten().any(|package| {
        let cache = package.path().join("LocalCache");
        [("Roaming", roaming), ("Local", local)]
            .iter()
            .any(|(name, real)| {
                let entries = fs::read_dir(cache.join(name)).into_iter().flatten();
                entries
                    .flatten()
                    .any(|entry| same_file(&entry.path(), &real.join(entry.file_name())))
            })
    })
}

/// Whether a file written below `dir` ends up in the private copy of a package, whatever is there now.
fn writes_are_redirected(dir: &Path) -> bool {
    let Ok(probe) = tempfile::Builder::new()
        .prefix(".doppel-probe-")
        .tempfile_in(dir)
    else {
        return false;
    };
    final_path(probe.as_file()).is_some_and(|path| {
        let path = path.to_lowercase();
        path.contains(r"\appdata\local\packages\") && path.contains(r"\localcache\")
    })
}

fn final_path(file: &File) -> Option<String> {
    let mut buffer = vec![0u16; 32 * 1024];
    // SAFETY: the handle is open and the buffer is passed with its length.
    let length = unsafe {
        GetFinalPathNameByHandleW(
            HANDLE(file.as_raw_handle()),
            &mut buffer,
            GETFINALPATHNAMEBYHANDLE_FLAGS(0),
        )
    };
    let text = buffer.get(..length as usize).filter(|t| !t.is_empty())?;
    Some(String::from_utf16_lossy(text))
}

/// Fails when Doppel would read and write a package's private copy of AppData instead of the real one.
pub(super) fn ensure_real_app_data(local: &Path, roaming: &Path) -> Result<()> {
    let inside = own_package_family().is_some_and(|own| FAMILIES.contains(&own.as_str()));
    if inside
        || is_virtualized(local, roaming)
        || [local, roaming].into_iter().any(writes_are_redirected)
    {
        return Err(Error::Platform(
            "Doppel was started from inside Claude or another packaged app, where Windows redirects its files. Open it from the Start menu, or from a terminal you opened yourself."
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
    fn a_file_written_into_a_package_cache_is_noticed() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!writes_are_redirected(tmp.path()));
        let cache = tmp
            .path()
            .join(r"AppData\Local\Packages\x\LocalCache\Local");
        fs::create_dir_all(&cache).unwrap();
        assert!(writes_are_redirected(&cache));
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 0, "nothing is left");
    }

    #[test]
    fn this_windows_is_supported() {
        ensure_supported_windows().unwrap();
    }
}
