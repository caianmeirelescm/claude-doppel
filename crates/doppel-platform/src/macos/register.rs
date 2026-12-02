//! Telling the system about a new app: Launch Services and the Dock.

use std::path::Path;

use doppel_core::Result;

use super::cmd::{self, KILLALL, LSREGISTER, SHORT};

/// Whether `dest` is a folder where the system should be told about apps: `/Applications` or `~/Applications`.
///
/// Temporary or custom destinations (tests, side-by-side builds) are never registered, even when registering is
/// enabled, so they cannot leak entries into Launch Services or restart the Dock.
pub fn is_system_apps_dir(dest: &Path, home: Option<&Path>) -> bool {
    dest == Path::new("/Applications") || home.is_some_and(|home| dest == home.join("Applications"))
}

/// Whether to register: the option is on and the destination is a system apps folder.
pub fn should_register(enabled: bool, dest: &Path, home: Option<&Path>) -> bool {
    enabled && is_system_apps_dir(dest, home)
}

/// `lsregister -f <app>` followed by `killall Dock`, so the new icon and name show up.
pub fn register(app: &Path) -> Result<()> {
    cmd::run_ok(
        "registering the app with Launch Services",
        LSREGISTER,
        ["-f".as_ref(), app.as_os_str()],
        SHORT,
    )?;
    // `killall` exits non-zero when the Dock is not running (e.g. no login session): not worth failing for.
    let _ = cmd::run(KILLALL, ["Dock"], SHORT)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_two_applications_folders_are_registered() {
        let home = Path::new("/Users/someone");
        assert!(is_system_apps_dir(Path::new("/Applications"), Some(home)));
        assert!(is_system_apps_dir(
            Path::new("/Users/someone/Applications"),
            Some(home)
        ));
        for other in [
            "/Applications/Utilities",
            "/Applications/Claude.app",
            "/tmp/doppel",
            "/var/folders/x/T/apps",
            "/Users/someone/Applications/Sub",
            "/Users/someone",
            "/Users/other/Applications",
            "Applications",
        ] {
            assert!(!is_system_apps_dir(Path::new(other), Some(home)), "{other}");
        }
        assert!(!is_system_apps_dir(
            Path::new("/Users/someone/Applications"),
            None
        ));
    }

    #[test]
    fn the_option_must_be_on_too() {
        let home = Path::new("/Users/someone");
        assert!(should_register(
            true,
            Path::new("/Applications"),
            Some(home)
        ));
        assert!(!should_register(
            false,
            Path::new("/Applications"),
            Some(home)
        ));
        assert!(!should_register(true, Path::new("/tmp/x"), Some(home)));
    }
}
