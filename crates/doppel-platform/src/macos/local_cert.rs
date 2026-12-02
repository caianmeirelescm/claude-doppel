//! "Doppel Local Signing": a self-signed code-signing certificate generated on the user's own Mac.
//!
//! Why it exists: macOS stores a *code requirement* for every privacy permission (TCC). A build signed with a
//! stable certificate has a designated requirement that names the certificate's leaf hash
//! (`identifier "<bundle id>" and certificate leaf = H"<sha1>"`), so the permissions survive a rebuild. An
//! ad-hoc signature does not have that property. The certificate is therefore created once, on the user's
//! explicit request, lives for 20 years and is reused for every instance and every rebuild. It is never
//! regenerated silently: [`create_local_identity`] refuses to replace a usable certificate, and replacing an
//! expiring one needs `renew`.
//!
//! The recipe (evidence in `docs/signing.md`):
//!
//! 1. generate an ECDSA P-256 key and a self-signed certificate in memory (`rcgen` on `ring`), with
//!    `basicConstraints CA:FALSE`, `keyUsage digitalSignature` and `extendedKeyUsage codeSigning`;
//! 2. wrap both in a PKCS#12 protected by a random one-time password that only lives in this process;
//! 3. write the PKCS#12 to a private (0700) temporary folder, run
//!    `security import <file> -k <keychain> -P <password> -x -T /usr/bin/codesign` and delete the folder (the
//!    key is imported as non-extractable, and `-T` lets `codesign` use it without a prompt);
//! 4. `security add-trusted-cert -r trustRoot -p codeSign -k <keychain> <certificate>` adds the user-domain
//!    trust for code signing (macOS asks for the password), which is what makes `find-identity -v` list it;
//! 5. check with `security find-identity` that the identity is now valid.
//!
//! No key material is ever written anywhere else, and nothing here reads or exports existing keychain items
//! (the only thing read back from the keychain is the *public* certificate with the name "Doppel Local
//! Signing", to find its expiry date and, when repairing, to hand it to `add-trusted-cert`).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use doppel_core::{Error, LocalSigningAction, LocalSigningOutcome, LocalSigningStatus, Result};
use rcgen::{CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose};
use sha1::{Digest, Sha1};
use time::{Date, Duration as TimeDuration, Month, OffsetDateTime};

use super::cmd::{self, LONG, OPENSSL, SECURITY, SHORT};
use super::sign::DOPPEL_LOCAL_NAME;

/// How long the certificate is valid. It has to outlive every instance built with it.
pub const VALIDITY_YEARS: i64 = 20;
/// A certificate with fewer days left than this is reported as [`LocalSigningStatus::Expiring`].
pub const EXPIRY_WARNING_DAYS: i64 = 90;
/// What `codesign` is allowed to do with the key without asking.
const CODESIGN: &str = "/usr/bin/codesign";
/// Timeout of the trust step: it waits for the user to type the password in the macOS dialog.
const TRUST_TIMEOUT: std::time::Duration = LONG;

/// Where and how to create or inspect the certificate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalCertOptions {
    /// Keychain that holds (or will hold) the identity. `None` is the login keychain, and the status is then
    /// read from the whole search list. Tests pass a temporary keychain.
    pub keychain: Option<PathBuf>,
    /// Add the user-domain trust for code signing. Turning it off is for tests that must not touch the real
    /// trust settings; the identity then stays [`LocalSigningStatus::Untrusted`].
    pub trust: bool,
    /// Replace an expiring or expired certificate with a new one.
    pub renew: bool,
}

impl Default for LocalCertOptions {
    fn default() -> Self {
        Self {
            keychain: None,
            trust: true,
            renew: false,
        }
    }
}

/// Everything produced by [`generate_pkcs12`].
pub struct GeneratedIdentity {
    /// The PKCS#12 contents (key and certificate), protected by [`GeneratedIdentity::password`].
    pub pkcs12: Vec<u8>,
    /// Random one-time password of the PKCS#12. Only ever held in memory.
    pub password: String,
    /// DER of the (public) certificate.
    pub certificate_der: Vec<u8>,
    /// SHA-1 of the certificate (uppercase hex): what `codesign` and the designated requirement use.
    pub sha1: String,
}

impl std::fmt::Debug for GeneratedIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GeneratedIdentity")
            .field("sha1", &self.sha1)
            .field("pkcs12", &"[elided]")
            .field("password", &"[elided]")
            .finish()
    }
}

/// Parameters of the certificate: common name "Doppel Local Signing", code signing only, not a CA, valid from
/// a day ago for [`VALIDITY_YEARS`] years.
#[must_use]
pub fn certificate_params(now: OffsetDateTime) -> CertificateParams {
    let mut params = CertificateParams::default();
    params.distinguished_name = rcgen::DistinguishedName::new();
    params
        .distinguished_name
        .push(DnType::CommonName, DOPPEL_LOCAL_NAME);
    params.is_ca = IsCa::ExplicitNoCa;
    params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::CodeSigning];
    // A day of slack for clocks that run a little behind.
    params.not_before = now - TimeDuration::days(1);
    params.not_after = now + TimeDuration::days(365 * VALIDITY_YEARS + VALIDITY_YEARS / 4);
    params
}

/// Generates a key and a self-signed certificate and packs them into a PKCS#12.
pub fn generate_pkcs12() -> Result<GeneratedIdentity> {
    let key =
        KeyPair::generate().map_err(|e| Error::Platform(format!("cannot generate a key: {e}")))?;
    let cert = certificate_params(OffsetDateTime::now_utc())
        .self_signed(&key)
        .map_err(|e| Error::Platform(format!("cannot create the certificate: {e}")))?;
    let certificate_der = cert.der().to_vec();
    let password = random_hex(16)?;
    let pfx = p12::PFX::new(
        &certificate_der,
        &key.serialize_der(),
        None,
        &password,
        DOPPEL_LOCAL_NAME,
    )
    .ok_or_else(|| Error::Platform("cannot build the PKCS#12 file".to_owned()))?;
    Ok(GeneratedIdentity {
        pkcs12: pfx.to_der(),
        password,
        sha1: sha1_hex(&certificate_der),
        certificate_der,
    })
}

/// SHA-1 of `data` as uppercase hex.
#[must_use]
pub fn sha1_hex(data: &[u8]) -> String {
    Sha1::digest(data)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect()
}

/// `bytes` random bytes from the system generator, as hex.
fn random_hex(bytes: usize) -> Result<String> {
    let mut buf = vec![0u8; bytes];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .map_err(|e| Error::Platform(format!("cannot read random bytes: {e}")))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}

// -- Reading the state --------------------------------------------------------------------------------------

/// One identity line of `security find-identity -p codesigning` (without `-v`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityEntry {
    /// SHA-1, uppercase.
    pub sha1: String,
    /// Common name.
    pub name: String,
    /// The reason macOS gives for not accepting it (`CSSMERR_TP_NOT_TRUSTED`, ...); `None` when valid.
    pub problem: Option<String>,
}

/// Parses `security find-identity -p codesigning`, which lists every identity under "Matching identities"
/// (with the reason in parentheses for those that are not valid) and then repeats the valid ones. Only the
/// first part is read, so nothing is counted twice.
#[must_use]
pub fn parse_identity_entries(output: &str) -> Vec<IdentityEntry> {
    let mut entries = Vec::new();
    for line in output.lines() {
        if line.trim().starts_with("Valid identities only") {
            break;
        }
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
        let tail = quoted[close + 1..].trim();
        let problem = tail
            .strip_prefix('(')
            .and_then(|t| t.strip_suffix(')'))
            .map(str::to_owned)
            .filter(|t| !t.is_empty());
        entries.push(IdentityEntry {
            sha1: sha1.to_ascii_uppercase(),
            name: quoted[open + 1..close].to_owned(),
            problem,
        });
    }
    entries
}

/// Reads the state of the certificate. Read-only.
///
/// With `keychain` set only that keychain is looked at; otherwise the whole search list is.
pub fn local_identity_status(keychain: Option<&Path>) -> Result<LocalSigningStatus> {
    let mut args: Vec<&std::ffi::OsStr> = vec![
        "find-identity".as_ref(),
        "-p".as_ref(),
        "codesigning".as_ref(),
    ];
    if let Some(keychain) = keychain {
        args.push(keychain.as_os_str());
    }
    let out = cmd::run_ok("listing code-signing identities", SECURITY, args, SHORT)?;
    let entries = parse_identity_entries(&out.stdout_text());
    classify(&entries, |sha1| certificate_expiry(sha1, keychain), today())
}

/// Turns the identity lines into a status. `expiry` reads the expiry date (`YYYY-MM-DD`) of a certificate.
fn classify(
    entries: &[IdentityEntry],
    expiry: impl Fn(&str) -> Option<String>,
    today: Date,
) -> Result<LocalSigningStatus> {
    let ours: Vec<&IdentityEntry> = entries
        .iter()
        .filter(|entry| entry.name == DOPPEL_LOCAL_NAME)
        .collect();
    // A valid one wins over any leftover, and an untrusted one over an expired one.
    if let Some(valid) = ours.iter().find(|entry| entry.problem.is_none()) {
        let expires = expiry(&valid.sha1);
        return Ok(match days_left(expires.as_deref(), today) {
            Some(days) if days < EXPIRY_WARNING_DAYS => LocalSigningStatus::Expiring {
                sha1: valid.sha1.clone(),
                expires,
                days_left: days,
            },
            _ => LocalSigningStatus::Present {
                sha1: valid.sha1.clone(),
                expires,
            },
        });
    }
    let is_expired = |entry: &&IdentityEntry| {
        entry
            .problem
            .as_deref()
            .is_some_and(|p| p.contains("EXPIRED"))
    };
    if let Some(entry) = ours.iter().find(|entry| !is_expired(entry)) {
        return Ok(LocalSigningStatus::Untrusted {
            sha1: entry.sha1.clone(),
        });
    }
    if let Some(entry) = ours.first() {
        let expires = expiry(&entry.sha1);
        return Ok(LocalSigningStatus::Expiring {
            sha1: entry.sha1.clone(),
            days_left: days_left(expires.as_deref(), today).unwrap_or(0).min(0),
            expires,
        });
    }
    Ok(LocalSigningStatus::Missing)
}

fn today() -> Date {
    OffsetDateTime::now_utc().date()
}

/// Days from `today` to `expires` (`YYYY-MM-DD`).
fn days_left(expires: Option<&str>, today: Date) -> Option<i64> {
    let mut parts = expires?.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day: u8 = parts.next()?.parse().ok()?;
    let date = Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()?;
    Some((date - today).whole_days())
}

/// Parses the `notAfter=Dec  2 03:58:28 2046 GMT` line that `openssl x509 -enddate` prints into `YYYY-MM-DD`.
#[must_use]
pub fn parse_not_after(line: &str) -> Option<String> {
    let value = line.trim().strip_prefix("notAfter=")?;
    let mut words = value.split_whitespace();
    let month = match words.next()? {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let day: u8 = words.next()?.parse().ok()?;
    let _time = words.next()?;
    let year: i32 = words.next()?.parse().ok()?;
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

/// Splits the output of `security find-certificate -a -Z -p` into `(sha1, pem)` pairs.
#[must_use]
pub fn parse_certificates(output: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut sha1 = None;
    let mut pem = String::new();
    let mut inside = false;
    for line in output.lines() {
        if let Some(hash) = line.strip_prefix("SHA-1 hash:") {
            sha1 = Some(hash.trim().to_ascii_uppercase());
        } else if line.starts_with("-----BEGIN CERTIFICATE-----") {
            inside = true;
            pem.clear();
            pem.push_str(line);
            pem.push('\n');
        } else if inside {
            pem.push_str(line);
            pem.push('\n');
            if line.starts_with("-----END CERTIFICATE-----") {
                inside = false;
                if let Some(hash) = sha1.take() {
                    found.push((hash, std::mem::take(&mut pem)));
                }
            }
        }
    }
    found
}

/// The public certificates called "Doppel Local Signing" in the keychain (or the search list).
fn named_certificates(keychain: Option<&Path>) -> Result<Vec<(String, String)>> {
    let mut args: Vec<&std::ffi::OsStr> = vec![
        "find-certificate".as_ref(),
        "-a".as_ref(),
        "-Z".as_ref(),
        "-p".as_ref(),
        "-c".as_ref(),
        DOPPEL_LOCAL_NAME.as_ref(),
    ];
    if let Some(keychain) = keychain {
        args.push(keychain.as_os_str());
    }
    let out = cmd::run("/usr/bin/security", args, SHORT)?;
    // A non-zero exit just means "not found".
    Ok(parse_certificates(&out.stdout_text()))
}

/// Expiry date (`YYYY-MM-DD`) of the public certificate with this SHA-1, when it can be read.
pub fn certificate_expiry(sha1: &str, keychain: Option<&Path>) -> Option<String> {
    let (_, pem) = named_certificates(keychain)
        .ok()?
        .into_iter()
        .find(|(hash, _)| hash.eq_ignore_ascii_case(sha1))?;
    let out = cmd::run_with_input(
        OPENSSL,
        ["x509", "-noout", "-enddate"],
        Some(pem.as_bytes()),
        SHORT,
    )
    .ok()?;
    out.status
        .success()
        .then(|| parse_not_after(&out.stdout_text()))
        .flatten()
}

/// The DER bytes of the public certificate with this SHA-1 (for `add-trusted-cert`).
pub fn certificate_der(sha1: &str, keychain: Option<&Path>) -> Result<Vec<u8>> {
    let (_, pem) = named_certificates(keychain)?
        .into_iter()
        .find(|(hash, _)| hash.eq_ignore_ascii_case(sha1))
        .ok_or_else(|| {
            Error::Platform(
                "the Doppel Local Signing certificate disappeared from the keychain".to_owned(),
            )
        })?;
    let out = cmd::run_with_input(
        OPENSSL,
        ["x509", "-outform", "DER"],
        Some(pem.as_bytes()),
        SHORT,
    )?;
    if out.status.success() && !out.stdout.is_empty() {
        Ok(out.stdout)
    } else {
        Err(Error::Platform(format!(
            "cannot convert the certificate: {}",
            out.stderr_text().trim()
        )))
    }
}

// -- Creating -----------------------------------------------------------------------------------------------

/// The login keychain, as an absolute path.
pub fn login_keychain() -> Result<PathBuf> {
    let out = cmd::run_ok(
        "finding the login keychain",
        SECURITY,
        ["login-keychain"],
        SHORT,
    )?;
    out.stdout_text()
        .lines()
        .map(|line| line.trim().trim_matches('"'))
        .find(|line| line.starts_with('/'))
        .map(PathBuf::from)
        .ok_or_else(|| Error::Platform("cannot find the login keychain".to_owned()))
}

/// A private temporary folder (mode 0700) that is deleted when dropped.
fn private_dir() -> Result<tempfile::TempDir> {
    let dir = tempfile::Builder::new()
        .prefix("doppel-signing-")
        .tempdir()
        .map_err(|e| Error::Platform(format!("cannot create a private temporary folder: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700))
            .map_err(|e| Error::io(dir.path(), e))?;
    }
    Ok(dir)
}

/// Writes `bytes` to a new file in `dir` that only the owner can read.
fn write_private(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    let path = dir.join(name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)
        .map_err(|e| Error::io(&path, e))?;
    file.write_all(bytes).map_err(|e| Error::io(&path, e))?;
    Ok(path)
}

/// Imports the generated identity into `keychain`.
fn import_identity(generated: &GeneratedIdentity, keychain: &Path) -> Result<()> {
    let dir = private_dir()?;
    let file = write_private(dir.path(), "identity.p12", &generated.pkcs12)?;
    // `-P` puts the one-time password in the argument list of a process that lives for a moment; the file it
    // opens is private, lives in a private folder and is deleted right after.
    let result = cmd::run_ok(
        "importing the signing identity into the keychain",
        SECURITY,
        [
            "import".as_ref(),
            file.as_os_str(),
            "-k".as_ref(),
            keychain.as_os_str(),
            "-P".as_ref(),
            generated.password.as_ref(),
            "-x".as_ref(),
            "-T".as_ref(),
            CODESIGN.as_ref(),
        ],
        SHORT,
    );
    let _ = fs::remove_file(&file);
    drop(dir);
    result.map(|_| ())
}

/// Adds the user-domain trust for code signing. macOS shows its password dialog here.
fn trust_certificate(der: &[u8], keychain: &Path) -> Result<()> {
    let dir = private_dir()?;
    let file = write_private(dir.path(), "certificate.der", der)?;
    let result = cmd::run_ok(
        "trusting the signing certificate for code signing",
        SECURITY,
        [
            "add-trusted-cert".as_ref(),
            "-r".as_ref(),
            "trustRoot".as_ref(),
            "-p".as_ref(),
            "codeSign".as_ref(),
            "-k".as_ref(),
            keychain.as_os_str(),
            file.as_os_str(),
        ],
        TRUST_TIMEOUT,
    );
    let _ = fs::remove_file(&file);
    drop(dir);
    result.map(|_| ())
}

/// Creates the certificate, or repairs it, according to its current state:
///
/// * missing: generate, import, trust;
/// * untrusted: add the trust again, keeping the certificate (and so the privacy permissions);
/// * usable: nothing to do;
/// * expiring or expired: only with [`LocalCertOptions::renew`], and the permissions must be granted again.
///
/// A usable certificate is never replaced.
pub fn create_local_identity(options: &LocalCertOptions) -> Result<LocalSigningOutcome> {
    let keychain = options.keychain.as_deref();
    let before = local_identity_status(keychain)?;
    let target = match keychain {
        Some(path) => path.to_path_buf(),
        None => login_keychain()?,
    };

    let action = match &before {
        LocalSigningStatus::Present { .. } => {
            return Ok(LocalSigningOutcome {
                action: LocalSigningAction::AlreadyReady,
                status: before,
            });
        }
        LocalSigningStatus::Expiring { days_left, .. } if *days_left > 0 && !options.renew => {
            return Ok(LocalSigningOutcome {
                action: LocalSigningAction::AlreadyReady,
                status: before,
            });
        }
        LocalSigningStatus::Expiring { .. } if !options.renew => {
            return Err(Error::Platform(
                "the Doppel Local Signing certificate has expired; run `doppel signing setup --renew` to create a new one (privacy permissions will have to be granted again)".to_owned(),
            ));
        }
        LocalSigningStatus::Expiring { .. } => {
            create_new(&target, options)?;
            LocalSigningAction::Renewed
        }
        LocalSigningStatus::Untrusted { sha1 } => {
            if !options.trust {
                return Ok(LocalSigningOutcome {
                    action: LocalSigningAction::AlreadyReady,
                    status: before,
                });
            }
            let der = certificate_der(sha1, keychain)?;
            trust_certificate(&der, &target)?;
            LocalSigningAction::TrustRepaired
        }
        LocalSigningStatus::Missing => {
            create_new(&target, options)?;
            LocalSigningAction::Created
        }
    };

    let status = local_identity_status(keychain)?;
    let expected_untrusted =
        !options.trust && matches!(status, LocalSigningStatus::Untrusted { .. });
    if !status.is_usable() && !expected_untrusted {
        return Err(Error::Platform(match status {
            LocalSigningStatus::Untrusted { .. } => "the certificate was created but macOS does not trust it for code signing; the password dialog was probably cancelled. Run the setup again".to_owned(),
            _ => "the certificate was created but cannot be found as a valid code-signing identity".to_owned(),
        }));
    }
    Ok(LocalSigningOutcome { action, status })
}

/// Generates a new identity, imports it and (unless turned off) trusts it.
fn create_new(keychain: &Path, options: &LocalCertOptions) -> Result<()> {
    let generated = generate_pkcs12()?;
    import_identity(&generated, keychain)?;
    if options.trust {
        trust_certificate(&generated.certificate_der, keychain)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH_A: &str = "B45B9DE42B82FABFE7679E5EB75E6746550A349F";
    const HASH_B: &str = "89ABCDEF0123456789ABCDEF0123456789ABCDEF";

    fn day(y: i32, m: u8, d: u8) -> Date {
        Date::from_calendar_date(y, Month::try_from(m).unwrap(), d).unwrap()
    }

    #[test]
    fn certificate_parameters_follow_the_recipe() {
        let now = OffsetDateTime::now_utc();
        let params = certificate_params(now);
        let mut common_names = params
            .distinguished_name
            .iter()
            .filter(|(kind, _)| **kind == DnType::CommonName);
        let (_, value) = common_names.next().expect("a common name");
        assert!(matches!(value, rcgen::DnValue::Utf8String(s) if s == "Doppel Local Signing"));
        assert_eq!(
            params.extended_key_usages,
            [ExtendedKeyUsagePurpose::CodeSigning]
        );
        assert_eq!(params.key_usages, [KeyUsagePurpose::DigitalSignature]);
        assert!(matches!(params.is_ca, IsCa::ExplicitNoCa));
        let years = (params.not_after - params.not_before).whole_days() as f64 / 365.0;
        assert!(years >= 20.0, "valid for {years} years");
        assert!(params.not_before < now, "valid from the past");
    }

    #[test]
    fn a_generated_identity_is_consistent() {
        let one = generate_pkcs12().unwrap();
        let two = generate_pkcs12().unwrap();
        assert_eq!(one.sha1.len(), 40);
        assert_eq!(one.sha1, sha1_hex(&one.certificate_der));
        assert_ne!(one.sha1, two.sha1, "every identity is new");
        assert_ne!(one.password, two.password);
        assert_eq!(one.password.len(), 32);
        assert!(!format!("{one:?}").contains(&one.password));
        // A PKCS#12 starts with a DER sequence and does not contain the password.
        assert_eq!(one.pkcs12[0], 0x30);
        assert!(
            !one.pkcs12
                .windows(one.password.len())
                .any(|w| w == one.password.as_bytes())
        );
    }

    #[test]
    fn the_certificate_has_the_requested_extensions() {
        // Parsing it back needs a tool that is not a dependency, so ask the system's openssl.
        let one = generate_pkcs12().unwrap();
        let out = cmd::run_with_input(
            OPENSSL,
            ["x509", "-inform", "DER", "-noout", "-text"],
            Some(&one.certificate_der),
            SHORT,
        )
        .unwrap();
        let text = out.stdout_text();
        assert!(text.contains("CN=Doppel Local Signing"), "{text}");
        assert!(text.contains("Code Signing"), "{text}");
        assert!(text.contains("CA:FALSE"), "{text}");
        assert!(text.contains("Digital Signature"), "{text}");
    }

    const NOT_TRUSTED: &str = r#"
Policy: Code Signing
  Matching identities
  1) B45B9DE42B82FABFE7679E5EB75E6746550A349F "Doppel Local Signing" (CSSMERR_TP_NOT_TRUSTED)
     1 identities found

  Valid identities only
     0 valid identities found
"#;

    const MIXED: &str = r#"
Policy: Code Signing
  Matching identities
  1) 0123456789ABCDEF0123456789ABCDEF01234567 "Apple Development: Jane Roe (ABCDE12345)"
  2) 89abcdef0123456789abcdef0123456789abcdef "Doppel Local Signing"
  3) B45B9DE42B82FABFE7679E5EB75E6746550A349F "Doppel Local Signing" (CSSMERR_TP_CERT_EXPIRED)
     3 identities found

  Valid identities only
  1) 0123456789ABCDEF0123456789ABCDEF01234567 "Apple Development: Jane Roe (ABCDE12345)"
  2) 89abcdef0123456789abcdef0123456789abcdef "Doppel Local Signing"
     2 valid identities found
"#;

    #[test]
    fn identity_entries_carry_the_problem_and_are_not_counted_twice() {
        let entries = parse_identity_entries(MIXED);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[1].sha1, HASH_B);
        assert_eq!(entries[1].problem, None);
        assert_eq!(
            entries[2].problem.as_deref(),
            Some("CSSMERR_TP_CERT_EXPIRED")
        );
        let entries = parse_identity_entries(NOT_TRUSTED);
        assert_eq!(entries.len(), 1);
        assert_eq!(
            entries[0].problem.as_deref(),
            Some("CSSMERR_TP_NOT_TRUSTED")
        );
        assert!(parse_identity_entries("").is_empty());
        assert!(parse_identity_entries("     0 valid identities found\n").is_empty());
    }

    #[test]
    fn status_is_missing_without_the_certificate() {
        let entries = parse_identity_entries(
            "  1) 0123456789ABCDEF0123456789ABCDEF01234567 \"Apple Development: Jane Roe (ABCDE12345)\"\n",
        );
        let status = classify(&entries, |_| None, day(2026, 12, 1)).unwrap();
        assert_eq!(status, LocalSigningStatus::Missing);
        assert!(!status.is_usable());
        assert_eq!(status.sha1(), None);
    }

    #[test]
    fn status_is_untrusted_when_only_the_trust_is_missing() {
        let entries = parse_identity_entries(NOT_TRUSTED);
        let status = classify(&entries, |_| None, day(2026, 12, 1)).unwrap();
        assert_eq!(
            status,
            LocalSigningStatus::Untrusted {
                sha1: HASH_A.into()
            }
        );
        assert!(!status.is_usable());
    }

    #[test]
    fn status_is_present_with_the_expiry_date() {
        let entries = parse_identity_entries(MIXED);
        let status = classify(&entries, |_| Some("2046-12-02".into()), day(2026, 12, 1)).unwrap();
        assert_eq!(
            status,
            LocalSigningStatus::Present {
                sha1: HASH_B.into(),
                expires: Some("2046-12-02".into())
            }
        );
        assert!(status.is_usable());
        // An unreadable expiry does not make a valid identity unusable.
        let status = classify(&entries, |_| None, day(2026, 12, 1)).unwrap();
        assert!(matches!(
            status,
            LocalSigningStatus::Present { expires: None, .. }
        ));
    }

    #[test]
    fn status_warns_before_the_end_of_validity() {
        let entries = parse_identity_entries(MIXED);
        let status = classify(&entries, |_| Some("2027-01-15".into()), day(2026, 12, 1)).unwrap();
        assert_eq!(
            status,
            LocalSigningStatus::Expiring {
                sha1: HASH_B.into(),
                expires: Some("2027-01-15".into()),
                days_left: 45
            }
        );
        assert!(status.is_usable());
    }

    #[test]
    fn an_expired_certificate_is_expiring_and_unusable() {
        let only_expired = r#"  1) B45B9DE42B82FABFE7679E5EB75E6746550A349F "Doppel Local Signing" (CSSMERR_TP_CERT_EXPIRED)
"#;
        let entries = parse_identity_entries(only_expired);
        let status = classify(&entries, |_| Some("2026-11-01".into()), day(2026, 12, 1)).unwrap();
        assert!(matches!(
            status,
            LocalSigningStatus::Expiring { days_left, .. } if days_left <= 0
        ));
        assert!(!status.is_usable());
    }

    #[test]
    fn not_after_lines_are_parsed() {
        assert_eq!(
            parse_not_after("notAfter=Dec  2 03:58:28 2046 GMT\n").as_deref(),
            Some("2046-12-02")
        );
        assert_eq!(
            parse_not_after("notAfter=Jan 15 00:00:00 2027 GMT").as_deref(),
            Some("2027-01-15")
        );
        assert_eq!(parse_not_after("notAfter=Foo 1 00:00:00 2027 GMT"), None);
        assert_eq!(parse_not_after("garbage"), None);
    }

    #[test]
    fn days_left_counts_calendar_days() {
        assert_eq!(days_left(Some("2026-12-31"), day(2026, 12, 1)), Some(30));
        assert_eq!(days_left(Some("2026-11-30"), day(2026, 12, 1)), Some(-1));
        assert_eq!(days_left(Some("nope"), day(2026, 12, 1)), None);
        assert_eq!(days_left(None, day(2026, 12, 1)), None);
    }

    #[test]
    fn certificates_are_split_by_hash() {
        let output = format!(
            "SHA-256 hash: AA\nSHA-1 hash: {HASH_A}\nkeychain: \"/x\"\n-----BEGIN CERTIFICATE-----\nQUJD\n-----END CERTIFICATE-----\nSHA-1 hash: {}\n-----BEGIN CERTIFICATE-----\nREVG\n-----END CERTIFICATE-----\n",
            HASH_B.to_lowercase()
        );
        let found = parse_certificates(&output);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, HASH_A);
        assert!(found[0].1.contains("QUJD"));
        assert_eq!(found[1].0, HASH_B);
        assert!(parse_certificates("").is_empty());
    }

    #[test]
    fn private_files_are_owner_only_and_the_folder_goes_away() {
        use std::os::unix::fs::PermissionsExt;

        let dir = private_dir().unwrap();
        let mode = fs::metadata(dir.path()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        let file = write_private(dir.path(), "x.bin", b"secret").unwrap();
        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let path = dir.path().to_path_buf();
        drop(dir);
        assert!(!path.exists());
    }
}
