//! Slugs, name validation and the identifiers derived from a slug.

use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::error::{Error, NameError, Result};
use crate::model::DataLayout;

/// Maximum number of characters in an instance name.
pub const MAX_NAME_CHARS: usize = 40;

/// Name of the official app. Instance names may not be equal to it (case-insensitively).
pub const OFFICIAL_APP_NAME: &str = "Claude";

/// Prefix of the bundle id of every instance created by Doppel; the slug is appended.
pub const BUNDLE_ID_PREFIX: &str = "com.anthropic.claudefordesktop.doppel.";

/// Slug used when a name has no ASCII letter or digit at all (for example a name made of emoji).
const FALLBACK_SLUG: &str = "instance";

/// Validates an instance name and returns it trimmed.
///
/// Rules: 1 to [`MAX_NAME_CHARS`] characters, no `/`, `\` or `:` (they are path separators on macOS or Windows),
/// no leading `.`, no control characters, and not "Claude" (case-insensitive). On Windows the name must also be a
/// valid file name there: none of `<>"|?*`, no final `.` (a final space is trimmed anywhere) and no reserved
/// device name (`CON`, `LPT1`, …, with or without an extension). Uniqueness across instances is enforced by the
/// [`Store`](crate::Store), not here.
pub fn validate_name(name: &str) -> Result<String, NameError> {
    validate_name_for(name, cfg!(windows))
}

/// [`validate_name`] with the rules of Windows on or off.
fn validate_name_for(name: &str, windows: bool) -> Result<String, NameError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    let len = name.chars().count();
    if len > MAX_NAME_CHARS {
        return Err(NameError::TooLong {
            len,
            max: MAX_NAME_CHARS,
        });
    }
    if let Some(c) = name.chars().find(|c| {
        matches!(c, '/' | ':' | '\\')
            || c.is_control()
            || (windows && matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
    }) {
        return Err(NameError::ForbiddenChar(c));
    }
    if name.starts_with('.') {
        return Err(NameError::LeadingDot);
    }
    if name.eq_ignore_ascii_case(OFFICIAL_APP_NAME) {
        return Err(NameError::Reserved);
    }
    if windows {
        if name.ends_with('.') {
            return Err(NameError::TrailingDot);
        }
        if is_windows_device_name(name) {
            return Err(NameError::DeviceName(name.to_owned()));
        }
    }
    Ok(name.to_owned())
}

/// Whether Windows takes `name` as the name of a file exactly as it is written.
pub(crate) fn is_plain_windows_file_name(name: &str) -> bool {
    !name.is_empty()
        && !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|c| matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || c < ' ')
        && !is_windows_device_name(name)
}

/// Whether Windows takes a file called `name` (with any extension) for a device.
fn is_windows_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    // A port number; the superscript digits count as the plain ones.
    let port = stem.strip_prefix("COM").or(stem.strip_prefix("LPT"));
    port.is_some_and(|port| {
        let mut chars = port.chars();
        matches!(chars.next(), Some('1'..='9' | '¹' | '²' | '³')) && chars.next().is_none()
    })
}

/// Turns a display name into a slug: lowercase ASCII letters and digits separated by single `-`.
///
/// Accents are stripped (`Café Ñandú` becomes `cafe-nandu`) and every other character is a
/// separator. A name with no usable character yields `"instance"`.
#[must_use]
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    let push = |slug: &mut String, pending_dash: &mut bool, ch: char| {
        if *pending_dash && !slug.is_empty() {
            slug.push('-');
        }
        *pending_dash = false;
        slug.push(ch);
    };
    for c in name.nfd().filter(|c| !is_combining_mark(*c)) {
        let expansion = match c {
            'ß' => "ss",
            'æ' | 'Æ' => "ae",
            'œ' | 'Œ' => "oe",
            'ø' | 'Ø' => "o",
            'đ' | 'Đ' | 'ð' | 'Ð' => "d",
            'ł' | 'Ł' => "l",
            'þ' | 'Þ' => "th",
            _ => "",
        };
        if !expansion.is_empty() {
            for ch in expansion.chars() {
                push(&mut slug, &mut pending_dash, ch);
            }
        } else if c.is_ascii_alphanumeric() {
            push(&mut slug, &mut pending_dash, c.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    if slug.is_empty() {
        FALLBACK_SLUG.to_owned()
    } else {
        slug
    }
}

/// Returns `base`, or `base-2`, `base-3`, … – the first one for which `is_taken` is false.
pub fn unique_slug(base: &str, mut is_taken: impl FnMut(&str) -> bool) -> String {
    if !is_taken(base) {
        return base.to_owned();
    }
    (2u32..)
        .map(|n| format!("{base}-{n}"))
        .find(|candidate| !is_taken(candidate))
        .expect("an unbounded counter always finds a free slug")
}

/// Whether `slug` only has lowercase ASCII letters, digits and single inner dashes.
#[must_use]
pub fn is_valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && !slug.starts_with('-')
        && !slug.ends_with('-')
        && !slug.contains("--")
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Like [`is_valid_slug`] but returns the slug or an [`Error::InvalidSlug`].
pub fn validate_slug(slug: &str) -> Result<&str> {
    if is_valid_slug(slug) {
        Ok(slug)
    } else {
        Err(Error::InvalidSlug(slug.to_owned()))
    }
}

/// Bundle id of a new instance: `com.anthropic.claudefordesktop.doppel.<slug>`.
#[must_use]
pub fn bundle_id_for(slug: &str) -> String {
    format!("{BUNDLE_ID_PREFIX}{slug}")
}

/// Data directory of a new instance: `<data_root>/Claude-<slug>`.
///
/// `data_root` is the per-user application data folder (`~/Library/Application Support` on macOS).
#[must_use]
pub fn data_dir_for(data_root: &Path, slug: &str) -> PathBuf {
    DataLayout::new(data_root).data_dir(slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_handles_accents_spaces_and_symbols() {
        assert_eq!(slugify("Personal"), "personal");
        assert_eq!(slugify("Trabalho & Café"), "trabalho-cafe");
        assert_eq!(slugify("Café Ñandú"), "cafe-nandu");
        assert_eq!(slugify("  Ação   Rápida!! "), "acao-rapida");
        assert_eq!(slugify("Straße Ølbæk Łódź"), "strasse-olbaek-lodz");
        assert_eq!(slugify("Work_2024 (beta)"), "work-2024-beta");
        assert_eq!(slugify("a--b"), "a-b");
        assert_eq!(slugify("---x---"), "x");
    }

    #[test]
    fn slugify_falls_back_when_nothing_is_usable() {
        assert_eq!(slugify("🚀🚀"), "instance");
        assert_eq!(slugify("日本語"), "instance");
        assert_eq!(slugify(""), "instance");
    }

    #[test]
    fn slugify_output_is_always_a_valid_slug() {
        for name in ["Café", "🚀", "A b C", "x/y:z", "Ünï cödé 1"] {
            assert!(is_valid_slug(&slugify(name)), "{name}");
        }
    }

    #[test]
    fn unique_slug_appends_a_counter_on_collision() {
        let taken = ["personal", "personal-2"];
        assert_eq!(unique_slug("work", |s| taken.contains(&s)), "work");
        assert_eq!(
            unique_slug("personal", |s| taken.contains(&s)),
            "personal-3"
        );
        assert_eq!(unique_slug("personal", |s| s == "personal"), "personal-2");
    }

    #[test]
    fn slug_validation() {
        assert!(is_valid_slug("personal"));
        assert!(is_valid_slug("a-1-b"));
        for bad in ["", "-a", "a-", "a--b", "A", "a b", "é", "a_b", "a/b"] {
            assert!(!is_valid_slug(bad), "{bad:?}");
            assert!(matches!(validate_slug(bad), Err(Error::InvalidSlug(_))));
        }
        assert_eq!(validate_slug("ok").unwrap(), "ok");
    }

    #[test]
    fn derived_identifiers() {
        assert_eq!(
            bundle_id_for("work"),
            "com.anthropic.claudefordesktop.doppel.work"
        );
        assert_eq!(
            data_dir_for(Path::new("/data"), "work"),
            Path::new("/data").join("Claude-work")
        );
    }

    #[test]
    fn name_must_not_be_empty() {
        assert_eq!(validate_name(""), Err(NameError::Empty));
        assert_eq!(validate_name("   "), Err(NameError::Empty));
    }

    #[test]
    fn name_length_is_counted_in_characters() {
        assert_eq!(validate_name(&"a".repeat(40)).unwrap(), "a".repeat(40));
        assert_eq!(
            validate_name(&"a".repeat(41)),
            Err(NameError::TooLong { len: 41, max: 40 })
        );
        // 40 two-byte characters are still fine.
        assert!(validate_name(&"é".repeat(40)).is_ok());
    }

    #[test]
    fn name_rejects_separators_and_control_characters() {
        assert_eq!(validate_name("a/b"), Err(NameError::ForbiddenChar('/')));
        assert_eq!(validate_name("a:b"), Err(NameError::ForbiddenChar(':')));
        assert_eq!(validate_name("a\\b"), Err(NameError::ForbiddenChar('\\')));
        assert_eq!(validate_name("a\nb"), Err(NameError::ForbiddenChar('\n')));
    }

    #[test]
    fn name_must_not_start_with_a_dot() {
        assert_eq!(validate_name(".hidden"), Err(NameError::LeadingDot));
        assert_eq!(validate_name("  .hidden"), Err(NameError::LeadingDot));
        assert!(validate_name("not.hidden").is_ok());
    }

    #[test]
    fn name_must_not_be_the_official_app_name() {
        for name in ["Claude", "claude", "CLAUDE", "  Claude  "] {
            assert_eq!(validate_name(name), Err(NameError::Reserved), "{name:?}");
        }
        assert!(validate_name("Claude Work").is_ok());
    }

    #[test]
    fn windows_refuses_names_that_are_not_file_names_there() {
        for c in ['<', '>', '"', '|', '?', '*'] {
            let name = format!("a{c}b");
            assert_eq!(
                validate_name_for(&name, true),
                Err(NameError::ForbiddenChar(c))
            );
            assert_eq!(validate_name_for(&name, false).unwrap(), name);
        }
        for name in ["Work.", "Work. ", "a.b.."] {
            assert_eq!(
                validate_name_for(name, true),
                Err(NameError::TrailingDot),
                "{name:?}"
            );
            assert!(validate_name_for(name, false).is_ok(), "{name:?}");
        }
        let devices = "CON,con,Prn,AUX,nul,COM1,com9,LPT1,lpt³,CONIN$,nul.txt,Con .x,aux.a.b";
        for name in devices.split(',') {
            assert_eq!(
                validate_name_for(name, true),
                Err(NameError::DeviceName(name.to_owned()))
            );
            assert!(validate_name_for(name, false).is_ok(), "{name:?}");
        }
        let fine = "Console,COM,COM0,COM10,LPT,My CON,Work 2.0,a.con,Café";
        for name in fine.split(',') {
            assert_eq!(validate_name_for(name, true).unwrap(), name);
        }
        assert_eq!(validate_name_for("  Work  ", true).unwrap(), "Work");
    }

    #[test]
    fn validate_name_uses_the_rules_of_the_running_system() {
        assert_eq!(validate_name("what?").is_err(), cfg!(windows));
        assert_eq!(validate_name("NUL").is_err(), cfg!(windows));
    }

    #[test]
    fn name_is_trimmed() {
        assert_eq!(validate_name("  Work  ").unwrap(), "Work");
    }
}
