//! Integration tests of the macOS backend: they build real instances from the installed official Claude app.
//!
//! Run them with `cargo test -p doppel-platform -- --ignored --test-threads=1` (one at a time: they sign with the
//! developer's identity). Everything is created inside a temporary directory: the destination folder, the data
//! root, `DOPPEL_HOME` and the replacement "Trash". The official app is only read, and no binary of the official
//! app or of a built instance is ever started except `Claude-bin --type=utility` with a throwaway data dir and
//! `HOME` (the AMFI smoke test).
//!
//! Signing identity: `DOPPEL_TEST_SIGNING_IDENTITY` (a name or SHA-1) or else the first "Apple Development"
//! identity of the keychain. It is passed to `codesign` as its SHA-1 and never printed.
#![cfg(target_os = "macos")]

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};

use doppel_core::{
    BuildOptions, BuildStep, DataLayout, Error, IconSpec, Instance, NewInstance, Placement,
    Platform, SigningChoice, Store,
};
use doppel_platform::macos::{MacPlatform, MoveToDir, bundle, sign, verify};
use tempfile::TempDir;

const OFFICIAL_APP: &str = "/Applications/Claude.app";
const INSTANCE_NAME: &str = "Doppel Test";
const RESTRICTED: [&str; 3] = [
    "com.apple.application-identifier",
    "com.apple.developer.team-identifier",
    "keychain-access-groups",
];

/// Builds `doppel-launcher` once and returns its path (next to the test executables' `deps` folder).
fn launcher() -> PathBuf {
    static LAUNCHER: OnceLock<PathBuf> = OnceLock::new();
    LAUNCHER
        .get_or_init(|| {
            let exe = std::env::current_exe().unwrap();
            let profile_dir = exe.parent().unwrap().parent().unwrap().to_path_buf();
            let release = profile_dir.file_name().is_some_and(|n| n == "release");
            let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
            let mut command = Command::new(cargo);
            command.args(["build", "-p", "doppel-launcher", "--quiet"]);
            if release {
                command.arg("--release");
            }
            let status = command.status().expect("cargo build -p doppel-launcher");
            assert!(status.success(), "building doppel-launcher failed");
            let path = profile_dir.join("doppel-launcher");
            assert!(path.is_file(), "{} not found", path.display());
            path
        })
        .clone()
}

/// The identity used to sign test instances, as a `--sign` argument.
fn test_identity() -> String {
    if let Ok(value) = std::env::var("DOPPEL_TEST_SIGNING_IDENTITY") {
        if !value.trim().is_empty() {
            return value;
        }
    }
    sign::list_identities()
        .unwrap()
        .into_iter()
        .find(|identity| identity.name.starts_with("Apple Development"))
        .map(|identity| identity.sha1)
        .expect("no Apple Development identity found; set DOPPEL_TEST_SIGNING_IDENTITY")
}

struct Env {
    _tmp: TempDir,
    root: PathBuf,
    dest: PathBuf,
    home: PathBuf,
    trash: PathBuf,
    store: Store,
    platform: MacPlatform,
    instance: Instance,
}

impl Env {
    fn new() -> Self {
        assert!(
            Path::new(OFFICIAL_APP).is_dir(),
            "the official Claude app must be installed at {OFFICIAL_APP}"
        );
        let tmp = tempfile::tempdir().unwrap();
        // `current_exe` and `proc_pidpath` report canonical paths (`/private/var/...`), so build on that.
        let root = tmp.path().canonicalize().unwrap();
        let dest = root.join("Applications");
        let home = root.join("doppel-home");
        let data_root = root.join("data");
        let trash = root.join("trash");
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
            .trasher(Arc::new(MoveToDir(trash.clone())));

        let store = Store::in_dir(&home);
        let instance = store
            .add(NewInstance {
                name: INSTANCE_NAME.to_owned(),
                icon: IconSpec::default().with_badge("T"),
                update_check: None,
                claude_config_dir: None,
                placement: Placement::Derived {
                    app_path: platform.app_path_for(INSTANCE_NAME),
                    data: DataLayout::new(&data_root),
                },
            })
            .unwrap();
        assert_eq!(instance.app_path, dest.join("Doppel Test.app"));
        Self {
            _tmp: tmp,
            root,
            dest,
            home,
            trash,
            store,
            platform,
            instance,
        }
    }

    fn app(&self) -> PathBuf {
        self.instance.app_path.clone()
    }

    fn options(&self) -> BuildOptions {
        BuildOptions {
            base: None,
            signing: SigningChoice::Identity(test_identity()),
            quit_if_running: false,
            adoption_source: None,
            lock_held: false,
        }
    }

    /// Builds and returns the steps reported to the progress callback.
    fn build(
        &self,
        options: &BuildOptions,
    ) -> (
        doppel_core::Result<doppel_core::BuildOutcome>,
        Vec<BuildStep>,
    ) {
        let mut steps = Vec::new();
        let result = self
            .platform
            .build(&self.instance, options, &mut |step| steps.push(step));
        (result, steps)
    }
}

fn codesign(args: &[&std::ffi::OsStr]) -> std::process::Output {
    Command::new("/usr/bin/codesign")
        .args(args)
        .output()
        .unwrap()
}

fn assert_verifies(app: &Path) {
    let out = codesign(&[
        "--verify".as_ref(),
        "--deep".as_ref(),
        "--strict".as_ref(),
        app.as_os_str(),
    ]);
    assert!(
        out.status.success(),
        "codesign --verify --deep --strict failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn dir_inode(path: &Path) -> u64 {
    fs::metadata(path).unwrap().ino()
}

fn leftovers(dest: &Path) -> Vec<String> {
    fs::read_dir(dest)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.contains(".doppel-"))
        .collect()
}

#[test]
#[ignore = "builds a real instance from /Applications/Claude.app and signs it"]
fn builds_a_signed_instance_from_the_official_app() {
    let env = Env::new();
    let (result, steps) = env.build(&env.options());
    let outcome = result.expect("the build succeeds");
    let app = outcome.app_path.clone();

    // Progress: every step, once, in order.
    assert_eq!(steps, BuildStep::ALL);
    assert_eq!(app, env.app());
    assert!(outcome.warnings.is_empty(), "{:?}", outcome.warnings);
    assert_eq!(
        outcome.built_from_version,
        Some(env.platform.discover_base().unwrap().version)
    );
    assert_eq!(
        Some(env.platform.base_version().unwrap()),
        outcome.built_from_version
    );
    assert_eq!(leftovers(&env.dest), Vec::<String>::new());

    // Signature: the bundle verifies, and the process that really runs satisfies the bundle's requirement.
    assert_verifies(&app);
    let dr = verify::designated_requirement(&app).unwrap();
    let claude_bin = bundle::macos_binary(&app, "Claude-bin");
    let requirement = format!("-R={dr}");
    let out = codesign(&["-v".as_ref(), requirement.as_ref(), claude_bin.as_os_str()]);
    assert!(
        out.status.success(),
        "Claude-bin does not satisfy the DR: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // Claude-bin carries the bundle id as identifier and no hardened runtime.
    let out = codesign(&["-dvv".as_ref(), claude_bin.as_os_str()]);
    let details = String::from_utf8_lossy(&out.stderr);
    assert!(
        details
            .lines()
            .any(|l| l == format!("Identifier={}", env.instance.bundle_id)),
        "{details}"
    );
    let flags = details.lines().find(|l| l.contains("flags=")).unwrap();
    assert!(!flags.contains("runtime"), "{flags}");

    // Entitlements: Cowork's virtualization is there, the three team-bound keys are not.
    let entitlements = sign::read_entitlements(&claude_bin).unwrap();
    assert!(entitlements.contains_key("com.apple.security.virtualization"));
    for key in RESTRICTED {
        assert!(
            !entitlements.contains_key(key),
            "{key} must not be signed in"
        );
    }
    let helper = |name: &str| {
        app.join(format!(
            "Contents/Frameworks/{name}.app/Contents/MacOS/{name}"
        ))
    };
    let generic = sign::read_entitlements(&helper("Claude Helper")).unwrap();
    assert!(generic.contains_key("com.apple.security.virtualization"));
    let gpu = sign::read_entitlements(&helper("Claude Helper (GPU)")).unwrap();
    assert_eq!(
        gpu.keys().collect::<Vec<_>>(),
        ["com.apple.security.cs.allow-jit"]
    );
    let plugin = sign::read_entitlements(&helper("Claude Helper (Plugin)")).unwrap();
    assert!(plugin.contains_key("com.apple.security.cs.disable-library-validation"));

    // Info.plist.
    let base = Path::new(OFFICIAL_APP);
    let base_info = bundle::read_info(base).unwrap();
    let info = bundle::read_info(&app).unwrap();
    assert_eq!(
        bundle::string(&info, "CFBundleName"),
        bundle::string(&base_info, "CFBundleName")
    );
    assert!(!info.contains_key("CFBundleIconName"));
    assert_eq!(
        bundle::string(&info, "CFBundleIdentifier"),
        Some(env.instance.bundle_id.as_str())
    );
    assert_eq!(
        bundle::string(&info, "CFBundleDisplayName"),
        Some(INSTANCE_NAME)
    );
    assert_eq!(
        bundle::string(&info, "DoppelInstanceId"),
        Some(env.instance.id.to_string().as_str())
    );
    assert_eq!(
        bundle::string(&info, "DoppelDataDir"),
        env.instance.data_dir.to_str()
    );
    assert!(
        !info.contains_key("DoppelClaudeConfigDir"),
        "an instance without a config dir gets no DoppelClaudeConfigDir"
    );
    assert_eq!(bundle::string(&info, "CFBundleExecutable"), Some("Claude"));

    // Icon: a parsable .icns that differs from the original.
    let icns = app.join("Contents/Resources/electron.icns");
    let image = doppel_icons::load_icns(&icns).expect("the icns parses");
    assert_eq!(image.width(), image.height());
    assert_ne!(
        fs::read(&icns).unwrap(),
        fs::read(base.join("Contents/Resources/electron.icns")).unwrap()
    );

    // The launcher is the main executable: it reports its version, and in dry-run mode it would exec Claude-bin
    // with this instance's data dir, both from the store and from the plist alone.
    let main = bundle::macos_binary(&app, "Claude");
    let out = Command::new(&main)
        .arg("--doppel-launcher-version")
        .env("DOPPEL_TEST_NO_UI", "1")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("doppel-launcher "));
    let expected_exec = format!(
        "exec={} --user-data-dir={}",
        claude_bin.display(),
        env.instance.data_dir.display()
    );
    for home in [env.home.clone(), env.root.join("empty-home")] {
        fs::create_dir_all(&home).unwrap();
        let out = Command::new(&main)
            .env_clear()
            .env("HOME", &env.root)
            .env("PATH", "/nonexistent")
            .env("DOPPEL_HOME", &home)
            .env("DOPPEL_DRY_RUN", "1")
            .env("DOPPEL_TEST_NO_UI", "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{stdout}");
        assert!(stdout.lines().any(|l| l == expected_exec), "{stdout}");
    }

    // AMFI: the kernel lets Claude-bin and every helper start (the build already ran this; run it again here).
    let scratch = tempfile::tempdir().unwrap();
    verify::amfi_smoke_all(&app, scratch.path()).unwrap();
    assert!(verify::executables(&app).len() >= 5);

    // The official app was only read.
    assert!(!bundle::macos_binary(base, "Claude-bin").exists());
    assert_eq!(
        bundle::string(&base_info, "CFBundleIdentifier"),
        Some(bundle::OFFICIAL_BUNDLE_ID)
    );
    assert!(env.store.list().unwrap().len() == 1);
}

#[test]
#[ignore = "builds real instances from /Applications/Claude.app and signs them"]
fn rebuild_swaps_the_app_and_a_failed_build_keeps_the_previous_one() {
    let env = Env::new();
    let app = env.app();

    let (first, _) = env.build(&env.options());
    first.expect("first build");
    let first_inode = dir_inode(&app);
    assert!(!env.trash.exists(), "nothing to trash on the first build");

    // Second build: the new app replaces the old one at the same path, the old one goes to the trash folder.
    let (second, steps) = env.build(&env.options());
    second.expect("rebuild");
    assert_eq!(steps, BuildStep::ALL);
    let second_inode = dir_inode(&app);
    assert_ne!(
        first_inode, second_inode,
        "the app at the final path was replaced"
    );
    let trashed: Vec<PathBuf> = fs::read_dir(&env.trash)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(trashed.len(), 1, "{trashed:?}");
    assert_eq!(
        dir_inode(&trashed[0]),
        first_inode,
        "the old app is what was trashed"
    );
    assert_verifies(&app);
    assert_verifies(&trashed[0]);
    assert_eq!(leftovers(&env.dest), Vec::<String>::new());

    // A build with an identity that does not exist fails at the Sign step and changes nothing.
    let bogus = BuildOptions {
        signing: SigningChoice::Identity("Doppel Test No Such Identity".to_owned()),
        ..env.options()
    };
    let (failed, steps) = env.build(&bogus);
    let message = failed
        .expect_err("a bogus identity must fail the build")
        .to_string();
    assert!(message.contains("no identity found"), "{message}");
    assert_eq!(steps.last(), Some(&BuildStep::Sign));
    assert_eq!(
        dir_inode(&app),
        second_inode,
        "the previous app is untouched"
    );
    assert_verifies(&app);
    assert_eq!(
        leftovers(&env.dest),
        Vec::<String>::new(),
        "the temporary app is cleaned up"
    );
    assert_eq!(fs::read_dir(&env.trash).unwrap().count(), 1);

    // Deleting moves the app and (unless kept) the data dir to the trash folder.
    fs::create_dir_all(&env.instance.data_dir).unwrap();
    fs::write(env.instance.data_dir.join("note"), "data").unwrap();
    env.platform.delete(&env.instance, true).unwrap();
    assert!(!app.exists());
    assert!(
        env.instance.data_dir.join("note").exists(),
        "data is kept when asked"
    );
    env.platform.delete(&env.instance, false).unwrap();
    assert!(!env.instance.data_dir.exists());
    let names: BTreeSet<String> = fs::read_dir(&env.trash)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(names.contains("Doppel Test.app"), "{names:?}");
    assert!(names.contains("Claude-doppel-test"), "{names:?}");
}

#[test]
#[ignore = "needs /Applications/Claude.app"]
fn a_missing_doppel_local_identity_fails_before_anything_is_copied() {
    let installed = sign::list_identities()
        .unwrap()
        .iter()
        .any(|identity| identity.name == sign::DOPPEL_LOCAL_NAME);
    if installed {
        eprintln!("skipped: a 'Doppel Local Signing' identity exists on this machine");
        return;
    }
    let env = Env::new();
    let options = BuildOptions {
        signing: SigningChoice::DoppelLocal,
        ..env.options()
    };
    let (result, steps) = env.build(&options);
    match result {
        Err(Error::SigningIdentityMissing(name)) => assert_eq!(name, "Doppel Local Signing"),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(steps, [BuildStep::Validate]);
    assert!(!env.dest.join("Doppel Test.app").exists());
    assert_eq!(leftovers(&env.dest), Vec::<String>::new());
}

#[test]
#[ignore = "builds a real instance from /Applications/Claude.app (ad-hoc signature)"]
fn an_ad_hoc_build_works_and_warns() {
    let env = Env::new();
    let options = BuildOptions {
        signing: SigningChoice::AdHoc,
        ..env.options()
    };
    let (result, _) = env.build(&options);
    let outcome = result.expect("ad-hoc build");
    assert!(
        outcome.warnings.iter().any(|w| w.contains("ad-hoc")),
        "{:?}",
        outcome.warnings
    );
    assert_verifies(&outcome.app_path);
}

/// Writes a hand-made Claude copy (a bundle id in the Claude family, no `DoppelInstanceId`) at `app`.
fn plant_legacy_copy(app: &Path) {
    fs::create_dir_all(app.join("Contents")).unwrap();
    let mut dict = plist::Dictionary::new();
    dict.insert(
        "CFBundleIdentifier".into(),
        "com.anthropic.claudefordesktop.legacycopy".into(),
    );
    plist::Value::Dictionary(dict)
        .to_file_xml(app.join("Contents/Info.plist"))
        .unwrap();
    fs::write(app.join("Contents/marker"), "legacy").unwrap();
}

#[test]
#[ignore = "builds real instances from /Applications/Claude.app and signs them"]
fn a_build_only_replaces_the_instances_own_app_or_the_adoption_source() {
    let env = Env::new();
    let app = env.app();
    let marker = app.join("Contents/marker");
    // The instance was renamed: it is registered at another file name than the one it now builds to.
    let mut instance = env.instance.clone();
    instance.app_path = env.dest.join("Previous Name.app");
    let build = |instance: &Instance, options: &BuildOptions| {
        env.platform.build(instance, options, &mut |_| {})
    };

    // An unregistered Claude copy sits at the file name the instance builds to: refused, untouched, nothing staged.
    plant_legacy_copy(&app);
    let message = build(&instance, &env.options())
        .expect_err("must not replace a foreign copy")
        .to_string();
    assert!(message.contains("refusing to replace"), "{message}");
    assert_eq!(fs::read_to_string(&marker).unwrap(), "legacy");
    assert_eq!(leftovers(&env.dest), Vec::<String>::new());
    assert!(!env.trash.exists());

    // The same copy named as the adoption source may be replaced, and the config dir lands in the plist.
    instance.claude_config_dir = Some(env.root.join("claude-config"));
    let adopt = BuildOptions {
        adoption_source: Some(app.clone()),
        ..env.options()
    };
    build(&instance, &adopt).expect("adoption replaces its source");
    assert!(!marker.exists());
    assert_verifies(&app);
    let info = bundle::read_info(&app).unwrap();
    assert_eq!(
        bundle::string(&info, "DoppelClaudeConfigDir"),
        instance.claude_config_dir.as_deref().and_then(Path::to_str)
    );

    // Its own previous build is replaceable (by its instance id); the key goes away with the config dir.
    instance.claude_config_dir = None;
    build(&instance, &env.options()).expect("a rebuild replaces the instance's own app");
    let mut info = bundle::read_info(&app).unwrap();
    assert!(!info.contains_key("DoppelClaudeConfigDir"));

    // Once another instance's id is in the plist, the app is not this instance's any more.
    info.insert(
        "DoppelInstanceId".into(),
        "00000000-0000-0000-0000-000000000000".into(),
    );
    bundle::write_info(&app, info).unwrap();
    let message = build(&instance, &env.options())
        .expect_err("another instance's app")
        .to_string();
    assert!(message.contains("refusing to replace"), "{message}");
    assert_eq!(leftovers(&env.dest), Vec::<String>::new());

    // An in-place rebuild (the registered path is the build target) whose app was moved away, with a foreign
    // Claude copy now sitting at that path: the registered path proves nothing, so it is refused and untouched.
    let trashed_before = fs::read_dir(&env.trash).map_or(0, Iterator::count);
    fs::remove_dir_all(&app).unwrap();
    plant_legacy_copy(&app);
    instance.app_path = app.clone();
    let message = build(&instance, &env.options())
        .expect_err("a foreign app at the registered path")
        .to_string();
    assert!(message.contains("refusing to replace"), "{message}");
    assert_eq!(fs::read_to_string(&marker).unwrap(), "legacy");
    assert_eq!(leftovers(&env.dest), Vec::<String>::new());
    assert_eq!(
        fs::read_dir(&env.trash).map_or(0, Iterator::count),
        trashed_before,
        "nothing is moved to the Trash"
    );
}
