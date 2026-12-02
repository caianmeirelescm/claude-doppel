//! Code signing: identities, entitlements and the validated signing sequence.
//!
//! The sequence (see `docs/spikes/cowork.md`, "Recommended signing recipe"):
//!
//! 1. `codesign --force --deep` the whole bundle with no entitlements;
//! 2. re-sign every Electron helper app with its own entitlements;
//! 3. sign `Claude-bin` with the bundle id as identifier and the entitlements of the original, minus the keys
//!    that are bound to Anthropic's team (AMFI kills a process that carries them without a matching profile);
//! 4. sign the launcher and then the bundle, without `--deep`.
//!
//! The hardened runtime stays off.

use std::fs;
use std::path::{Path, PathBuf};

use doppel_core::{Error, LocalSigningStatus, Result, SigningChoice, SigningIdentity};
use plist::{Dictionary, Value};

use super::bundle::{self, MAIN_BINARY, REAL_BINARY};
use super::cmd::{self, CODESIGN, LONG, SECURITY, SHORT};
use super::local_cert;

/// Name of the self-signed certificate that Doppel creates for itself.
pub const DOPPEL_LOCAL_NAME: &str = "Doppel Local Signing";

/// Entitlements tied to Anthropic's team: they need a provisioning profile that names the signing team.
const RESTRICTED: [&str; 3] = [
    "com.apple.application-identifier",
    "com.apple.developer.team-identifier",
    "keychain-access-groups",
];
/// Everything else that is allowed to survive starts with this prefix.
const ALLOWED_PREFIX: &str = "com.apple.security.";

/// Entitlements to use when the original cannot be read, matching the validated recipe.
const MAIN_FALLBACK: [&str; 10] = [
    "com.apple.security.automation.apple-events",
    "com.apple.security.cs.allow-jit",
    "com.apple.security.device.audio-input",
    "com.apple.security.device.bluetooth",
    "com.apple.security.device.camera",
    "com.apple.security.device.print",
    "com.apple.security.device.usb",
    "com.apple.security.personal-information.location",
    "com.apple.security.personal-information.photos-library",
    "com.apple.security.virtualization",
];
const RENDERER_FALLBACK: [&str; 1] = ["com.apple.security.cs.allow-jit"];
const PLUGIN_FALLBACK: [&str; 3] = [
    "com.apple.security.cs.allow-jit",
    "com.apple.security.cs.allow-unsigned-executable-memory",
    "com.apple.security.cs.disable-library-validation",
];

/// A signing identity ready to be passed to `codesign --sign`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedIdentity {
    /// The `--sign` argument: a name, a SHA-1 or `-`.
    pub arg: String,
    /// Whether it is the ad-hoc identity.
    pub ad_hoc: bool,
    /// Keychain to look the identity up in (`codesign --keychain`); `None` uses the search list. Only tests
    /// with a temporary keychain set it.
    pub keychain: Option<PathBuf>,
}

/// Turns the user's choice into a `--sign` argument.
///
/// `DoppelLocal` must already exist and be trusted (creating it is [`local_cert::create_local_identity`], a
/// separate, user-initiated step) and is resolved to its SHA-1, so two certificates with the same name cannot
/// make `codesign` ambiguous. A missing one is [`Error::SigningIdentityMissing`], an untrusted one
/// [`Error::SigningIdentityUntrusted`].
pub fn resolve_identity(
    choice: &SigningChoice,
    keychain: Option<&Path>,
) -> Result<ResolvedIdentity> {
    let keychain_owned = keychain.map(Path::to_path_buf);
    match choice {
        SigningChoice::AdHoc => Ok(ResolvedIdentity {
            arg: "-".to_owned(),
            ad_hoc: true,
            keychain: None,
        }),
        SigningChoice::Identity(name) => Ok(ResolvedIdentity {
            arg: name.clone(),
            ad_hoc: false,
            keychain: keychain_owned,
        }),
        SigningChoice::DoppelLocal => {
            let status = local_cert::local_identity_status(keychain)?;
            match status {
                LocalSigningStatus::Present { sha1, .. } => Ok(ResolvedIdentity {
                    arg: sha1,
                    ad_hoc: false,
                    keychain: keychain_owned,
                }),
                LocalSigningStatus::Expiring {
                    sha1, days_left, ..
                } if days_left > 0 => Ok(ResolvedIdentity {
                    arg: sha1,
                    ad_hoc: false,
                    keychain: keychain_owned,
                }),
                LocalSigningStatus::Expiring { .. } => Err(Error::Platform(format!(
                    "the {DOPPEL_LOCAL_NAME} certificate has expired; run `doppel signing setup --renew` to create a new one (privacy permissions will have to be granted again)"
                ))),
                LocalSigningStatus::Untrusted { .. } => Err(Error::SigningIdentityUntrusted(
                    DOPPEL_LOCAL_NAME.to_owned(),
                )),
                LocalSigningStatus::Missing => {
                    Err(Error::SigningIdentityMissing(DOPPEL_LOCAL_NAME.to_owned()))
                }
            }
        }
    }
}

/// Lists the valid code-signing identities of `keychain`, or of the keychain search list when `None`.
pub fn list_identities_in(keychain: Option<&Path>) -> Result<Vec<SigningIdentity>> {
    let mut args: Vec<&std::ffi::OsStr> = vec![
        "find-identity".as_ref(),
        "-v".as_ref(),
        "-p".as_ref(),
        "codesigning".as_ref(),
    ];
    if let Some(keychain) = keychain {
        args.push(keychain.as_os_str());
    }
    let out = cmd::run_ok("listing code-signing identities", SECURITY, args, SHORT)?;
    Ok(parse_identities(&out.stdout_text()))
}

/// Lists the valid code-signing identities of the keychain search list.
pub fn list_identities() -> Result<Vec<SigningIdentity>> {
    list_identities_in(None)
}

/// Parses the output of `security find-identity -v -p codesigning`.
///
/// Identity lines look like `  1) <40 hex digits> "Common Name"`; summary lines and anything else are ignored.
pub fn parse_identities(output: &str) -> Vec<SigningIdentity> {
    let mut identities = Vec::new();
    for line in output.lines() {
        let Some((index, rest)) = line.trim().split_once(')') else {
            continue;
        };
        if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let rest = rest.trim_start();
        let Some((sha1, quoted)) = rest.split_once(char::is_whitespace) else {
            continue;
        };
        if sha1.len() != 40 || !sha1.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let quoted = quoted.trim();
        let (Some(open), Some(close)) = (quoted.find('"'), quoted.rfind('"')) else {
            continue;
        };
        if close <= open + 1 {
            continue;
        }
        identities.push(SigningIdentity {
            name: quoted[open + 1..close].to_owned(),
            sha1: sha1.to_ascii_uppercase(),
        });
    }
    identities
}

/// Keeps the entitlements that a locally signed app may carry: `com.apple.security.*` keys, minus the three
/// bound to Anthropic's team. Anything else (`com.apple.developer.*`, `keychain-access-groups`, ...) needs a
/// provisioning profile and would get the app killed at launch.
pub fn filter_entitlements(original: &Dictionary) -> Dictionary {
    original
        .iter()
        .filter(|(key, _)| key.starts_with(ALLOWED_PREFIX) && !RESTRICTED.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// Reads the entitlements embedded in the signature of `binary`; an unsigned or entitlement-free binary yields an
/// empty dictionary.
pub fn read_entitlements(binary: &Path) -> Result<Dictionary> {
    let out = cmd::run(
        CODESIGN,
        [
            "-d".as_ref(),
            "--entitlements".as_ref(),
            "-".as_ref(),
            "--xml".as_ref(),
            binary.as_os_str(),
        ],
        SHORT,
    )?;
    if !out.status.success() {
        return Err(Error::Platform(format!(
            "cannot read the entitlements of {}: {}",
            binary.display(),
            out.stderr_text().trim()
        )));
    }
    Ok(parse_entitlements(&out.stdout).unwrap_or_default())
}

/// Parses the XML plist that `codesign -d --entitlements - --xml` prints. Older versions put a blob header in
/// front of the XML, so parsing starts at the first `<?xml`.
pub fn parse_entitlements(stdout: &[u8]) -> Option<Dictionary> {
    let start = stdout.windows(5).position(|w| w == b"<?xml")?;
    Value::from_reader_xml(&stdout[start..])
        .ok()?
        .into_dictionary()
}

/// One bundle to re-sign with its own entitlements.
#[derive(Debug, Clone, PartialEq)]
pub struct HelperPlan {
    /// Path of the helper below the app, e.g. `Contents/Frameworks/Claude Helper.app`.
    pub relative_path: PathBuf,
    /// Entitlements to embed.
    pub entitlements: Dictionary,
}

/// Everything derived from the base app before anything is copied.
#[derive(Debug, Clone, PartialEq)]
pub struct EntitlementPlan {
    /// Entitlements of `Claude-bin`.
    pub main: Dictionary,
    /// Electron helper apps and their entitlements.
    pub helpers: Vec<HelperPlan>,
}

/// Reads the entitlements of the base app's main binary and helpers and filters them.
///
/// Deriving them (instead of hard-coding the list) carries new entitlements that Anthropic adds, unless they are
/// restricted. When the original cannot be read, the validated fallback sets are used.
pub fn plan_entitlements(base: &Path) -> Result<EntitlementPlan> {
    let main = filter_or(
        read_entitlements(&bundle::macos_binary(base, MAIN_BINARY)),
        &MAIN_FALLBACK,
    );

    let frameworks = base.join("Contents").join("Frameworks");
    let mut helpers = Vec::new();
    let entries = fs::read_dir(&frameworks).map_err(|e| Error::io(&frameworks, e))?;
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with("Claude Helper") && name.ends_with(".app"))
        .collect();
    names.sort();
    for name in names {
        let stem = name.trim_end_matches(".app");
        let binary = frameworks
            .join(&name)
            .join("Contents")
            .join("MacOS")
            .join(stem);
        let fallback: &[&str] = if name == "Claude Helper.app" {
            &MAIN_FALLBACK
        } else if name.contains("(Plugin)") {
            &PLUGIN_FALLBACK
        } else {
            &RENDERER_FALLBACK
        };
        helpers.push(HelperPlan {
            relative_path: PathBuf::from("Contents/Frameworks").join(&name),
            entitlements: filter_or(read_entitlements(&binary), fallback),
        });
    }
    Ok(EntitlementPlan { main, helpers })
}

/// The filtered entitlements, or the fallback keys (all `true`) when reading failed or left nothing.
fn filter_or(read: Result<Dictionary>, fallback: &[&str]) -> Dictionary {
    match read.map(|original| filter_entitlements(&original)) {
        Ok(filtered) if !filtered.is_empty() => filtered,
        _ => fallback
            .iter()
            .map(|key| ((*key).to_owned(), Value::Boolean(true)))
            .collect(),
    }
}

/// Signs `app` (already copied, wrapped and edited) with the recipe above.
pub fn sign_app(
    app: &Path,
    bundle_id: &str,
    identity: &ResolvedIdentity,
    plan: &EntitlementPlan,
    work_dir: &Path,
) -> Result<()> {
    let sign = |what: &str, extra: &[&std::ffi::OsStr], target: &Path| -> Result<()> {
        let mut args: Vec<&std::ffi::OsStr> = vec!["--force".as_ref()];
        args.extend_from_slice(extra);
        if let Some(keychain) = &identity.keychain {
            args.push("--keychain".as_ref());
            args.push(keychain.as_os_str());
        }
        args.push("--sign".as_ref());
        args.push(identity.arg.as_ref());
        args.push(target.as_os_str());
        cmd::run_ok(what, CODESIGN, args, LONG).map(|_| ())
    };

    // 1. Everything, with no entitlements (this also strips the originals from nested code).
    sign("signing the bundle (deep)", &["--deep".as_ref()], app)?;

    // 2. Helpers, inside out, each with its own entitlements.
    for (index, helper) in plan.helpers.iter().enumerate() {
        let path = app.join(&helper.relative_path);
        if !path.exists() {
            continue;
        }
        let plist = write_entitlements(work_dir, &format!("helper-{index}"), &helper.entitlements)?;
        sign(
            "signing a helper app",
            &["--entitlements".as_ref(), plist.as_os_str()],
            &path,
        )?;
    }

    // 3. The real binary: same identifier as the bundle (so the designated requirement matches) and the
    //    entitlements of the original.
    let main_plist = write_entitlements(work_dir, "main", &plan.main)?;
    sign(
        "signing Claude-bin",
        &[
            "-i".as_ref(),
            bundle_id.as_ref(),
            "--entitlements".as_ref(),
            main_plist.as_os_str(),
        ],
        &bundle::macos_binary(app, REAL_BINARY),
    )?;

    // 4. The launcher, then the bundle itself (no --deep, so the nested signatures stay as they are).
    sign(
        "signing the launcher",
        &["-i".as_ref(), bundle_id.as_ref()],
        &bundle::macos_binary(app, MAIN_BINARY),
    )?;
    sign("signing the bundle", &[], app)
}

/// Writes an entitlements plist to `dir` and returns its path.
fn write_entitlements(dir: &Path, name: &str, entitlements: &Dictionary) -> Result<PathBuf> {
    let path = dir.join(format!("{name}.plist"));
    Value::Dictionary(entitlements.clone())
        .to_file_xml(&path)
        .map_err(|e| Error::Platform(format!("cannot write {}: {e}", path.display())))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `codesign -d --entitlements - --xml` prints for the official main binary (13 keys).
    const ORIGINAL: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>com.apple.application-identifier</key><string>TEAM.com.example.app</string>
<key>com.apple.developer.team-identifier</key><string>TEAM</string>
<key>keychain-access-groups</key><array><string>TEAM.com.example.app</string></array>
<key>com.apple.security.automation.apple-events</key><true/>
<key>com.apple.security.cs.allow-jit</key><true/>
<key>com.apple.security.device.audio-input</key><true/>
<key>com.apple.security.device.bluetooth</key><true/>
<key>com.apple.security.device.camera</key><true/>
<key>com.apple.security.device.print</key><true/>
<key>com.apple.security.device.usb</key><true/>
<key>com.apple.security.personal-information.location</key><true/>
<key>com.apple.security.personal-information.photos-library</key><true/>
<key>com.apple.security.virtualization</key><true/>
<key>com.apple.developer.associated-domains</key><array><string>applinks:example.com</string></array>
<key>com.apple.security.some-future-capability</key><true/>
</dict></plist>"#;

    #[test]
    fn filtering_drops_exactly_the_team_bound_keys() {
        let original = parse_entitlements(ORIGINAL.as_bytes()).unwrap();
        assert_eq!(original.len(), 15);
        let filtered = filter_entitlements(&original);
        let keys: Vec<&str> = filtered.keys().map(String::as_str).collect();
        assert_eq!(keys.len(), 11, "{keys:?}");
        for dropped in [
            "com.apple.application-identifier",
            "com.apple.developer.team-identifier",
            "keychain-access-groups",
            "com.apple.developer.associated-domains",
        ] {
            assert!(!keys.contains(&dropped), "{dropped} must be dropped");
        }
        // The Cowork entitlement and a not-yet-known one are carried over, with their values.
        assert!(keys.contains(&"com.apple.security.virtualization"));
        assert!(keys.contains(&"com.apple.security.some-future-capability"));
        assert_eq!(
            filtered.get("com.apple.security.cs.allow-jit"),
            Some(&Value::Boolean(true))
        );
    }

    #[test]
    fn the_validated_main_set_is_what_the_filter_yields_for_the_official_app() {
        let original = parse_entitlements(ORIGINAL.as_bytes()).unwrap();
        let filtered = filter_entitlements(&original);
        for key in MAIN_FALLBACK {
            assert!(filtered.contains_key(key), "{key}");
        }
    }

    #[test]
    fn parsing_skips_a_header_before_the_xml_and_tolerates_garbage() {
        let mut bytes = b"Executable=/x/Claude\n".to_vec();
        bytes.extend_from_slice(ORIGINAL.as_bytes());
        assert!(parse_entitlements(&bytes).is_some());
        assert!(parse_entitlements(b"").is_none());
        assert!(parse_entitlements(b"not a plist").is_none());
        assert!(parse_entitlements(b"<?xml version=\"1.0\"?><plist><array/></plist>").is_none());
    }

    #[test]
    fn unreadable_entitlements_fall_back_to_the_validated_set() {
        let dict = filter_or(Err(Error::Platform("boom".into())), &RENDERER_FALLBACK);
        assert_eq!(dict.len(), 1);
        assert_eq!(
            dict.get("com.apple.security.cs.allow-jit"),
            Some(&Value::Boolean(true))
        );
        // An empty original (no entitlements at all) also falls back.
        let dict = filter_or(Ok(Dictionary::new()), &PLUGIN_FALLBACK);
        assert_eq!(dict.len(), 3);
        // A readable original wins over the fallback.
        let mut original = Dictionary::new();
        original.insert(
            "com.apple.security.cs.allow-jit".into(),
            Value::Boolean(true),
        );
        original.insert("keychain-access-groups".into(), Value::Array(vec![]));
        assert_eq!(filter_or(Ok(original), &PLUGIN_FALLBACK).len(), 1);
    }

    const FIND_IDENTITY: &str = r#"  1) 0123456789ABCDEF0123456789ABCDEF01234567 "Apple Development: Jane Roe (ABCDE12345)"
  2) 89abcdef0123456789abcdef0123456789abcdef "Doppel Local Signing"
  3) FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF "Developer ID Application: Example (Inc.) (ZZZZZ99999)"
     3 valid identities found
"#;

    #[test]
    fn find_identity_output_is_parsed() {
        let identities = parse_identities(FIND_IDENTITY);
        assert_eq!(identities.len(), 3);
        assert_eq!(
            identities[0],
            SigningIdentity {
                name: "Apple Development: Jane Roe (ABCDE12345)".into(),
                sha1: "0123456789ABCDEF0123456789ABCDEF01234567".into(),
            }
        );
        // SHA-1s are normalized to uppercase.
        assert_eq!(
            identities[1].sha1,
            "89ABCDEF0123456789ABCDEF0123456789ABCDEF"
        );
        assert_eq!(identities[1].name, DOPPEL_LOCAL_NAME);
        // Parentheses inside the name are kept.
        assert_eq!(
            identities[2].name,
            "Developer ID Application: Example (Inc.) (ZZZZZ99999)"
        );
    }

    #[test]
    fn find_identity_noise_is_ignored() {
        assert!(parse_identities("").is_empty());
        assert!(parse_identities("     0 valid identities found\n").is_empty());
        assert!(parse_identities("  1) NOTHEX \"x\"\n").is_empty());
        assert!(
            parse_identities("  x) 0123456789ABCDEF0123456789ABCDEF01234567 \"x\"\n").is_empty()
        );
        assert!(
            parse_identities("  1) 0123456789ABCDEF0123456789ABCDEF01234567 \"\"\n").is_empty()
        );
        // Revoked/expired lines carry a trailing note (not printed with -v, but be tolerant).
        let line =
            "  1) 0123456789ABCDEF0123456789ABCDEF01234567 \"Old\" (CSSMERR_TP_CERT_EXPIRED)\n";
        assert_eq!(parse_identities(line)[0].name, "Old");
    }

    #[test]
    fn ad_hoc_and_explicit_identities_resolve_without_the_keychain() {
        let ad_hoc = resolve_identity(&SigningChoice::AdHoc, None).unwrap();
        assert_eq!(ad_hoc.arg, "-");
        assert!(ad_hoc.ad_hoc);
        let named = resolve_identity(&SigningChoice::Identity("<identity>".into()), None).unwrap();
        assert_eq!(named.arg, "<identity>");
        assert!(!named.ad_hoc);
    }
}
