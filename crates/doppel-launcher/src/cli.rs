//! Finding the `doppel` command-line tool that performs the rebuild.

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Environment variable that overrides the lookup.
pub const CLI_ENV: &str = "DOPPEL_CLI";

/// Locations tried in order, after `DOPPEL_CLI`: the installed app, the per-user app, the symlink the app
/// can create, then `PATH`.
#[must_use]
pub fn candidates(home: Option<&Path>, path_var: Option<OsString>) -> Vec<PathBuf> {
    let app_binary = "Doppel for Claude.app/Contents/MacOS/doppel";
    let mut list = vec![Path::new("/Applications").join(app_binary)];
    if let Some(home) = home {
        list.push(home.join("Applications").join(app_binary));
        list.push(home.join(".local/bin/doppel"));
    }
    if let Some(path_var) = path_var {
        list.extend(env::split_paths(&path_var).map(|dir| dir.join(exe_name())));
    }
    list
}

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "doppel.exe"
    } else {
        "doppel"
    }
}

/// The first usable `doppel` executable, if any.
#[must_use]
pub fn find() -> Option<PathBuf> {
    if let Some(explicit) = env::var_os(CLI_ENV).filter(|value| !value.is_empty()) {
        let explicit = PathBuf::from(explicit);
        if explicit.is_file() {
            return Some(explicit);
        }
    }
    let home = env::var_os("HOME").map(PathBuf::from);
    candidates(home.as_deref(), env::var_os("PATH"))
        .into_iter()
        .find(|path| path.is_file())
}

// The only test uses Unix paths; on Windows the whole module would be an unused import.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn lookup_order_is_apps_then_local_bin_then_path() {
        let list = candidates(
            Some(Path::new("/home/u")),
            Some(OsString::from("/opt/bin:/usr/bin")),
        );
        let list: Vec<String> = list.iter().map(|p| p.display().to_string()).collect();
        assert_eq!(
            list,
            [
                "/Applications/Doppel for Claude.app/Contents/MacOS/doppel",
                "/home/u/Applications/Doppel for Claude.app/Contents/MacOS/doppel",
                "/home/u/.local/bin/doppel",
                "/opt/bin/doppel",
                "/usr/bin/doppel",
            ]
        );
    }
}
