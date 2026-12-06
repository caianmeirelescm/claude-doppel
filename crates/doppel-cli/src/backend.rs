//! The operating-system specific pieces the CLI needs, behind functions that compile everywhere.
//!
//! On macOS and Windows they call `doppel-platform`; on other systems they report that the feature is unavailable.

use std::path::{Path, PathBuf};

use doppel_core::{Platform, Settings};

use crate::context::Options;
use crate::error::Result;

/// File name of the launcher binary.
pub const LAUNCHER_FILE_NAME: &str = if cfg!(windows) {
    "doppel-launcher.exe"
} else {
    "doppel-launcher"
};

/// Where the launcher is looked for, in order, when no explicit path is given: next to the running `doppel`
/// executable, one folder up (where `cargo` puts test executables' siblings), then the installed Doppel app.
#[must_use]
pub fn launcher_candidates(exe: Option<&Path>, home: Option<&Path>) -> Vec<PathBuf> {
    let mut list = Vec::new();
    if let Some(dir) = exe.and_then(Path::parent) {
        list.push(dir.join(LAUNCHER_FILE_NAME));
        if let Some(parent) = dir.parent() {
            list.push(parent.join(LAUNCHER_FILE_NAME));
        }
    }
    // The Windows installer puts the app, the CLI and the launcher in one folder.
    if cfg!(windows) {
        return list;
    }
    let app_binary = format!("Doppel for Claude.app/Contents/MacOS/{LAUNCHER_FILE_NAME}");
    list.push(Path::new("/Applications").join(&app_binary));
    if let Some(home) = home {
        list.push(home.join("Applications").join(&app_binary));
    }
    list
}

/// The launcher to install into instances: `explicit` (`--launcher` / `DOPPEL_LAUNCHER`), else the first
/// existing candidate of [`launcher_candidates`]. `None` when nothing is found (the build then reports it).
#[must_use]
pub fn resolve_launcher(explicit: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = explicit.filter(|p| !p.as_os_str().is_empty()) {
        return Some(path.to_path_buf());
    }
    // `current_exe` may be a symlink (`~/.local/bin/doppel`); the launcher sits next to the real file.
    let exe = std::env::current_exe()
        .ok()
        .map(|exe| exe.canonicalize().unwrap_or(exe));
    let home = std::env::var_os("HOME").map(PathBuf::from);
    launcher_candidates(exe.as_deref(), home.as_deref())
        .into_iter()
        .find(|path| path.is_file())
}

/// Builds the platform backend for this operating system with `dest_dir` as the folder that receives apps.
#[cfg(target_os = "macos")]
pub fn make_platform(
    options: &Options,
    settings: &Settings,
    dest_dir: &Path,
    data_root: &Path,
) -> Result<Box<dyn Platform>> {
    use std::sync::Arc;

    use doppel_platform::macos::{MacPlatform, MoveToDir};

    let mut platform = MacPlatform::new()
        .dest_dir(dest_dir)
        .register(options.register)
        .data_root(data_root)
        .base_app_path(settings.base_app_path.clone())
        .amfi_smoke(options.amfi_smoke);
    if let Some(launcher) = resolve_launcher(options.launcher.as_deref()) {
        platform = platform.launcher_path(launcher);
    }
    // Build locks live next to the store, so every process working on this store shares them.
    let home = match &options.home {
        Some(home) => Some(home.clone()),
        None => doppel_core::doppel_home().ok(),
    };
    if let Some(home) = home {
        platform = platform.lock_dir(home.join("locks"));
    }
    if let Some(dir) = &options.trash_dir {
        platform = platform.trasher(Arc::new(MoveToDir(dir.clone())));
    }
    Ok(Box::new(platform))
}

/// Builds the platform backend for this operating system with `dest_dir` as the folder that receives shortcuts.
#[cfg(windows)]
pub fn make_platform(
    options: &Options,
    settings: &Settings,
    dest_dir: &Path,
    _data_root: &Path,
) -> Result<Box<dyn Platform>> {
    use std::sync::Arc;

    use doppel_platform::windows::{MoveToDir, WindowsPlatform};

    let mut platform = WindowsPlatform::new()?
        .dest_dir(dest_dir)
        .preferred_family(settings.base_package_family.clone());
    if let Some(root) = &options.data_root {
        platform = platform.data_root(root);
    }
    if let Some(launcher) = resolve_launcher(options.launcher.as_deref()) {
        platform = platform.launcher_path(launcher);
    }
    let home = match &options.home {
        Some(home) => Some(home.clone()),
        None => doppel_core::doppel_home().ok(),
    };
    if let Some(home) = home {
        platform = platform.lock_dir(home.join("locks"));
    }
    if let Some(dir) = &options.trash_dir {
        platform = platform.recycler(Arc::new(MoveToDir(dir.clone())));
    }
    Ok(Box::new(platform))
}

/// Builds the platform backend for this operating system.
#[cfg(not(any(target_os = "macos", windows)))]
pub fn make_platform(
    _options: &Options,
    _settings: &Settings,
    _dest_dir: &Path,
    _data_root: &Path,
) -> Result<Box<dyn Platform>> {
    Err(doppel_core::Error::Unsupported(format!(
        "managing instances is not implemented for {} yet",
        std::env::consts::OS
    ))
    .into())
}

/// `codesign --verify --deep --strict` on the app.
#[cfg(target_os = "macos")]
pub fn verify_signature(app: &Path) -> std::result::Result<(), String> {
    doppel_platform::macos::verify::verify_bundle(app).map_err(|e| e.to_string())
}

/// `codesign --verify --deep --strict` on the app.
#[cfg(not(target_os = "macos"))]
pub fn verify_signature(_app: &Path) -> std::result::Result<(), String> {
    Err("code-signing checks are only available on macOS".to_owned())
}

/// Result of checking that `Claude-bin` satisfies the designated requirement of the bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequirementCheck {
    /// `Claude-bin` satisfies the requirement.
    Satisfied,
    /// The requirement is an ad-hoc `cdhash` one, which `Claude-bin` can never satisfy.
    AdHoc,
    /// The requirement is not satisfied (or could not be checked); the text says why.
    Failed(String),
}

/// Checks that `Claude-bin` satisfies the designated requirement of the bundle.
#[cfg(target_os = "macos")]
pub fn verify_real_binary(app: &Path) -> RequirementCheck {
    use doppel_platform::macos::verify;

    match verify::designated_requirement(app) {
        Ok(requirement) if requirement.starts_with("cdhash") => RequirementCheck::AdHoc,
        Ok(_) => match verify::verify_real_binary(app) {
            Ok(()) => RequirementCheck::Satisfied,
            Err(e) => RequirementCheck::Failed(e.to_string()),
        },
        Err(e) => RequirementCheck::Failed(e.to_string()),
    }
}

/// Checks that `Claude-bin` satisfies the designated requirement of the bundle.
#[cfg(not(target_os = "macos"))]
pub fn verify_real_binary(_app: &Path) -> RequirementCheck {
    RequirementCheck::Failed("code-signing checks are only available on macOS".to_owned())
}

/// Name of the self-signed identity the Doppel app creates for itself.
pub const DOPPEL_LOCAL_IDENTITY: &str = "Doppel Local Signing";

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn launcher_candidates_follow_the_documented_order() {
        let list = launcher_candidates(
            Some(Path::new("/opt/doppel/bin/doppel")),
            Some(Path::new("/home/u")),
        );
        let list: Vec<String> = list.iter().map(|p| p.display().to_string()).collect();
        assert_eq!(
            list,
            [
                "/opt/doppel/bin/doppel-launcher",
                "/opt/doppel/doppel-launcher",
                "/Applications/Doppel for Claude.app/Contents/MacOS/doppel-launcher",
                "/home/u/Applications/Doppel for Claude.app/Contents/MacOS/doppel-launcher",
            ]
        );
    }

    #[test]
    fn an_explicit_launcher_wins_even_if_it_does_not_exist() {
        let path = Path::new("/nowhere/doppel-launcher");
        assert_eq!(resolve_launcher(Some(path)).as_deref(), Some(path));
    }
}
