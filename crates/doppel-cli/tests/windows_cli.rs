//! The `doppel` binary on Windows, from creating an instance to deleting it. Everything is below a temporary folder
//! (`DOPPEL_TEST_ROOT`): the package, the Start menu, the data folders and the Recycle Bin.
#![cfg(windows)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

use serde_json::Value;

struct Env {
    _tmp: tempfile::TempDir,
    root: PathBuf,
}

impl Env {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = doppel_core::paths::resolve(tmp.path());
        let env = Self { _tmp: tmp, root };
        env.install_claude("1.0.0.0");
        fs::write(env.root.join("launcher.exe"), "launcher").unwrap();
        env
    }

    fn install_claude(&self, version: &str) {
        let packages = self.root.join("WindowsApps");
        let _ = fs::remove_dir_all(&packages);
        let assets = packages
            .join(format!("Claude_{version}_x64__pzs8sxrjxfjjc"))
            .join("assets");
        fs::create_dir_all(&assets).unwrap();
        let icon = doppel_icons::RgbaImage::from_pixel(
            32,
            32,
            doppel_icons::RgbaImage::new(1, 1)
                .get_pixel(0, 0)
                .to_owned(),
        );
        let png = doppel_icons::to_png(&icon, 256).unwrap();
        fs::write(assets.join("Square44x44Logo.targetsize-256.png"), png).unwrap();
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_doppel"));
        command
            .args(args)
            .env_remove("DOPPEL_APPS_DIR")
            .env_remove("DOPPEL_DATA_ROOT")
            .env("DOPPEL_TEST_ROOT", &self.root)
            .env("DOPPEL_HOME", self.root.join("home"))
            .env("DOPPEL_LAUNCHER", self.root.join("launcher.exe"))
            .env("DOPPEL_DRY_RUN", "1")
            .env("DOPPEL_TEST_NO_UI", "1");
        command
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.run(args);
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        assert!(
            output.status.success(),
            "{args:?}: {} {}",
            text(&output.stdout),
            text(&output.stderr)
        );
        text(&output.stdout)
    }

    fn fails(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(!output.status.success(), "{args:?}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.ok(args)).unwrap()
    }

    fn shortcuts(&self) -> Vec<String> {
        let folder = self
            .root
            .join(r"Roaming\Microsoft\Windows\Start Menu\Programs\Claude Instances");
        let mut names: Vec<String> = fs::read_dir(folder)
            .into_iter()
            .flatten()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    fn data(&self, slug: &str) -> PathBuf {
        self.root.join(format!(r"Local\Claude-Data\Doppel-{slug}"))
    }
}

#[test]
fn an_instance_lives_from_create_to_delete() {
    let env = Env::new();
    env.ok(&[
        "create",
        "--name",
        "Work",
        "--preset",
        "blue-white",
        "--badge",
        "W",
    ]);
    env.ok(&["create", "--name", "Home"]);
    assert_eq!(env.shortcuts(), ["Home.lnk", "Work.lnk"]);

    // Claude updates: nothing becomes outdated, nothing is rebuilt.
    env.install_claude("2.0.0.0");
    let list = env.json(&["list", "--json"]);
    let text = list.to_string();
    assert!(text.contains("Work") && text.contains("Home"), "{text}");
    assert!(!text.contains("\"outdated\""), "{text}");
    env.ok(&["rebuild", "--outdated"]);

    // A rename, also one of letter case only, leaves one shortcut.
    env.ok(&["edit", "work", "--name", "Office"]);
    env.ok(&["edit", "work", "--name", "OFFICE"]);
    assert_eq!(env.shortcuts(), ["Home.lnk", "OFFICE.lnk"]);

    // A lost shortcut is found by the doctor and repaired.
    let doctor = |env: &Env| String::from_utf8_lossy(&env.run(&["doctor"]).stdout).into_owned();
    fs::remove_dir_all(env.root.join("Roaming")).unwrap();
    assert!(doctor(&env).contains("does not exist; run `doppel rebuild"));
    env.ok(&["rebuild", "--all"]);
    assert_eq!(env.shortcuts(), ["Home.lnk", "OFFICE.lnk"]);
    assert!(!doctor(&env).contains("does not exist; run"));

    // Kept data comes back; the rest goes to the Recycle Bin.
    for slug in ["work", "home"] {
        fs::create_dir_all(env.data(slug)).unwrap();
    }
    env.ok(&["delete", "home", "--keep-data", "--yes"]);
    assert!(env.data("home").is_dir());
    env.ok(&["restore", "home"]);
    env.ok(&["delete", "work", "--yes"]);
    assert!(!env.data("work").exists());
    assert!(env.root.join(r"recycled\Doppel-work").is_dir());
    assert_eq!(env.shortcuts(), ["Home.lnk"]);
}

#[test]
fn a_sign_in_link_is_read_from_standard_input_and_never_printed() {
    use std::io::Write;
    let env = Env::new();
    env.ok(&["create", "--name", "Work"]);
    for (link, taken) in [
        ("claude://login?code=SECRET", true),
        ("https://SECRET", false),
    ] {
        let mut child = env
            .command(&["login", "work", "--paste"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(link.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.success(), taken, "{output:?}");
        for text in [&output.stdout, &output.stderr] {
            assert!(!String::from_utf8_lossy(text).contains("SECRET"));
        }
    }
}

#[test]
fn what_does_not_apply_says_so() {
    let env = Env::new();
    let app = env.root.join("X.app");
    let error = env.fails(&["adopt", app.to_str().unwrap()]);
    assert!(error.contains("importing a hand-made copy"), "{error}");
    fs::remove_dir_all(env.root.join("WindowsApps")).unwrap();
    env.fails(&["create", "--name", "Work"]);
    assert!(env.shortcuts().is_empty());
}

#[test]
fn a_reserved_name_is_refused() {
    let env = Env::new();
    for name in ["CON", "a:b", "Work.", "Claude"] {
        env.fails(&["create", "--name", name]);
    }
    assert!(env.shortcuts().is_empty());
}
