//! Integration tests of the "Doppel Local Signing" certificate, always against a **temporary keychain**.
//!
//! The keychain lives in a temporary folder, is only ever used through explicit `--keychain` / `-k` arguments
//! (it is never added to the search list and never made the default), and is deleted with
//! `security delete-keychain` when the test ends. The user-domain trust step is turned off, so the user's trust
//! settings are not touched and no macOS password dialog appears: the identity therefore stays `Untrusted`,
//! which these tests assert, while `codesign` can still use it.
//!
//! Run with `cargo test -p doppel-platform --test local_signing -- --ignored --test-threads=1`.
#![cfg(target_os = "macos")]

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use doppel_core::{
    BuildOptions, BuildStep, DataLayout, Error, IconSpec, LocalSigningAction, LocalSigningSetup,
    LocalSigningStatus, NewInstance, Placement, Platform, SigningChoice, Store,
};
use doppel_platform::macos::local_cert::{self, LocalCertOptions};
use doppel_platform::macos::{MacPlatform, MoveToDir, bundle, sign, verify};
use tempfile::TempDir;

const SECURITY: &str = "/usr/bin/security";
const CODESIGN: &str = "/usr/bin/codesign";

/// A throwaway keychain that is deleted on drop.
struct TempKeychain {
    _dir: TempDir,
    path: PathBuf,
}

impl TempKeychain {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir
            .path()
            .canonicalize()
            .unwrap()
            .join("doppel-test.keychain-db");
        let mut random = [0u8; 12];
        fs::File::open("/dev/urandom")
            .unwrap()
            .read_exact(&mut random)
            .unwrap();
        let password: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let run = |args: &[&std::ffi::OsStr]| {
            let out = Command::new(SECURITY).args(args).output().unwrap();
            assert!(
                out.status.success(),
                "security {args:?}: {}",
                String::from_utf8_lossy(&out.stderr)
            );
        };
        run(&[
            "create-keychain".as_ref(),
            "-p".as_ref(),
            password.as_ref(),
            path.as_os_str(),
        ]);
        // No auto-lock timeout, then unlock.
        run(&["set-keychain-settings".as_ref(), path.as_os_str()]);
        run(&[
            "unlock-keychain".as_ref(),
            "-p".as_ref(),
            password.as_ref(),
            path.as_os_str(),
        ]);
        Self { _dir: dir, path }
    }

    fn options(&self) -> LocalCertOptions {
        LocalCertOptions {
            keychain: Some(self.path.clone()),
            trust: false,
            renew: false,
        }
    }
}

impl Drop for TempKeychain {
    fn drop(&mut self) {
        let _ = Command::new(SECURITY)
            .arg("delete-keychain")
            .arg(&self.path)
            .output();
    }
}

fn search_list() -> String {
    let out = Command::new(SECURITY)
        .args(["list-keychains", "-d", "user"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn codesign(args: &[&std::ffi::OsStr]) -> std::process::Output {
    Command::new(CODESIGN).args(args).output().unwrap()
}

/// The designated requirement printed by `codesign -d -r-`.
fn designated_requirement(path: &Path) -> String {
    let out = codesign(&["-d".as_ref(), "-r-".as_ref(), path.as_os_str()]);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    verify::parse_designated_requirement(&text).unwrap_or_else(|| panic!("no DR in {text}"))
}

#[test]
#[ignore = "creates an identity in a temporary keychain and signs a copy of /usr/bin/true with it"]
fn a_local_identity_is_created_and_signs_a_binary() {
    let before = search_list();
    let keychain = TempKeychain::new();
    let options = keychain.options();

    // 1. Nothing there yet.
    assert_eq!(
        local_cert::local_identity_status(Some(&keychain.path)).unwrap(),
        LocalSigningStatus::Missing
    );

    // 2. Create it (import only: the trust step is off in tests).
    let outcome = local_cert::create_local_identity(&options).unwrap();
    assert_eq!(outcome.action, LocalSigningAction::Created);
    let LocalSigningStatus::Untrusted { sha1 } = outcome.status else {
        panic!(
            "expected Untrusted without the trust step, got {:?}",
            outcome.status
        );
    };
    assert_eq!(sha1.len(), 40);
    println!("created identity {sha1}");

    // 2b. The public certificate can be read back (this is what the trust repair hands to `add-trusted-cert`)
    //     and has about 20 years to go.
    let der = local_cert::certificate_der(&sha1, Some(&keychain.path)).unwrap();
    assert_eq!(local_cert::sha1_hex(&der), sha1);
    let expires = local_cert::certificate_expiry(&sha1, Some(&keychain.path)).unwrap();
    println!("expires {expires}");
    let year: i32 = expires[..4].parse().unwrap();
    assert!(year >= 2045, "{expires}");

    // 3. It exists as an identity, but is not listed as valid until it is trusted.
    let valid = sign::list_identities_in(Some(&keychain.path)).unwrap();
    assert!(valid.is_empty(), "{valid:?}");

    // 4. A build with DoppelLocal says clearly what to do.
    let err =
        sign::resolve_identity(&SigningChoice::DoppelLocal, Some(&keychain.path)).unwrap_err();
    assert!(matches!(err, Error::SigningIdentityUntrusted(_)), "{err:?}");
    assert!(err.to_string().contains("doppel signing setup"), "{err}");

    // 5. codesign still signs with it (explicit keychain), without a prompt.
    let work = tempfile::tempdir().unwrap();
    let binary = work.path().join("true-copy");
    fs::copy("/usr/bin/true", &binary).unwrap();
    let resolved =
        sign::resolve_identity(&SigningChoice::Identity(sha1.clone()), Some(&keychain.path))
            .unwrap();
    let out = codesign(&[
        "--force".as_ref(),
        "--keychain".as_ref(),
        keychain.path.as_os_str(),
        "--sign".as_ref(),
        resolved.arg.as_ref(),
        binary.as_os_str(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 6. The signature verifies, and the designated requirement names the certificate's leaf hash.
    let out = codesign(&["-v".as_ref(), "--strict".as_ref(), binary.as_os_str()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let dr = designated_requirement(&binary);
    println!("designated requirement: {dr}");
    assert!(
        dr.contains(&format!("certificate leaf = H\"{}\"", sha1.to_lowercase())),
        "{dr}"
    );
    let requirement = format!("-R={dr}");
    let out = codesign(&["-v".as_ref(), requirement.as_ref(), binary.as_os_str()]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    // A different certificate hash is not satisfied.
    let other = format!(
        "-R=identifier \"true-copy\" and certificate leaf = H\"{}\"",
        "0".repeat(40)
    );
    let out = codesign(&["-v".as_ref(), other.as_ref(), binary.as_os_str()]);
    assert!(!out.status.success());

    // 7. Running the setup again never creates a second certificate (and, with the trust step off, does nothing).
    let again = local_cert::create_local_identity(&options).unwrap();
    assert_eq!(again.action, LocalSigningAction::AlreadyReady);
    assert_eq!(
        again.status,
        LocalSigningStatus::Untrusted { sha1: sha1.clone() }
    );
    let certificates = Command::new(SECURITY)
        .args(["find-certificate", "-a", "-Z", "-c", "Doppel Local Signing"])
        .arg(&keychain.path)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&certificates.stdout);
    assert_eq!(text.matches("SHA-1 hash:").count(), 1, "{text}");

    // 8. The user's keychain search list was not touched.
    assert_eq!(search_list(), before);
}

// -- A real instance, signed with the temporary identity -----------------------------------------------------

const OFFICIAL_APP: &str = "/Applications/Claude.app";

fn launcher() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    let profile_dir = exe.parent().unwrap().parent().unwrap().to_path_buf();
    let release = profile_dir.file_name().is_some_and(|n| n == "release");
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    let mut command = Command::new(cargo);
    command.args(["build", "-p", "doppel-launcher", "--quiet"]);
    if release {
        command.arg("--release");
    }
    assert!(
        command.status().unwrap().success(),
        "building doppel-launcher failed"
    );
    profile_dir.join("doppel-launcher")
}

#[test]
#[ignore = "builds a real instance from /Applications/Claude.app in a temporary folder, signed with a temporary identity"]
fn an_instance_signed_with_the_local_identity_satisfies_its_designated_requirement() {
    assert!(
        Path::new(OFFICIAL_APP).is_dir(),
        "the official Claude app must be installed at {OFFICIAL_APP}"
    );
    let keychain = TempKeychain::new();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let dest = root.join("Applications");
    let home = root.join("doppel-home");
    let data_root = root.join("data");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&data_root).unwrap();

    let platform = MacPlatform::new()
        .dest_dir(&dest)
        .launcher_path(launcher())
        .register(false)
        .data_root(&data_root)
        .home(root.join("fake-home"))
        .lock_dir(home.join("locks"))
        .amfi_smoke(true)
        .signing_keychain(&keychain.path)
        .trust_local_certificate(false)
        .trasher(Arc::new(MoveToDir(root.join("trash"))));

    // Through the Platform trait, as the CLI and the app call it.
    assert_eq!(
        platform.local_signing_status().unwrap(),
        LocalSigningStatus::Missing
    );
    let outcome = platform
        .setup_local_signing(&LocalSigningSetup::default())
        .unwrap();
    assert_eq!(outcome.action, LocalSigningAction::Created);
    let Some(sha1) = outcome.status.sha1().map(str::to_owned) else {
        panic!("no certificate after the setup");
    };

    let store = Store::in_dir(&home);
    let instance = store
        .add(NewInstance {
            name: "Doppel Test".to_owned(),
            icon: IconSpec::default().with_badge("T"),
            update_check: None,
            claude_config_dir: None,
            placement: Placement::Derived {
                app_path: platform.app_path_for("Doppel Test"),
                data: DataLayout::new(&data_root),
            },
        })
        .unwrap();

    // DoppelLocal is refused while the certificate is untrusted, before anything is copied.
    let mut steps = Vec::new();
    let err = platform
        .build(
            &instance,
            &BuildOptions {
                base: None,
                signing: SigningChoice::DoppelLocal,
                quit_if_running: false,
                adoption_source: None,
                lock_held: false,
            },
            &mut |step| steps.push(step),
        )
        .unwrap_err();
    assert!(matches!(err, Error::SigningIdentityUntrusted(_)), "{err:?}");
    assert_eq!(steps, [BuildStep::Validate]);

    // The same identity, picked by its hash, signs the whole instance.
    let mut steps = Vec::new();
    let outcome = platform
        .build(
            &instance,
            &BuildOptions {
                base: None,
                signing: SigningChoice::Identity(sha1.clone()),
                quit_if_running: false,
                adoption_source: None,
                lock_held: false,
            },
            &mut |step| steps.push(step),
        )
        .expect("the build succeeds");
    assert_eq!(steps, BuildStep::ALL);
    let app = outcome.app_path;

    let out = codesign(&[
        "--verify".as_ref(),
        "--deep".as_ref(),
        "--strict".as_ref(),
        app.as_os_str(),
    ]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let dr = verify::designated_requirement(&app).unwrap();
    println!("instance designated requirement: {dr}");
    assert!(
        dr.contains(&format!("certificate leaf = H\"{}\"", sha1.to_lowercase())),
        "{dr}"
    );
    assert!(dr.contains(&instance.bundle_id), "{dr}");
    let claude_bin = bundle::macos_binary(&app, "Claude-bin");
    let requirement = format!("-R={dr}");
    let out = codesign(&["-v".as_ref(), requirement.as_ref(), claude_bin.as_os_str()]);
    assert!(
        out.status.success(),
        "Claude-bin does not satisfy the DR: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}
