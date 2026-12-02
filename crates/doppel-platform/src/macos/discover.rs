//! Finding the official Claude app.

use std::path::{Path, PathBuf};

use doppel_core::{BaseApp, Error, Result, Version};

use super::bundle::{self, KEY_INSTANCE_ID, MAIN_BINARY, OFFICIAL_BUNDLE_ID};
use super::cmd::{self, MDFIND, SHORT};

/// Default install location.
pub const SYSTEM_APP: &str = "/Applications/Claude.app";

/// Where to look, in order: what Spotlight knows, then the two usual folders.
fn candidates(home: Option<&Path>) -> Vec<PathBuf> {
    let mut found = spotlight().unwrap_or_default();
    found.push(PathBuf::from(SYSTEM_APP));
    if let Some(home) = home {
        found.push(home.join("Applications/Claude.app"));
    }
    found
}

/// `mdfind` by bundle id, without copies that sit in the Trash or in a build's temporary folder.
fn spotlight() -> Option<Vec<PathBuf>> {
    let query = format!("kMDItemCFBundleIdentifier == '{OFFICIAL_BUNDLE_ID}'");
    let out = cmd::run(MDFIND, [query.as_str()], SHORT).ok()?;
    out.status
        .success()
        .then(|| parse_mdfind(&out.stdout_text()))
}

/// Parses `mdfind` output: one path per line; leftovers of Doppel builds and Trash contents are skipped.
pub fn parse_mdfind(output: &str) -> Vec<PathBuf> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| line.ends_with(".app"))
        .filter(|line| {
            !line.contains("/.Trash/") && !line.contains("/.Trashes/") && !line.contains(".doppel-")
        })
        .map(PathBuf::from)
        .collect()
}

/// Checks that `path` is the official Claude app (not an instance) and reads its version.
///
/// Returns a human-readable reason when it is not.
pub fn validate_base(path: &Path) -> std::result::Result<BaseApp, String> {
    let dict =
        bundle::read_info(path).map_err(|_| format!("{} is not an app bundle", path.display()))?;
    if dict.contains_key(KEY_INSTANCE_ID) {
        return Err(format!(
            "{} is a Doppel instance, not the official app",
            path.display()
        ));
    }
    if bundle::string(&dict, "CFBundleIdentifier") != Some(OFFICIAL_BUNDLE_ID) {
        return Err(format!(
            "{} does not have the bundle id {OFFICIAL_BUNDLE_ID}",
            path.display()
        ));
    }
    if !bundle::macos_binary(path, MAIN_BINARY).is_file() {
        return Err(format!(
            "{} has no Contents/MacOS/{MAIN_BINARY}",
            path.display()
        ));
    }
    let version =
        bundle::version(&dict).ok_or_else(|| format!("{} has no version", path.display()))?;
    let version = Version::parse(version).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(BaseApp {
        path: path.to_path_buf(),
        version,
        package_family: None,
    })
}

/// Finds the base app: `explicit` when given (and then it must be valid), otherwise the first valid candidate.
pub fn discover(explicit: Option<&Path>, home: Option<&Path>) -> Result<BaseApp> {
    if let Some(path) = explicit {
        return validate_base(path).map_err(Error::Platform);
    }
    candidates(home)
        .iter()
        .find_map(|path| validate_base(path).ok())
        .ok_or(Error::BaseAppNotFound)
}

#[cfg(test)]
mod tests {
    use super::*;
    use plist::{Dictionary, Value};

    fn fake_app(dir: &Path, name: &str, entries: &[(&str, &str)], with_binary: bool) -> PathBuf {
        let app = dir.join(name);
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        if with_binary {
            std::fs::write(app.join("Contents/MacOS/Claude"), "x").unwrap();
        }
        let mut dict = Dictionary::new();
        for (key, value) in entries {
            dict.insert((*key).into(), Value::String((*value).into()));
        }
        bundle::write_info(&app, dict).unwrap();
        app
    }

    #[test]
    fn mdfind_output_is_filtered() {
        let output = "\
/Applications/Claude.app
/Users/x/.Trash/Claude.app
/Users/x/Applications/Claude.app
/private/var/folders/ab/.Doppel Test.doppel-tmp.app
/Volumes/Backup/.Trashes/501/Claude.app
/Users/x/Downloads/readme.txt

";
        assert_eq!(
            parse_mdfind(output),
            [
                PathBuf::from("/Applications/Claude.app"),
                PathBuf::from("/Users/x/Applications/Claude.app")
            ]
        );
    }

    #[test]
    fn the_official_app_is_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let app = fake_app(
            dir.path(),
            "Claude.app",
            &[
                ("CFBundleIdentifier", OFFICIAL_BUNDLE_ID),
                ("CFBundleShortVersionString", "18.19841.0"),
            ],
            true,
        );
        let base = validate_base(&app).unwrap();
        assert_eq!(base.version.as_str(), "18.19841.0");
        assert_eq!(base.path, app);
        assert_eq!(discover(Some(&app), None).unwrap(), base);
    }

    #[test]
    fn instances_and_lookalikes_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let instance = fake_app(
            dir.path(),
            "Work.app",
            &[
                ("CFBundleIdentifier", OFFICIAL_BUNDLE_ID),
                ("CFBundleShortVersionString", "1.0.0"),
                ("DoppelInstanceId", "5b9f7f0e-2f0c-4a53-9d3b-0d6a1f0c1111"),
            ],
            true,
        );
        assert!(validate_base(&instance).unwrap_err().contains("instance"));

        let other = fake_app(
            dir.path(),
            "Other.app",
            &[
                ("CFBundleIdentifier", "com.example.other"),
                ("CFBundleShortVersionString", "1.0.0"),
            ],
            true,
        );
        assert!(validate_base(&other).is_err());

        let no_binary = fake_app(
            dir.path(),
            "NoBinary.app",
            &[
                ("CFBundleIdentifier", OFFICIAL_BUNDLE_ID),
                ("CFBundleShortVersionString", "1.0.0"),
            ],
            false,
        );
        assert!(validate_base(&no_binary).is_err());

        let bad_version = fake_app(
            dir.path(),
            "BadVersion.app",
            &[
                ("CFBundleIdentifier", OFFICIAL_BUNDLE_ID),
                ("CFBundleShortVersionString", "not-a-version"),
            ],
            true,
        );
        assert!(validate_base(&bad_version).is_err());
        assert!(validate_base(&dir.path().join("missing.app")).is_err());
        // An explicit path that is invalid is reported with its reason, not as "not installed".
        assert!(matches!(
            discover(Some(&instance), None),
            Err(Error::Platform(_))
        ));
    }
}
