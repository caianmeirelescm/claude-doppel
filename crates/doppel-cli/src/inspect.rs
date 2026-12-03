//! Read-only looks at app bundles: Info.plist, the main executable, the legacy wrapper script.
//!
//! These work on the files only (no process is started), so they compile and run on any operating system and
//! can be tested with fixture folders.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use plist::Dictionary;

/// Bundle id of the official Claude app.
pub const OFFICIAL_BUNDLE_ID: &str = "com.anthropic.claudefordesktop";
/// Info.plist key that marks an app built by Doppel.
pub const KEY_INSTANCE_ID: &str = "DoppelInstanceId";
/// Main executable of the app (the launcher in a Doppel instance, a wrapper script in a legacy copy).
pub const MAIN_BINARY: &str = "Claude";
/// The real Electron executable once the main one is replaced.
pub const REAL_BINARY: &str = "Claude-bin";

/// `<app>/Contents/MacOS/<name>`.
#[must_use]
pub fn macos_binary(app: &Path, name: &str) -> PathBuf {
    app.join("Contents").join("MacOS").join(name)
}

/// Reads `<app>/Contents/Info.plist`.
pub fn read_plist(app: &Path) -> Result<Dictionary, String> {
    let path = app.join("Contents").join("Info.plist");
    plist::Value::from_file(&path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?
        .into_dictionary()
        .ok_or_else(|| format!("{} is not a dictionary", path.display()))
}

/// A non-empty string value of a plist dictionary.
#[must_use]
pub fn plist_string(dict: &Dictionary, key: &str) -> Option<String> {
    dict.get(key)
        .and_then(plist::Value::as_string)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Whether the file starts with a Mach-O (or universal binary) magic number.
#[must_use]
pub fn is_mach_o(path: &Path) -> bool {
    let mut magic = [0u8; 4];
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    if file.read_exact(&mut magic).is_err() {
        return false;
    }
    matches!(
        magic,
        [0xCF, 0xFA, 0xED, 0xFE]
            | [0xCE, 0xFA, 0xED, 0xFE]
            | [0xFE, 0xED, 0xFA, 0xCF]
            | [0xFE, 0xED, 0xFA, 0xCE]
            | [0xCA, 0xFE, 0xBA, 0xBE]
            | [0xBE, 0xBA, 0xFE, 0xCA]
    )
}

/// A quick structural check of an instance app, with no signature check and no process: the Info.plist belongs
/// to this instance, the main executable is a Mach-O file (the launcher, not a script) and `Claude-bin` exists.
pub fn quick_health(app: &Path, instance_id: &str) -> Result<(), String> {
    let dict = read_plist(app)?;
    match plist_string(&dict, KEY_INSTANCE_ID) {
        Some(found) if found.eq_ignore_ascii_case(instance_id) => {}
        Some(_) => return Err("the app belongs to another instance".to_owned()),
        None => return Err("the app was not built by Doppel (run `doppel rebuild`)".to_owned()),
    }
    let main = macos_binary(app, MAIN_BINARY);
    if !main.is_file() {
        return Err(format!("{MAIN_BINARY} is missing"));
    }
    if !is_mach_o(&main) {
        return Err(format!(
            "{MAIN_BINARY} is not the launcher (run `doppel rebuild`)"
        ));
    }
    if !macos_binary(app, REAL_BINARY).is_file() {
        return Err(format!("{REAL_BINARY} is missing"));
    }
    Ok(())
}

/// The data directory a legacy wrapper script passes as `--user-data-dir`.
///
/// Understands `--user-data-dir=<dir>` and `--user-data-dir <dir>` with the value unquoted, in single or double
/// quotes, or with the whole flag quoted (`"--user-data-dir=<dir>"`); a leading `~`, `$HOME` and `${HOME}` are
/// expanded with `home`. Comment lines are ignored. Returns `None` when no absolute directory can be found.
#[must_use]
pub fn parse_wrapper_data_dir(script: &str, home: Option<&Path>) -> Option<PathBuf> {
    const FLAG: &str = "--user-data-dir";
    for line in script.lines() {
        if line.trim_start().starts_with('#') {
            continue;
        }
        let Some(at) = line.find(FLAG) else {
            continue;
        };
        let before = line[..at].chars().next_back();
        let rest = &line[at + FLAG.len()..];
        let rest = match rest.chars().next() {
            Some('=') => &rest[1..],
            Some(c) if c.is_whitespace() => rest.trim_start(),
            _ => continue,
        };
        let value = match before {
            // The whole flag is quoted: the value runs to the matching quote.
            Some(q @ ('"' | '\'')) => read_quoted(rest, q),
            _ => match rest.chars().next() {
                Some(q @ ('"' | '\'')) => read_quoted(&rest[1..], q),
                _ => Some(read_bare(rest)),
            },
        };
        let Some(value) = value else { continue };
        if let Some(path) = expand_home(&value, home) {
            return Some(path);
        }
    }
    None
}

/// Reads up to the closing `quote`, resolving backslash escapes of double-quoted text.
fn read_quoted(text: &str, quote: char) -> Option<String> {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c == quote => return Some(out),
            '\\' if quote == '"' => match chars.next()? {
                e @ ('"' | '\\' | '$' | '`') => out.push(e),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            },
            c => out.push(c),
        }
    }
    None
}

/// Reads an unquoted word (a backslash escapes the next character).
fn read_bare(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c.is_whitespace() => break,
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Expands `~`, `$HOME` and `${HOME}` at the start of a path; `None` if the result is not an absolute path or
/// still contains a variable or command substitution.
fn expand_home(value: &str, home: Option<&Path>) -> Option<PathBuf> {
    let expanded = if let Some(rest) = value.strip_prefix("${HOME}") {
        format!("{}{rest}", home?.display())
    } else if let Some(rest) = value.strip_prefix("$HOME") {
        format!("{}{rest}", home?.display())
    } else if value == "~" || value.starts_with("~/") {
        format!("{}{}", home?.display(), &value[1..])
    } else {
        value.to_owned()
    };
    if expanded.contains('$') || expanded.contains('`') {
        return None;
    }
    let path = PathBuf::from(&expanded);
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    const HOME: &str = "/home/tester";

    #[cfg(unix)]
    fn parse(script: &str) -> Option<PathBuf> {
        parse_wrapper_data_dir(script, Some(Path::new(HOME)))
    }

    #[cfg(unix)]
    #[test]
    fn the_wrapper_of_a_manual_copy_is_parsed() {
        let script = "#!/bin/bash\nexec \"$(dirname \"$0\")/Claude-bin\" --user-data-dir=\"/data/Claude-Legacy\" \"$@\"\n";
        assert_eq!(parse(script), Some(PathBuf::from("/data/Claude-Legacy")));
    }

    #[cfg(unix)]
    #[test]
    fn paths_with_spaces_and_home_variables_are_expanded() {
        let script = "#!/bin/sh\nexec \"$(dirname \"$0\")/Claude-bin\" --user-data-dir=\"$HOME/Library/Application Support/Claude-Personal\" \"$@\"\n";
        assert_eq!(
            parse(script),
            Some(PathBuf::from(
                "/home/tester/Library/Application Support/Claude-Personal"
            ))
        );
        let braces = "exec x --user-data-dir=\"${HOME}/d\"";
        assert_eq!(parse(braces), Some(PathBuf::from("/home/tester/d")));
        let tilde = "exec x --user-data-dir=~/d";
        assert_eq!(parse(tilde), Some(PathBuf::from("/home/tester/d")));
    }

    #[cfg(unix)]
    #[test]
    fn other_quoting_styles_work() {
        assert_eq!(
            parse("exec x --user-data-dir='/a b/c' \"$@\""),
            Some(PathBuf::from("/a b/c"))
        );
        assert_eq!(
            parse("exec x \"--user-data-dir=/a b/c\" \"$@\""),
            Some(PathBuf::from("/a b/c"))
        );
        assert_eq!(
            parse("exec x --user-data-dir /a/b \"$@\""),
            Some(PathBuf::from("/a/b"))
        );
        assert_eq!(
            parse("exec x --user-data-dir=/a\\ b/c"),
            Some(PathBuf::from("/a b/c"))
        );
        assert_eq!(
            parse("exec x --user-data-dir=\"/a/\\\"q\\\"\""),
            Some(PathBuf::from("/a/\"q\""))
        );
    }

    #[cfg(unix)]
    #[test]
    fn comments_and_unresolvable_values_are_skipped() {
        assert_eq!(parse("# --user-data-dir=/old\nexec x"), None);
        assert_eq!(parse("exec x --user-data-dir=\"$DIR/x\""), None);
        assert_eq!(parse("exec x --user-data-dir=relative/path"), None);
        assert_eq!(parse("exec x --user-data-dir=\"$(pwd)/x\""), None);
        assert_eq!(parse("exec x --user-data-dirs=/a"), None);
        assert_eq!(parse("exec x"), None);
        // Without a home folder, `$HOME` cannot be resolved.
        assert_eq!(
            parse_wrapper_data_dir("x --user-data-dir=$HOME/d", None),
            None
        );
        // The first usable line wins.
        assert_eq!(
            parse("echo --user-data-dir=\"$NOPE\"\nexec x --user-data-dir=/ok"),
            Some(PathBuf::from("/ok"))
        );
    }

    #[test]
    fn mach_o_detection_reads_the_magic_number() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("script");
        fs::write(&script, "#!/bin/sh\n").unwrap();
        let binary = dir.path().join("binary");
        fs::write(&binary, [0xCF, 0xFA, 0xED, 0xFE, 0, 0]).unwrap();
        let short = dir.path().join("short");
        fs::write(&short, [0xCF]).unwrap();
        assert!(!is_mach_o(&script));
        assert!(is_mach_o(&binary));
        assert!(!is_mach_o(&short));
        assert!(!is_mach_o(&dir.path().join("missing")));
    }

    fn fixture_app(dir: &Path, id: Option<&str>, main: &[u8], with_real: bool) -> PathBuf {
        let app = dir.join("X.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        let mut dict = Dictionary::new();
        dict.insert(
            "CFBundleIdentifier".into(),
            "com.anthropic.claudefordesktop.x".into(),
        );
        if let Some(id) = id {
            dict.insert(KEY_INSTANCE_ID.into(), id.into());
        }
        plist::Value::Dictionary(dict)
            .to_file_xml(app.join("Contents/Info.plist"))
            .unwrap();
        fs::write(app.join("Contents/MacOS/Claude"), main).unwrap();
        if with_real {
            fs::write(app.join("Contents/MacOS/Claude-bin"), "x").unwrap();
        }
        app
    }

    #[test]
    fn quick_health_accepts_only_a_launcher_based_instance() {
        let dir = tempfile::tempdir().unwrap();
        let macho = [0xCF, 0xFA, 0xED, 0xFE, 0];
        let good = fixture_app(dir.path(), Some("abc"), &macho, true);
        assert_eq!(quick_health(&good, "ABC"), Ok(()));
        assert!(
            quick_health(&good, "other")
                .unwrap_err()
                .contains("another instance")
        );

        let dir2 = tempfile::tempdir().unwrap();
        let script = fixture_app(dir2.path(), Some("abc"), b"#!/bin/sh\n", true);
        assert!(
            quick_health(&script, "abc")
                .unwrap_err()
                .contains("not the launcher")
        );

        let dir3 = tempfile::tempdir().unwrap();
        let no_real = fixture_app(dir3.path(), Some("abc"), &macho, false);
        assert!(
            quick_health(&no_real, "abc")
                .unwrap_err()
                .contains("Claude-bin")
        );

        let dir4 = tempfile::tempdir().unwrap();
        let legacy = fixture_app(dir4.path(), None, b"#!/bin/sh\n", true);
        assert!(
            quick_health(&legacy, "abc")
                .unwrap_err()
                .contains("not built by Doppel")
        );

        assert!(quick_health(&dir.path().join("missing.app"), "abc").is_err());
    }
}
