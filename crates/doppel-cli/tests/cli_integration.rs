//! Integration tests of the `doppel` binary. They build real instances from the installed official Claude app.
//!
//! Run them with `cargo test -p doppel-cli -- --ignored --test-threads=1` (one at a time: they sign with the
//! developer's identity). Everything happens inside a temporary directory: the store (`DOPPEL_HOME`), the apps
//! folder (`DOPPEL_APPS_DIR`), the data root (`DOPPEL_DATA_ROOT`) and the replacement "Trash"
//! (`DOPPEL_TRASH_DIR`); `--no-register` keeps Launch Services and the Dock out of it and `DOPPEL_DRY_RUN=1`
//! turns opening, quitting and notifications into printed lines, so no app window ever opens. The official app is
//! only read (and copied, with `cp -cR`); no binary of it is ever started.
//!
//! Signing identity: `DOPPEL_TEST_SIGNING_IDENTITY` (a name or SHA-1) or else the first "Apple Development"
//! identity of the keychain. It is stored in the temporary store with `settings set signing identity:<sha1>` and
//! never printed.
#![cfg(target_os = "macos")]

use std::fs;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

use doppel_core::{DataLayout, IconSpec, NewInstance, Placement, Store, Version};
use doppel_platform::macos::sign;
use serde_json::Value;
use tempfile::TempDir;

const OFFICIAL_APP: &str = "/Applications/Claude.app";
const DOPPEL: &str = env!("CARGO_BIN_EXE_doppel");

/// Builds `doppel-launcher` once and returns its path.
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

/// The identity used to sign test instances, as a SHA-1 or a name.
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
    apps: PathBuf,
    home: PathBuf,
    data: PathBuf,
    trash: PathBuf,
    /// Whether the environment can build (then the real launcher is passed to `doppel`).
    builds: bool,
}

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

impl Out {
    fn json(&self) -> Value {
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.stdout))
    }

    #[track_caller]
    fn success(self) -> Self {
        assert_eq!(
            self.code, 0,
            "expected success\n--- stdout\n{}\n--- stderr\n{}",
            self.stdout, self.stderr
        );
        self
    }
}

impl Env {
    /// A temporary environment without any signing configuration (for tests that never build).
    fn bare() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        // `current_exe` and `proc_pidpath` report canonical paths (`/private/var/...`), so build on that.
        let root = tmp.path().canonicalize().unwrap();
        let env = Self {
            apps: root.join("Applications"),
            home: root.join("doppel-home"),
            data: root.join("data"),
            trash: root.join("trash"),
            builds: false,
            root,
            _tmp: tmp,
        };
        for dir in [&env.apps, &env.home, &env.data] {
            fs::create_dir_all(dir).unwrap();
        }
        env
    }

    /// An environment that can build: the test signing identity is stored in the temporary store.
    fn new() -> Self {
        assert!(
            Path::new(OFFICIAL_APP).is_dir(),
            "the official Claude app must be installed at {OFFICIAL_APP}"
        );
        let mut env = Self::bare();
        env.builds = true;
        env.run(&[
            "settings",
            "set",
            "signing",
            &format!("identity:{}", test_identity()),
        ])
        .success();
        env
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(DOPPEL);
        command
            .arg("--no-register")
            .args(args)
            .env_clear()
            .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
            .env("HOME", std::env::var_os("HOME").unwrap())
            .env("DOPPEL_HOME", &self.home)
            .env("DOPPEL_APPS_DIR", &self.apps)
            .env("DOPPEL_DATA_ROOT", &self.data)
            .env(
                "DOPPEL_LAUNCHER",
                if self.builds {
                    launcher()
                } else {
                    PathBuf::from("/nonexistent/doppel-launcher")
                },
            )
            .env("DOPPEL_TRASH_DIR", &self.trash)
            .env("DOPPEL_DRY_RUN", "1")
            .env("DOPPEL_TEST_NO_UI", "1")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, args: &[&str]) -> Out {
        let output: Output = self.command(args).output().unwrap();
        Out {
            code: output.status.code().unwrap_or(-1),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }
    }

    fn store(&self) -> Store {
        Store::in_dir(&self.home)
    }

    fn list(&self) -> Vec<Value> {
        match self.run(&["list", "--json"]).success().json() {
            Value::Array(entries) => entries,
            other => panic!("expected an array, got {other}"),
        }
    }

    /// Registers an instance in the store without building it.
    fn register(&self, name: &str) -> doppel_core::Instance {
        self.store()
            .add(NewInstance {
                name: name.to_owned(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: None,
                placement: Placement::Derived {
                    app_path: self.apps.join(format!("{name}.app")),
                    data: DataLayout::new(&self.data),
                },
            })
            .unwrap()
    }

    fn trashed(&self) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(&self.trash)
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }
}

fn base_version() -> String {
    let dict = plist::Value::from_file(Path::new(OFFICIAL_APP).join("Contents/Info.plist"))
        .unwrap()
        .into_dictionary()
        .unwrap();
    dict.get("CFBundleShortVersionString")
        .and_then(plist::Value::as_string)
        .unwrap()
        .to_owned()
}

fn is_mach_o(path: &Path) -> bool {
    fs::read(path).is_ok_and(|b| b.starts_with(&[0xCF, 0xFA, 0xED, 0xFE]))
}

fn icon_bytes(app: &Path) -> Vec<u8> {
    let dict = plist::Value::from_file(app.join("Contents/Info.plist"))
        .unwrap()
        .into_dictionary()
        .unwrap();
    let name = dict
        .get("CFBundleIconFile")
        .and_then(plist::Value::as_string)
        .unwrap_or("electron");
    let name = if name.ends_with(".icns") {
        name.to_owned()
    } else {
        format!("{name}.icns")
    };
    fs::read(app.join("Contents/Resources").join(name)).unwrap()
}

fn str_field<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("{key} in {value}"))
}

/// Makes a fake legacy copy exactly like the manual recipe: a clone of the official app whose executable was
/// renamed to `Claude-bin`, with a wrapper script in its place and another bundle id.
fn make_legacy_copy(env: &Env, file: &str, bundle_id: &str, data_dir: &Path) -> PathBuf {
    let app = env.apps.join(file);
    let status = Command::new("/bin/cp")
        .args(["-cR", OFFICIAL_APP])
        .arg(&app)
        .status()
        .unwrap();
    assert!(status.success(), "cp -cR failed");
    let macos = app.join("Contents/MacOS");
    fs::rename(macos.join("Claude"), macos.join("Claude-bin")).unwrap();
    fs::write(
        macos.join("Claude"),
        format!(
            "#!/bin/bash\nexec \"$(dirname \"$0\")/Claude-bin\" --user-data-dir=\"{}\" \"$@\"\n",
            data_dir.display()
        ),
    )
    .unwrap();
    fs::set_permissions(macos.join("Claude"), fs::Permissions::from_mode(0o755)).unwrap();
    let plist_path = app.join("Contents/Info.plist");
    let mut dict = plist::Value::from_file(&plist_path)
        .unwrap()
        .into_dictionary()
        .unwrap();
    dict.insert("CFBundleIdentifier".into(), bundle_id.into());
    dict.remove("CFBundleIconName");
    plist::Value::Dictionary(dict)
        .to_file_xml(&plist_path)
        .unwrap();
    app
}

/// Copies `/bin/sleep` to `to` and signs the copy ad-hoc: the system binary's platform signature does not
/// survive a copy on every macOS version, and the kernel would kill the process.
fn copy_sleep(to: &Path) {
    fs::copy("/bin/sleep", to).unwrap();
    let status = Command::new("/usr/bin/codesign")
        .args(["--force", "--sign", "-"])
        .arg(to)
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "codesign of the sleep copy failed");
}

/// A tiny legacy-shaped bundle (no copy of Claude) whose `Claude-bin` is `sleep`, so it can be "running".
fn make_light_legacy(env: &Env, file: &str, bundle_id: &str, data_dir: &Path) -> PathBuf {
    let app = env.apps.join(file);
    let macos = app.join("Contents/MacOS");
    fs::create_dir_all(&macos).unwrap();
    copy_sleep(&macos.join("Claude-bin"));
    fs::write(
        macos.join("Claude"),
        format!(
            "#!/bin/bash\nexec \"$(dirname \"$0\")/Claude-bin\" --user-data-dir=\"{}\" \"$@\"\n",
            data_dir.display()
        ),
    )
    .unwrap();
    let mut dict = plist::Dictionary::new();
    dict.insert("CFBundleIdentifier".into(), bundle_id.into());
    plist::Value::Dictionary(dict)
        .to_file_xml(app.join("Contents/Info.plist"))
        .unwrap();
    app
}

/// Starts `<app>/Contents/MacOS/Claude-bin` (a copy of `sleep` in a temporary folder) so the app counts as
/// running. Returns the child.
fn start_fake_instance(app: &Path) -> std::process::Child {
    let macos = app.join("Contents/MacOS");
    fs::create_dir_all(&macos).unwrap();
    let binary = macos.join("Claude-bin");
    if !binary.exists() {
        copy_sleep(&binary);
    }
    let child = Command::new(&binary).arg("60").spawn().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    child
}

// ---------------------------------------------------------------------------------------------

#[test]
#[ignore = "builds a real instance from the installed Claude app"]
fn create_builds_an_instance_that_list_and_doctor_accept() {
    let env = Env::new();
    let out = env
        .run(&[
            "create",
            "--name",
            "Doppel Cli Test",
            "--preset",
            "blue-white",
            "--badge",
            "T",
            "--claude-config-dir",
            "/tmp/doppel-test-claude-config",
        ])
        .success();
    assert!(
        out.stdout.contains("Created \"Doppel Cli Test\""),
        "{}",
        out.stdout
    );

    let app = env.apps.join("Doppel Cli Test.app");
    assert!(app.is_dir());
    assert!(
        is_mach_o(&app.join("Contents/MacOS/Claude")),
        "the launcher is a Mach-O file"
    );
    assert!(app.join("Contents/MacOS/Claude-bin").is_file());

    let entries = env.list();
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(str_field(entry, "name"), "Doppel Cli Test");
    assert_eq!(str_field(entry, "slug"), "doppel-cli-test");
    assert_eq!(str_field(entry, "status"), "up_to_date");
    assert_eq!(str_field(entry, "built_from_version"), base_version());
    assert_eq!(str_field(entry, "base_version"), base_version());
    assert_eq!(
        str_field(entry, "bundle_id"),
        "com.anthropic.claudefordesktop.doppel.doppel-cli-test"
    );
    assert_eq!(entry["claude_config_dir"], "/tmp/doppel-test-claude-config");
    assert_eq!(entry["update_check"], true);
    assert_eq!(Path::new(str_field(entry, "app_path")), app);

    let table = env.run(&["list"]).success();
    assert!(table.stdout.contains("up to date"), "{}", table.stdout);
    assert!(table.stdout.contains("Doppel Cli Test"));

    // The whole doctor report passes for a freshly built instance (warnings, such as the data directory that
    // does not exist before the first launch, are fine).
    let doctor = env.run(&["doctor", "--json"]);
    assert_eq!(doctor.code, 0, "{}\n{}", doctor.stdout, doctor.stderr);
    let report = doctor.json();
    let checks = report["checks"].as_array().unwrap();
    assert!(checks.iter().all(|c| c["status"] != "fail"), "{report}");
    for name in ["launcher", "signature", "claude-bin requirement", "app"] {
        assert!(
            checks.iter().any(|c| c["scope"] == "Doppel Cli Test"
                && c["name"] == name
                && c["status"] == "pass"),
            "{name} should pass: {report}"
        );
    }
}

#[test]
#[ignore = "builds a real instance from the installed Claude app"]
fn edit_rename_builds_the_new_app_and_trashes_the_old_one() {
    let env = Env::new();
    env.run(&["create", "--name", "Rename Old"]).success();
    let before = env.list().remove(0);

    let out = env
        .run(&["edit", "rename-old", "--name", "Rename New"])
        .success();
    assert!(out.stdout.contains("rebuilt"), "{}", out.stdout);

    assert!(env.apps.join("Rename New.app").is_dir());
    assert!(
        !env.apps.join("Rename Old.app").exists(),
        "the old app is gone from the apps folder"
    );
    assert_eq!(
        env.trashed(),
        ["Rename Old.app"],
        "and was moved to the (replacement) Trash"
    );

    let after = env.list().remove(0);
    assert_eq!(str_field(&after, "name"), "Rename New");
    assert_eq!(str_field(&after, "status"), "up_to_date");
    // Identity is untouched, so login and permissions survive.
    for key in ["id", "slug", "bundle_id", "data_dir"] {
        assert_eq!(before[key], after[key], "{key} must not change on a rename");
    }
    // The renamed app carries the new display name and the same bundle id.
    let dict = plist::Value::from_file(env.apps.join("Rename New.app/Contents/Info.plist"))
        .unwrap()
        .into_dictionary()
        .unwrap();
    assert_eq!(dict["CFBundleDisplayName"].as_string(), Some("Rename New"));
    assert_eq!(
        dict["CFBundleIdentifier"].as_string(),
        before["bundle_id"].as_str()
    );
    assert_eq!(env.run(&["doctor"]).code, 0);
}

#[test]
#[ignore = "builds a real instance from the installed Claude app"]
fn edit_icon_rebuilds_but_toggling_update_check_does_not() {
    let env = Env::new();
    env.run(&["create", "--name", "Icon Test", "--preset", "white-orange"])
        .success();
    let app = env.apps.join("Icon Test.app");
    let icon_before = icon_bytes(&app);
    let inode_before = fs::metadata(&app).unwrap().ino();

    // The update check lives only in the store: no rebuild, same app folder.
    let out = env
        .run(&["edit", "icon-test", "--update-check", "off"])
        .success();
    assert!(out.stdout.contains("no rebuild"), "{}", out.stdout);
    assert_eq!(
        fs::metadata(&app).unwrap().ino(),
        inode_before,
        "the app was not rebuilt"
    );
    assert_eq!(icon_bytes(&app), icon_before);
    assert_eq!(env.list()[0]["update_check"], false);
    env.run(&["edit", "icon-test", "--update-check", "on"])
        .success();
    assert_eq!(env.list()[0]["update_check"], true);

    // A new icon rebuilds the app in place.
    let out = env
        .run(&[
            "edit",
            "icon-test",
            "--preset",
            "teal-white",
            "--badge",
            "I",
        ])
        .success();
    assert!(out.stdout.contains("rebuilt"), "{}", out.stdout);
    assert_ne!(
        fs::metadata(&app).unwrap().ino(),
        inode_before,
        "the app was rebuilt"
    );
    assert_ne!(icon_bytes(&app), icon_before, "the icon changed");
    assert_eq!(str_field(&env.list()[0], "status"), "up_to_date");
    assert_eq!(
        env.trashed().len(),
        1,
        "the previous build went to the Trash"
    );
}

#[test]
#[ignore = "builds a real instance from the installed Claude app"]
fn the_launcher_contract_rebuild_launch_flow_runs_without_opening_an_app() {
    let env = Env::new();
    env.run(&["create", "--name", "Contract Test"]).success();
    let app = env.apps.join("Contract Test.app");
    let instance = env.store().find("contract-test").unwrap();
    let id = instance.id.to_string();

    // Pretend Claude was updated since the build: the instance is outdated and an old version was skipped.
    env.store()
        .update(instance.id, |i| {
            i.built_from_version = Some(Version::parse("0.0.1").unwrap());
            i.skipped_version = Some(Version::parse("0.0.2").unwrap());
            Ok(())
        })
        .unwrap();
    assert_eq!(str_field(&env.list()[0], "status"), "outdated");

    // The real launcher of the instance (run in its dry-run mode: nothing is spawned or exec'd) decides to
    // update and prints the command it would start.
    let launcher_run = Command::new(app.join("Contents/MacOS/Claude"))
        .env_clear()
        .env("HOME", std::env::var_os("HOME").unwrap())
        .env("DOPPEL_HOME", &env.home)
        .env("DOPPEL_DRY_RUN", "1")
        .env("DOPPEL_TEST_NO_UI", "1")
        .env("DOPPEL_DIALOG_ANSWER", "update")
        .env("DOPPEL_CLI", DOPPEL)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let launcher_out = String::from_utf8_lossy(&launcher_run.stdout).into_owned();
    assert!(
        launcher_out.contains("decision=prompt-update"),
        "{launcher_out}"
    );
    let spawn = launcher_out
        .lines()
        .find_map(|line| line.strip_prefix("spawn="))
        .unwrap_or_else(|| panic!("no spawn line in {launcher_out}"));
    assert_eq!(spawn, format!("{DOPPEL} rebuild {id} --launch"));

    // Run exactly that command (as the launcher would: no terminal, here with the dry-run switch).
    let args: Vec<&str> = spawn.split_whitespace().skip(1).collect();
    let out = env.run(&args).success();
    assert!(
        out.stdout
            .contains(&format!("dry-run: launch {}", app.display())),
        "{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("dry-run: notify"),
        "a run without a terminal posts a notification: {}",
        out.stdout
    );
    assert!(
        out.stdout.contains("was updated to Claude"),
        "{}",
        out.stdout
    );

    let entry = env.list().remove(0);
    assert_eq!(str_field(&entry, "status"), "up_to_date");
    assert_eq!(str_field(&entry, "built_from_version"), base_version());
    assert_eq!(
        entry["skipped_version"],
        Value::Null,
        "the skipped version is cleared"
    );

    // Rebuilding an instance that is not outdated is a no-op for `--outdated`.
    let none = env.run(&["rebuild", "--outdated"]).success();
    assert!(
        none.stdout.contains("Nothing to rebuild"),
        "{}",
        none.stdout
    );
}

#[test]
#[ignore = "copies and builds real apps from the installed Claude app"]
fn adopt_imports_a_legacy_wrapper_copy_and_doctor_passes() {
    let env = Env::new();
    let data_dir = env.root.join("legacy-data/Claude-Legacy");
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(data_dir.join("login-marker"), "kept").unwrap();
    let app = make_legacy_copy(
        &env,
        "Claude Legacy Test.app",
        "com.anthropic.claudefordesktop.legacytest",
        &data_dir,
    );
    assert!(
        !is_mach_o(&app.join("Contents/MacOS/Claude")),
        "the fixture starts as a wrapper script"
    );

    let out = env.run(&["adopt", app.to_str().unwrap()]).success();
    assert!(
        out.stdout.contains("Adopted \"Claude Legacy Test\""),
        "{}",
        out.stdout
    );

    // Slug, bundle id, data dir and place are kept; the app now has the launcher.
    let entry = env.list().remove(0);
    assert_eq!(str_field(&entry, "slug"), "legacytest");
    assert_eq!(
        str_field(&entry, "bundle_id"),
        "com.anthropic.claudefordesktop.legacytest"
    );
    assert_eq!(Path::new(str_field(&entry, "data_dir")), data_dir);
    assert_eq!(Path::new(str_field(&entry, "app_path")), app);
    assert_eq!(str_field(&entry, "status"), "up_to_date");
    assert_eq!(entry["icon"]["bg"], "#FAF9F5");
    assert_eq!(entry["icon"]["star"], "#D97757");
    assert!(is_mach_o(&app.join("Contents/MacOS/Claude")));
    assert!(
        data_dir.join("login-marker").is_file(),
        "the data directory is untouched"
    );
    assert_eq!(
        env.trashed().len(),
        1,
        "the old copy went to the (replacement) Trash"
    );

    let doctor = env.run(&["doctor"]);
    assert_eq!(doctor.code, 0, "{}\n{}", doctor.stdout, doctor.stderr);
    assert!(
        doctor.stdout.contains("All checks passed"),
        "{}",
        doctor.stdout
    );
}

#[test]
fn adopt_refuses_a_running_legacy_app_and_leaves_no_trace() {
    // No Claude copy needed: a tiny legacy-shaped bundle whose `Claude-bin` is `sleep`.
    let env = Env::bare();
    if !Path::new(OFFICIAL_APP).is_dir() {
        eprintln!("skipped: the official Claude app is needed to get past the base check");
        return;
    }
    let data_dir = env.root.join("legacy-data/Claude-Running");
    let app = make_light_legacy(
        &env,
        "Claude Running.app",
        "com.anthropic.claudefordesktop.running",
        &data_dir,
    );
    let mut child = start_fake_instance(&app);
    let out = env.run(&["adopt", app.to_str().unwrap()]);
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(out.code, 1, "{}\n{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("is running"), "{}", out.stderr);
    assert!(env.list().is_empty());
    assert!(
        app.join("Contents/MacOS/Claude-bin").is_file(),
        "the app is untouched"
    );
}

#[test]
#[ignore = "builds real instances from the installed Claude app"]
fn delete_moves_the_app_and_the_data_to_the_trash_unless_data_is_kept() {
    let env = Env::new();
    env.run(&["create", "--name", "Delete One"]).success();
    env.run(&["create", "--name", "Delete Two"]).success();
    let entries = env.list();
    let data_dir = |slug: &str| {
        let entry = entries.iter().find(|e| e["slug"] == slug).unwrap();
        PathBuf::from(str_field(entry, "data_dir"))
    };
    let (one, two) = (data_dir("delete-one"), data_dir("delete-two"));
    for dir in [&one, &two] {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("session"), "x").unwrap();
    }

    // Without a terminal and without --yes the command refuses to delete anything.
    let refused = env.run(&["delete", "delete-one"]);
    assert_eq!(refused.code, 1);
    assert!(refused.stderr.contains("--yes"), "{}", refused.stderr);
    assert_eq!(env.list().len(), 2);

    env.run(&["delete", "delete-one", "--yes"]).success();
    assert!(!env.apps.join("Delete One.app").exists());
    assert!(!one.exists(), "the data directory was moved to the Trash");
    assert!(env.trashed().contains(&"Delete One.app".to_owned()));
    assert!(
        env.trashed()
            .contains(&one.file_name().unwrap().to_string_lossy().into_owned())
    );

    let out = env
        .run(&["delete", "delete-two", "--keep-data", "--yes"])
        .success();
    assert!(out.stdout.contains("data kept"), "{}", out.stdout);
    assert!(!env.apps.join("Delete Two.app").exists());
    assert!(two.join("session").is_file(), "the data directory is kept");
    assert!(env.trashed().contains(&"Delete Two.app".to_owned()));
    assert!(env.list().is_empty());
}

#[test]
#[ignore = "builds a real instance from the installed Claude app"]
fn the_maximum_number_of_instances_is_enforced_by_the_cli() {
    let env = Env::new();
    env.run(&["settings", "set", "max-instances", "1"])
        .success();
    env.run(&["create", "--name", "Max One"]).success();
    let out = env.run(&["create", "--name", "Max Two"]);
    assert_eq!(out.code, 1, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stderr.contains("maximum number of instances (1)"),
        "{}",
        out.stderr
    );
    assert_eq!(env.list().len(), 1);
    assert!(!env.apps.join("Max Two.app").exists());
    assert!(!env.data.join("Claude-max-two").exists());
}

#[test]
#[ignore = "builds a real instance from the installed Claude app"]
fn changing_the_config_dir_rebuilds_and_the_launcher_keeps_it_when_the_store_is_unreadable() {
    let env = Env::new();
    env.run(&["create", "--name", "Cfg Test"]).success();
    let app = env.apps.join("Cfg Test.app");
    let inode_before = fs::metadata(&app).unwrap().ino();
    let config_dir = env.root.join("claude-config-new");

    let out = env
        .run(&[
            "edit",
            "cfg-test",
            "--claude-config-dir",
            config_dir.to_str().unwrap(),
        ])
        .success();
    assert!(out.stdout.contains("rebuilt"), "{}", out.stdout);
    assert_ne!(
        fs::metadata(&app).unwrap().ino(),
        inode_before,
        "the app was rebuilt"
    );
    assert_eq!(
        env.list()[0]["claude_config_dir"],
        config_dir.to_str().unwrap()
    );
    // The plist matches the store.
    let dict = plist::Value::from_file(app.join("Contents/Info.plist"))
        .unwrap()
        .into_dictionary()
        .unwrap();
    assert_eq!(
        dict["DoppelClaudeConfigDir"].as_string(),
        config_dir.to_str(),
        "the fallback folder in the app is the new one"
    );

    // With a store that cannot be read, the launcher (dry run, no UI) falls back to the plist: the NEW folder.
    fs::write(env.home.join("instances.json"), "not json").unwrap();
    let launcher_run = Command::new(app.join("Contents/MacOS/Claude"))
        .env_clear()
        .env("HOME", std::env::var_os("HOME").unwrap())
        .env("DOPPEL_HOME", &env.home)
        .env("DOPPEL_DRY_RUN", "1")
        .env("DOPPEL_TEST_NO_UI", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let launcher_out = String::from_utf8_lossy(&launcher_run.stdout).into_owned();
    assert!(
        launcher_out.contains(&format!("env CLAUDE_CONFIG_DIR={}", config_dir.display())),
        "{launcher_out}"
    );
}

#[test]
#[ignore = "builds a real instance from the installed Claude app"]
fn delete_keeping_data_then_restore_brings_back_the_same_identity() {
    let env = Env::new();
    env.run(&["create", "--name", "Restore Me", "--preset", "teal-white"])
        .success();
    let before = env.list().remove(0);
    let bundle_id = str_field(&before, "bundle_id").to_owned();
    let data_dir = PathBuf::from(str_field(&before, "data_dir"));
    fs::create_dir_all(&data_dir).unwrap();
    fs::write(data_dir.join("session"), "login").unwrap();

    let out = env
        .run(&["delete", "restore-me", "--keep-data", "--yes"])
        .success();
    assert!(
        out.stdout
            .contains(&format!("doppel restore {}", str_field(&before, "id"))),
        "{}",
        out.stdout
    );
    assert!(env.list().is_empty());
    assert!(!env.apps.join("Restore Me.app").exists());
    let kept = env.run(&["list", "--kept", "--json"]).success().json();
    assert_eq!(kept.as_array().unwrap().len(), 1, "{kept}");
    assert_eq!(kept[0]["slug"], "restore-me");
    assert_eq!(kept[0]["data_exists"], true);

    env.run(&["restore", "restore-me"]).success();
    assert!(env.apps.join("Restore Me.app").is_dir());
    let after = env.list().remove(0);
    assert_eq!(str_field(&after, "bundle_id"), bundle_id);
    assert_eq!(str_field(&after, "slug"), "restore-me");
    assert_eq!(Path::new(str_field(&after, "data_dir")), data_dir);
    assert_eq!(str_field(&after, "status"), "up_to_date");
    assert_eq!(
        fs::read_to_string(data_dir.join("session")).unwrap(),
        "login",
        "the data was not touched"
    );
    let kept = env.run(&["list", "--kept", "--json"]).success().json();
    assert!(kept.as_array().unwrap().is_empty(), "{kept}");

    let dict = plist::Value::from_file(env.apps.join("Restore Me.app/Contents/Info.plist"))
        .unwrap()
        .into_dictionary()
        .unwrap();
    assert_eq!(
        dict["CFBundleIdentifier"].as_string(),
        Some(bundle_id.as_str())
    );

    // The launcher of the restored app (dry run, no UI) starts Claude on the same data directory.
    let launcher_run = Command::new(env.apps.join("Restore Me.app/Contents/MacOS/Claude"))
        .env_clear()
        .env("HOME", std::env::var_os("HOME").unwrap())
        .env("DOPPEL_HOME", &env.home)
        .env("DOPPEL_DRY_RUN", "1")
        .env("DOPPEL_TEST_NO_UI", "1")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let launcher_out = String::from_utf8_lossy(&launcher_run.stdout).into_owned();
    assert!(
        launcher_out.contains(&format!("--user-data-dir={}", data_dir.display())),
        "{launcher_out}"
    );
    assert_eq!(env.run(&["doctor"]).code, 0);
}

/// Registers an instance, gives it a data folder and deletes it keeping the data, without building anything.
fn kept_without_building(env: &Env, name: &str) -> doppel_core::Instance {
    let instance = env.register(name);
    fs::create_dir_all(&instance.data_dir).unwrap();
    fs::write(instance.data_dir.join("session"), "login").unwrap();
    env.store().remove_keeping_profile(instance.id).unwrap();
    instance
}

#[test]
fn list_kept_shows_deleted_instances_as_a_table_and_as_json() {
    let env = Env::bare();
    let empty = env.run(&["list", "--kept"]).success();
    assert!(
        empty.stdout.contains("No deleted instances"),
        "{}",
        empty.stdout
    );
    assert_eq!(
        env.run(&["list", "--kept", "--json"]).success().json(),
        serde_json::json!([])
    );

    let work = kept_without_building(&env, "Work");
    let play = kept_without_building(&env, "Play");
    fs::remove_dir_all(&play.data_dir).unwrap();

    let table = env.run(&["list", "--kept"]).success();
    assert!(table.stdout.contains("Work"), "{}", table.stdout);
    assert!(table.stdout.contains("DELETED"), "{}", table.stdout);
    assert!(
        table.stdout.contains(&work.id.to_string()),
        "the table shows the ids: {}",
        table.stdout
    );
    assert!(
        table.stdout.contains("data folder missing"),
        "{}",
        table.stdout
    );
    let json = env.run(&["list", "--kept", "--json"]).success().json();
    assert_eq!(json.as_array().unwrap().len(), 2);
    assert_eq!(json[0]["slug"], "work");
    assert_eq!(json[0]["id"], work.id.to_string());
    assert_eq!(json[0]["data_exists"], true);
    assert_eq!(json[1]["slug"], "play");
    assert_eq!(json[1]["data_exists"], false);
    // The regular list does not show them.
    assert!(env.list().is_empty());
}

#[test]
fn forget_drops_the_record_and_never_touches_the_data() {
    let env = Env::bare();
    let work = kept_without_building(&env, "Work");
    kept_without_building(&env, "Play");

    let out = env.run(&["forget", "work"]).success();
    assert!(out.stdout.contains("still at"), "{}", out.stdout);
    assert!(
        work.data_dir.join("session").is_file(),
        "forget never touches files"
    );
    let json = env.run(&["list", "--kept", "--json"]).success().json();
    assert_eq!(json.as_array().unwrap().len(), 1);
    assert_eq!(json[0]["slug"], "play");

    let again = env.run(&["forget", "work"]);
    assert_eq!(again.code, 1);
    assert!(
        again.stderr.contains("no instance matches"),
        "{}",
        again.stderr
    );
    assert_eq!(env.run(&["forget"]).code, 2);
}

#[test]
fn restore_refuses_a_missing_data_folder_unknown_profiles_and_a_missing_claude() {
    let env = Env::bare();
    let missing = env.root.join("nowhere/Claude.app");
    env.run(&[
        "settings",
        "set",
        "base-app-path",
        missing.to_str().unwrap(),
    ])
    .success();
    kept_without_building(&env, "Work");
    // Without Claude Desktop, like `create` and `rebuild`: exit 3 and nothing changes.
    let no_base = env.run(&["restore", "work"]);
    assert_eq!(no_base.code, 3, "{}", no_base.stderr);
    assert_eq!(
        env.run(&["list", "--kept", "--json"])
            .success()
            .json()
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // With a Claude app that exists, the checks that come before building run.
    let fake_base = env.root.join("Claude.app");
    fs::create_dir_all(fake_base.join("Contents/MacOS")).unwrap();
    fs::write(fake_base.join("Contents/MacOS/Claude"), "x").unwrap();
    let mut dict = plist::Dictionary::new();
    dict.insert(
        "CFBundleIdentifier".into(),
        "com.anthropic.claudefordesktop".into(),
    );
    dict.insert("CFBundleShortVersionString".into(), "1.0.0".into());
    plist::Value::Dictionary(dict)
        .to_file_xml(fake_base.join("Contents/Info.plist"))
        .unwrap();
    env.run(&[
        "settings",
        "set",
        "base-app-path",
        fake_base.to_str().unwrap(),
    ])
    .success();

    let unknown = env.run(&["restore", "nope"]);
    assert_eq!(unknown.code, 1);
    assert!(
        unknown.stderr.contains("no instance matches"),
        "{}",
        unknown.stderr
    );

    let gone = env.store().find_kept("work").unwrap();
    fs::remove_dir_all(&gone.data_dir).unwrap();
    let refused = env.run(&["restore", "work"]);
    assert_eq!(refused.code, 1);
    assert!(
        refused
            .stderr
            .contains(&format!("doppel forget {}", gone.id)),
        "{}",
        refused.stderr
    );
    assert!(env.list().is_empty());
    assert_eq!(
        env.run(&["list", "--kept", "--json"])
            .success()
            .json()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    env.run(&["forget", "work"]).success();
    assert_eq!(env.run(&["restore"]).code, 2);
}

#[test]
fn a_missing_base_app_exits_with_code_3_and_the_download_message() {
    let env = Env::bare();
    let missing = env.root.join("nowhere/Claude.app");
    env.run(&[
        "settings",
        "set",
        "base-app-path",
        missing.to_str().unwrap(),
    ])
    .success();
    env.run(&["settings", "set", "signing", "adhoc"]).success();
    let message = "Claude Desktop is not installed. Download it from https://claude.ai/download and run this command again.";

    let create = env.run(&["create", "--name", "Never Built"]);
    assert_eq!(create.code, 3, "{}", create.stderr);
    assert_eq!(create.stderr.trim(), message);
    assert!(env.list().is_empty(), "nothing was added to the store");

    // `rebuild` of an existing (never built) instance.
    env.register("Needs Base");
    let rebuild = env.run(&["rebuild", "needs-base"]);
    assert_eq!(rebuild.code, 3, "{}", rebuild.stderr);
    assert_eq!(rebuild.stderr.trim(), message);

    // `adopt` of a legacy-shaped bundle.
    let data_dir = env.root.join("legacy-data/Claude-Nobase");
    let app = make_light_legacy(
        &env,
        "Claude Nobase.app",
        "com.anthropic.claudefordesktop.nobase",
        &data_dir,
    );
    let adopt = env.run(&["adopt", app.to_str().unwrap()]);
    assert_eq!(adopt.code, 3, "{}", adopt.stderr);
    assert_eq!(adopt.stderr.trim(), message);
    assert_eq!(
        env.list().len(),
        1,
        "only the registered instance is in the store"
    );

    // `doctor` reports it as a failed check instead.
    let doctor = env.run(&["doctor"]);
    assert_eq!(doctor.code, 1);
    assert!(
        doctor.stdout.contains("https://claude.ai/download"),
        "{}",
        doctor.stdout
    );
}

#[test]
fn a_failed_update_reopens_the_old_instance_with_the_update_prompt_bypassed() {
    let env = Env::bare();
    // No base app, so the rebuild fails before building anything (no signing, no real app).
    let missing = env.root.join("nowhere/Claude.app");
    env.run(&[
        "settings",
        "set",
        "base-app-path",
        missing.to_str().unwrap(),
    ])
    .success();
    let work = env.register("Work");
    fs::create_dir_all(&work.app_path).unwrap();

    let out = env.run(&["rebuild", "work", "--launch"]);
    assert_eq!(out.code, 3, "{}\n{}", out.stdout, out.stderr);
    assert!(
        out.stdout.contains(&format!(
            "dry-run: launch {} env DOPPEL_SKIP_UPDATE_CHECK=1",
            work.app_path.display()
        )),
        "the old launcher must not offer the same update again: {}",
        out.stdout
    );

    // Opening an instance normally (`doppel open`) does not bypass anything.
    let open = env.run(&["open", "work"]).success();
    assert_eq!(
        open.stdout.trim(),
        format!("dry-run: launch {}", work.app_path.display())
    );
}

#[test]
fn open_quit_and_login_only_print_in_dry_run_and_login_confirms_before_quitting() {
    let env = Env::bare();
    let work = env.register("Work");
    let other = env.register("Other");

    let open = env.run(&["open", "work"]).success();
    assert_eq!(
        open.stdout.trim(),
        format!("dry-run: launch {}", work.app_path.display())
    );
    let quit = env.run(&["quit", "Work"]).success();
    assert_eq!(
        quit.stdout.trim(),
        format!("dry-run: quit {}", work.app_path.display())
    );
    assert_eq!(env.run(&["open", "nope"]).code, 1);

    // Another instance is running: `login work` must ask before quitting it.
    let mut child = start_fake_instance(&other.app_path);
    let no_yes = env.run(&["login", "work"]);
    assert_eq!(no_yes.code, 1, "{}\n{}", no_yes.stdout, no_yes.stderr);
    assert!(
        no_yes.stdout.contains("- Other"),
        "the plan lists what would be quit: {}",
        no_yes.stdout
    );
    assert!(no_yes.stderr.contains("--yes"), "{}", no_yes.stderr);
    assert!(
        !no_yes.stdout.contains("dry-run: quit"),
        "nothing is quit without a yes: {}",
        no_yes.stdout
    );
    assert!(!no_yes.stdout.contains("dry-run: launch"));

    let yes = env.run(&["login", "work", "--yes"]).success();
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(
        yes.stdout
            .contains(&format!("dry-run: quit {}", other.app_path.display())),
        "{}",
        yes.stdout
    );
    let quit_at = yes.stdout.find("dry-run: quit").unwrap();
    let launch_at = yes
        .stdout
        .find(&format!("dry-run: launch {}", work.app_path.display()))
        .unwrap_or_else(|| panic!("{}", yes.stdout));
    assert!(
        quit_at < launch_at,
        "quit first, then open only the chosen instance"
    );
    assert!(
        yes.stdout.contains("open the other Claude apps again"),
        "{}",
        yes.stdout
    );
}

#[test]
fn settings_round_trip_through_the_binary() {
    let env = Env::bare();
    let get = env.run(&["settings", "get", "--json"]).success().json();
    assert_eq!(get["signing"], "doppel-local");
    assert_eq!(get["max_instances"], 10);
    env.run(&["settings", "set", "max-instances", "4"])
        .success();
    env.run(&["settings", "set", "default-update-check", "off"])
        .success();
    env.run(&["settings", "set", "check-app-updates", "off"])
        .success();
    env.run(&["settings", "set", "signing", "identity:Some Name"])
        .success();
    let get = env.run(&["settings", "get", "--json"]).success().json();
    assert_eq!(get["max_instances"], 4);
    assert_eq!(get["default_update_check"], false);
    assert_eq!(get["check_app_updates"], false);
    assert_eq!(get["signing"], "identity:Some Name");
    assert_eq!(env.run(&["settings", "set", "max-instances", "99"]).code, 1);
    assert_eq!(env.run(&["settings", "set", "nope", "1"]).code, 1);
    // Usage errors exit with 2.
    assert_eq!(env.run(&["settings", "set"]).code, 2);
    assert_eq!(env.run(&["frobnicate"]).code, 2);
}

#[test]
fn signing_status_use_and_a_dry_run_setup_work_through_the_binary() {
    let env = Env::bare();
    // `status` only reads (the keychain search list and the certificate), so it is safe on any machine.
    let status = env.run(&["signing", "status", "--json"]).success().json();
    assert_eq!(status["setting"], "doppel-local");
    assert!(status["local"]["state"].is_string(), "{status}");
    assert!(status["identities"].is_array());
    assert!(status["ready"].is_boolean());
    assert!(
        env.run(&["signing", "status"])
            .success()
            .stdout
            .contains("Doppel Local Signing")
    );

    // `use` is an alias of `settings set signing`, and ad-hoc warns.
    let used = env.run(&["signing", "use", "adhoc"]).success();
    assert!(used.stdout.contains("adhoc"), "{}", used.stdout);
    assert!(used.stderr.contains("last resort"), "{}", used.stderr);
    let get = env.run(&["settings", "get", "--json"]).success().json();
    assert_eq!(get["signing"], "adhoc");
    env.run(&["signing", "use", "doppel-local"]).success();
    assert_eq!(env.run(&["signing", "use", "bogus"]).code, 1);

    // A dry-run setup never creates anything: it either says it is ready or prints what it would do.
    let setup = env.run(&["--dry-run", "signing", "setup", "--yes"]);
    assert_eq!(setup.code, 0, "{}\n{}", setup.stdout, setup.stderr);
    assert_eq!(env.run(&["signing"]).code, 2);
}

#[test]
fn doctor_reads_native_messaging_hosts_without_touching_them() {
    let env = Env::bare();
    env.run(&["settings", "set", "signing", "adhoc"]).success();
    let instance = env.register("Chrome Test");
    let folder = env.data.join("Google/Chrome/NativeMessagingHosts");
    fs::create_dir_all(&folder).unwrap();
    let manifest = folder.join("com.anthropic.claude_browser_extension.json");
    fs::write(
        &manifest,
        format!(
            "{{\"name\":\"com.anthropic.claude_browser_extension\",\"path\":\"{}/Contents/Helpers/chrome-native-host\",\"type\":\"stdio\"}}",
            instance.app_path.display()
        ),
    )
    .unwrap();
    let before = fs::read(&manifest).unwrap();

    let report = env.run(&["doctor", "--json"]).json();
    let hosts = report["native_hosts"].as_array().unwrap();
    assert_eq!(hosts.len(), 1, "{report}");
    assert_eq!(hosts[0]["browser"], "Google Chrome");
    assert_eq!(hosts[0]["kind"], "instance");
    assert_eq!(hosts[0]["instance"], "Chrome Test");
    assert_eq!(hosts[0]["app_exists"], false);
    assert_eq!(
        fs::read(&manifest).unwrap(),
        before,
        "the manifest is only read"
    );
}
