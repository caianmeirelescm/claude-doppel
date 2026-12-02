//! Reading the launcher's own bundle and the base app's `Info.plist`.

use std::path::{Path, PathBuf};

/// Info.plist key written by the builder with the instance id.
pub const KEY_INSTANCE_ID: &str = "DoppelInstanceId";
/// Info.plist key written by the builder with the instance data dir (fallback when the store is gone).
pub const KEY_DATA_DIR: &str = "DoppelDataDir";
/// Info.plist key written by the builder with the instance's `CLAUDE_CONFIG_DIR` (fallback when the store is
/// gone, so Claude Code keeps its own config folder instead of silently using the shared `~/.claude`).
pub const KEY_CLAUDE_CONFIG_DIR: &str = "DoppelClaudeConfigDir";
/// Info.plist key with the marketing version of an app.
pub const KEY_VERSION: &str = "CFBundleShortVersionString";

/// Name of the original Electron binary, next to the launcher.
pub const REAL_BINARY: &str = "Claude-bin";

/// What the launcher knows about its own bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnBundle {
    /// The original Electron binary (`Contents/MacOS/Claude-bin`).
    pub real_binary: PathBuf,
    /// `DoppelInstanceId`, if the plist has it.
    pub instance_id: Option<String>,
    /// `DoppelDataDir`, if the plist has it.
    pub data_dir: Option<PathBuf>,
    /// `DoppelClaudeConfigDir`, if the plist has it (older builds do not write it).
    pub claude_config_dir: Option<PathBuf>,
}

/// Inspects the bundle that `exe` (`<App>/Contents/MacOS/Claude`) belongs to.
///
/// A missing or unreadable Info.plist is not an error: the keys are simply absent.
#[must_use]
pub fn inspect(exe: &Path) -> OwnBundle {
    let macos_dir = exe.parent().unwrap_or_else(|| Path::new("."));
    let plist_path = macos_dir.join("..").join("Info.plist");
    OwnBundle {
        real_binary: macos_dir.join(REAL_BINARY),
        instance_id: read_string(&plist_path, KEY_INSTANCE_ID),
        data_dir: read_string(&plist_path, KEY_DATA_DIR).map(PathBuf::from),
        claude_config_dir: read_string(&plist_path, KEY_CLAUDE_CONFIG_DIR)
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute()),
    }
}

/// Reads one string value of a plist file. Empty strings count as absent.
#[must_use]
pub fn read_string(plist_path: &Path, key: &str) -> Option<String> {
    let value = plist::Value::from_file(plist_path).ok()?;
    let text = value.as_dictionary()?.get(key)?.as_string()?.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The marketing version of the app at `app` (`Contents/Info.plist`), unless that app is itself a Doppel
/// instance (an instance can never be the model for another).
#[must_use]
pub fn base_version(app: &Path) -> Option<String> {
    let plist_path = app.join("Contents").join("Info.plist");
    let value = plist::Value::from_file(&plist_path).ok()?;
    let dict = value.as_dictionary()?;
    if dict.contains_key(KEY_INSTANCE_ID) {
        return None;
    }
    let version = dict.get(KEY_VERSION)?.as_string()?.trim();
    (!version.is_empty()).then(|| version.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write_plist(path: &Path, entries: &[(&str, &str)]) {
        let mut dict = plist::Dictionary::new();
        for (key, value) in entries {
            dict.insert((*key).to_owned(), plist::Value::String((*value).to_owned()));
        }
        plist::Value::Dictionary(dict).to_file_xml(path).unwrap();
    }

    #[test]
    fn reads_instance_keys_from_the_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let contents = dir.path().join("X.app/Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        write_plist(
            &contents.join("Info.plist"),
            &[
                (KEY_INSTANCE_ID, "abc"),
                (KEY_DATA_DIR, "/data/x"),
                (KEY_CLAUDE_CONFIG_DIR, "/cfg/x"),
            ],
        );
        let bundle = inspect(&contents.join("MacOS/Claude"));
        assert_eq!(bundle.instance_id.as_deref(), Some("abc"));
        assert_eq!(bundle.data_dir, Some(PathBuf::from("/data/x")));
        assert_eq!(bundle.claude_config_dir, Some(PathBuf::from("/cfg/x")));
        assert!(bundle.real_binary.ends_with("MacOS/Claude-bin"));
    }

    #[test]
    fn missing_plist_yields_no_keys() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = inspect(&dir.path().join("MacOS/Claude"));
        assert_eq!(bundle.instance_id, None);
        assert_eq!(bundle.data_dir, None);
        assert_eq!(bundle.claude_config_dir, None);
    }

    #[test]
    fn a_relative_config_dir_in_the_plist_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let contents = dir.path().join("X.app/Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        write_plist(
            &contents.join("Info.plist"),
            &[(KEY_CLAUDE_CONFIG_DIR, "cfg")],
        );
        assert_eq!(
            inspect(&contents.join("MacOS/Claude")).claude_config_dir,
            None
        );
    }

    #[test]
    fn base_version_ignores_doppel_instances() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Claude.app");
        fs::create_dir_all(app.join("Contents")).unwrap();
        write_plist(&app.join("Contents/Info.plist"), &[(KEY_VERSION, "7.1.0")]);
        assert_eq!(base_version(&app).as_deref(), Some("7.1.0"));
        write_plist(
            &app.join("Contents/Info.plist"),
            &[(KEY_VERSION, "7.1.0"), (KEY_INSTANCE_ID, "abc")],
        );
        assert_eq!(base_version(&app), None);
    }
}
