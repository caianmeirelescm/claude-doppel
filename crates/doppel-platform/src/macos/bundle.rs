//! The pieces of an app bundle that Doppel changes: `Info.plist` and the main executable.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use doppel_core::{Error, Result};
use plist::{Dictionary, Value};

/// Bundle id of the official Claude app.
pub const OFFICIAL_BUNDLE_ID: &str = "com.anthropic.claudefordesktop";
/// Info.plist key the launcher reads to learn which instance it is.
pub const KEY_INSTANCE_ID: &str = "DoppelInstanceId";
/// Info.plist key the launcher reads as a fallback data dir.
pub const KEY_DATA_DIR: &str = "DoppelDataDir";
/// Info.plist key with the instance's `CLAUDE_CONFIG_DIR`; the launcher reads it only as a fallback when the
/// store is unreadable.
pub const KEY_CLAUDE_CONFIG_DIR: &str = "DoppelClaudeConfigDir";
/// Info.plist key with the bundle id.
pub const KEY_BUNDLE_ID: &str = "CFBundleIdentifier";
const KEY_DISPLAY_NAME: &str = "CFBundleDisplayName";
const KEY_ICON_NAME: &str = "CFBundleIconName";
const KEY_ICON_FILE: &str = "CFBundleIconFile";
const KEY_VERSION: &str = "CFBundleShortVersionString";

/// Name of the original Electron executable once the launcher takes `Claude`'s place.
pub const REAL_BINARY: &str = "Claude-bin";
/// Name of the main executable (the launcher in an instance).
pub const MAIN_BINARY: &str = "Claude";

/// `<app>/Contents/Info.plist`.
pub fn info_plist_path(app: &Path) -> PathBuf {
    app.join("Contents").join("Info.plist")
}

/// `<app>/Contents/MacOS/<name>`.
pub fn macos_binary(app: &Path, name: &str) -> PathBuf {
    app.join("Contents").join("MacOS").join(name)
}

/// Reads the Info.plist of `app` as a dictionary.
pub fn read_info(app: &Path) -> Result<Dictionary> {
    let path = info_plist_path(app);
    let value = Value::from_file(&path)
        .map_err(|e| Error::Platform(format!("cannot read {}: {e}", path.display())))?;
    value
        .into_dictionary()
        .ok_or_else(|| Error::Platform(format!("{} is not a dictionary", path.display())))
}

/// Writes `dict` as the Info.plist of `app` (XML, which every tool understands).
pub fn write_info(app: &Path, dict: Dictionary) -> Result<()> {
    let path = info_plist_path(app);
    Value::Dictionary(dict)
        .to_file_xml(&path)
        .map_err(|e| Error::Platform(format!("cannot write {}: {e}", path.display())))
}

/// A string value of a plist dictionary; empty strings count as absent.
pub fn string<'a>(dict: &'a Dictionary, key: &str) -> Option<&'a str> {
    dict.get(key)
        .and_then(Value::as_string)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// What [`apply_instance_keys`] writes.
#[derive(Debug, Clone, Copy)]
pub struct InstanceKeys<'a> {
    /// `CFBundleIdentifier`.
    pub bundle_id: &'a str,
    /// `CFBundleDisplayName`: the instance name.
    pub display_name: &'a str,
    /// `DoppelInstanceId`.
    pub instance_id: &'a str,
    /// `DoppelDataDir`: absolute `--user-data-dir` of the instance.
    pub data_dir: &'a str,
    /// `DoppelClaudeConfigDir`: absolute `CLAUDE_CONFIG_DIR` of the instance; the key is removed when `None`.
    pub claude_config_dir: Option<&'a str>,
}

/// Edits an Info.plist in place for an instance.
///
/// `CFBundleName` is never touched (Electron uses it to find its helpers) and `CFBundleIconName` is removed,
/// because the asset catalog would otherwise win over the new `.icns`.
pub fn apply_instance_keys(dict: &mut Dictionary, keys: &InstanceKeys<'_>) {
    dict.insert(KEY_BUNDLE_ID.into(), Value::String(keys.bundle_id.into()));
    dict.insert(
        KEY_DISPLAY_NAME.into(),
        Value::String(keys.display_name.into()),
    );
    dict.remove(KEY_ICON_NAME);
    dict.insert(
        KEY_INSTANCE_ID.into(),
        Value::String(keys.instance_id.into()),
    );
    dict.insert(KEY_DATA_DIR.into(), Value::String(keys.data_dir.into()));
    match keys.claude_config_dir {
        Some(dir) => {
            dict.insert(KEY_CLAUDE_CONFIG_DIR.into(), Value::String(dir.into()));
        }
        None => {
            dict.remove(KEY_CLAUDE_CONFIG_DIR);
        }
    }
}

/// The icon file named by `CFBundleIconFile`, with the `.icns` extension added when missing.
pub fn icon_file_name(dict: &Dictionary) -> String {
    let name = string(dict, KEY_ICON_FILE).unwrap_or("electron");
    if name.ends_with(".icns") {
        name.to_owned()
    } else {
        format!("{name}.icns")
    }
}

/// `CFBundleShortVersionString`.
pub fn version(dict: &Dictionary) -> Option<&str> {
    string(dict, KEY_VERSION)
}

/// Whether `app` is a Claude-derived bundle that Doppel may replace or delete: an instance built by Doppel or an
/// adopted copy (bundle id below the official one), and never the official app itself.
pub fn is_claude_instance(dict: &Dictionary) -> bool {
    let Some(id) = string(dict, KEY_BUNDLE_ID) else {
        return false;
    };
    if id == OFFICIAL_BUNDLE_ID {
        return false;
    }
    dict.contains_key(KEY_INSTANCE_ID) || id.starts_with(&format!("{OFFICIAL_BUNDLE_ID}."))
}

/// Whether the app at `app` is the one Doppel built for the instance with this id: a real folder (not a symlink)
/// whose `DoppelInstanceId` is `instance_id`. The registered `app_path` proves nothing by itself, because the app
/// may have been moved and something else may now sit there.
pub fn is_built_for(app: &Path, instance_id: &str) -> bool {
    let is_link = app
        .symlink_metadata()
        .map_or(true, |meta| meta.file_type().is_symlink());
    !is_link
        && read_info(app)
            .ok()
            .and_then(|dict| string(&dict, KEY_INSTANCE_ID).map(str::to_owned))
            .is_some_and(|id| id.eq_ignore_ascii_case(instance_id))
}

/// Replaces `Contents/MacOS/Claude` with the launcher, keeping the original as `Claude-bin`.
pub fn install_launcher(app: &Path, launcher: &Path) -> Result<()> {
    check_mach_o(launcher)?;
    let main = macos_binary(app, MAIN_BINARY);
    let real = macos_binary(app, REAL_BINARY);
    if real.exists() {
        return Err(Error::Platform(format!(
            "{} already has a {REAL_BINARY}; the base app looks like an instance",
            app.display()
        )));
    }
    fs::rename(&main, &real).map_err(|e| Error::io(&main, e))?;
    fs::copy(launcher, &main).map_err(|e| Error::io(launcher, e))?;
    fs::set_permissions(&main, fs::Permissions::from_mode(0o755)).map_err(|e| Error::io(&main, e))
}

/// The launcher must be a real Mach-O: a script would make the bundle signature "unclean" and break `exec`.
fn check_mach_o(path: &Path) -> Result<()> {
    use std::io::Read;
    let mut magic = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map_err(|e| Error::io(path, e))?;
    // 64-bit little endian Mach-O, or a universal ("fat") binary.
    const MACH_O_64: [u8; 4] = [0xcf, 0xfa, 0xed, 0xfe];
    const FAT: [u8; 4] = [0xca, 0xfe, 0xba, 0xbe];
    if magic == MACH_O_64 || magic == FAT {
        Ok(())
    } else {
        Err(Error::Platform(format!(
            "{} is not a Mach-O executable; pass the compiled doppel-launcher",
            path.display()
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Dictionary {
        let mut dict = Dictionary::new();
        dict.insert("CFBundleName".into(), Value::String("Claude".into()));
        dict.insert(
            KEY_BUNDLE_ID.into(),
            Value::String(OFFICIAL_BUNDLE_ID.into()),
        );
        dict.insert(KEY_ICON_NAME.into(), Value::String("AppIcon".into()));
        dict.insert(KEY_ICON_FILE.into(), Value::String("electron".into()));
        dict.insert(KEY_VERSION.into(), Value::String("18.19841.0".into()));
        dict.insert("CFBundleExecutable".into(), Value::String("Claude".into()));
        dict
    }

    fn keys() -> InstanceKeys<'static> {
        InstanceKeys {
            bundle_id: "com.anthropic.claudefordesktop.doppel.work",
            display_name: "Work",
            instance_id: "5b9f7f0e-2f0c-4a53-9d3b-0d6a1f0c1111",
            data_dir: "/data/Claude-work",
            claude_config_dir: None,
        }
    }

    #[test]
    fn the_claude_config_dir_key_follows_the_instance() {
        let mut dict = fixture();
        apply_instance_keys(&mut dict, &keys());
        assert!(!dict.contains_key(KEY_CLAUDE_CONFIG_DIR));

        let with_dir = InstanceKeys {
            claude_config_dir: Some("/home/x/.claude-work"),
            ..keys()
        };
        apply_instance_keys(&mut dict, &with_dir);
        assert_eq!(
            string(&dict, KEY_CLAUDE_CONFIG_DIR),
            Some("/home/x/.claude-work")
        );
        assert_eq!(KEY_CLAUDE_CONFIG_DIR, "DoppelClaudeConfigDir");

        // Clearing it on a rebuild removes the key again.
        apply_instance_keys(&mut dict, &keys());
        assert!(!dict.contains_key(KEY_CLAUDE_CONFIG_DIR));
    }

    #[test]
    fn editing_the_plist_sets_new_keys_and_keeps_the_bundle_name() {
        let mut dict = fixture();
        apply_instance_keys(&mut dict, &keys());
        assert_eq!(string(&dict, "CFBundleName"), Some("Claude"));
        assert_eq!(string(&dict, "CFBundleExecutable"), Some("Claude"));
        assert_eq!(
            string(&dict, KEY_BUNDLE_ID),
            Some("com.anthropic.claudefordesktop.doppel.work")
        );
        assert_eq!(string(&dict, KEY_DISPLAY_NAME), Some("Work"));
        assert!(!dict.contains_key(KEY_ICON_NAME));
        assert_eq!(
            string(&dict, KEY_INSTANCE_ID),
            Some("5b9f7f0e-2f0c-4a53-9d3b-0d6a1f0c1111")
        );
        assert_eq!(string(&dict, KEY_DATA_DIR), Some("/data/Claude-work"));
        // Unrelated keys survive.
        assert_eq!(version(&dict), Some("18.19841.0"));
    }

    #[test]
    fn editing_twice_is_idempotent() {
        let mut once = fixture();
        apply_instance_keys(&mut once, &keys());
        let mut twice = once.clone();
        apply_instance_keys(&mut twice, &keys());
        assert_eq!(once, twice);
    }

    #[test]
    fn plist_round_trips_through_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("X.app");
        fs::create_dir_all(app.join("Contents")).unwrap();
        let mut dict = fixture();
        apply_instance_keys(&mut dict, &keys());
        write_info(&app, dict.clone()).unwrap();
        assert_eq!(read_info(&app).unwrap(), dict);
    }

    #[test]
    fn icon_file_gets_its_extension() {
        let mut dict = fixture();
        assert_eq!(icon_file_name(&dict), "electron.icns");
        dict.insert(KEY_ICON_FILE.into(), Value::String("app.icns".into()));
        assert_eq!(icon_file_name(&dict), "app.icns");
        dict.remove(KEY_ICON_FILE);
        assert_eq!(icon_file_name(&dict), "electron.icns");
    }

    #[test]
    fn only_claude_instances_are_replaceable() {
        let mut dict = fixture();
        assert!(!is_claude_instance(&dict), "the official app");
        apply_instance_keys(&mut dict, &keys());
        assert!(is_claude_instance(&dict), "a Doppel instance");

        let mut adopted = fixture();
        adopted.insert(
            KEY_BUNDLE_ID.into(),
            Value::String("com.anthropic.claudefordesktop.personal".into()),
        );
        assert!(is_claude_instance(&adopted), "an adopted copy");

        let mut other = Dictionary::new();
        other.insert(
            KEY_BUNDLE_ID.into(),
            Value::String("com.apple.Safari".into()),
        );
        assert!(!is_claude_instance(&other), "an unrelated app");
        assert!(!is_claude_instance(&Dictionary::new()), "no bundle id");
    }

    #[test]
    fn launcher_must_be_mach_o() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("script");
        fs::write(&script, "#!/bin/sh\nexit 0\n").unwrap();
        assert!(check_mach_o(&script).is_err());
        let macho = dir.path().join("macho");
        fs::write(&macho, [0xcf, 0xfa, 0xed, 0xfe, 0, 0, 0, 0]).unwrap();
        assert!(check_mach_o(&macho).is_ok());
        assert!(check_mach_o(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn install_launcher_renames_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("X.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join("Contents/MacOS/Claude"), "original").unwrap();
        let launcher = dir.path().join("launcher");
        fs::write(&launcher, [0xcf, 0xfa, 0xed, 0xfe, 1, 2, 3, 4]).unwrap();

        install_launcher(&app, &launcher).unwrap();
        assert_eq!(
            fs::read_to_string(macos_binary(&app, REAL_BINARY)).unwrap(),
            "original"
        );
        assert_eq!(
            fs::read(macos_binary(&app, MAIN_BINARY)).unwrap()[4..],
            [1, 2, 3, 4]
        );
        let mode = fs::metadata(macos_binary(&app, MAIN_BINARY))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o111, 0o111);
        // A second install would clobber the real binary: refused.
        assert!(install_launcher(&app, &launcher).is_err());
    }
}
