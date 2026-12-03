//! End-to-end test of the Windows launcher: a package folder whose `Claude.exe` is this very program, which then only
//! writes down how it was started and holds its profile like Chromium does. Everything is below a temporary folder
//! (`DOPPEL_TEST_ROOT`), and no real Claude is ever started.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    if std::env::var_os(imp::FAKE).is_some() {
        imp::play_claude();
    } else {
        imp::test();
        println!("windows_launch: ok");
    }
}

#[cfg(windows)]
mod imp {
    use std::fs;
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::time::{Duration, Instant};

    use doppel_core::{IconSpec, Instance, NewInstance, Placement, Platform, Store};
    use doppel_platform::windows::WindowsPlatform;

    /// Set for the launcher, which hands it to Claude: the folder the fake writes to.
    pub const FAKE: &str = "FAKE_CLAUDE_DIR";
    const LIMIT: Duration = Duration::from_secs(20);

    /// Records the start, then runs until the file `stop` appears (or the time is up, so nothing is left behind).
    pub fn play_claude() {
        let dir = PathBuf::from(std::env::var_os(FAKE).unwrap());
        let args: Vec<String> = std::env::args().skip(1).collect();
        let data = args[0].strip_prefix("--user-data-dir=").unwrap();
        fs::create_dir_all(data).unwrap();
        let lock = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .share_mode(1)
            .open(Path::new(data).join("lockfile"))
            .unwrap();
        let env = |name: &str| std::env::var(name).unwrap_or_default();
        let mut report = args;
        report.push(format!("config={}", env("CLAUDE_CONFIG_DIR")));
        let leaked = ["NODE_OPTIONS", "ELECTRON_RUN_AS_NODE", "DOPPEL_HOME"].map(env);
        report.push(format!("leaked={}", leaked.concat()));
        fs::write(dir.join("report.tmp"), report.join("\n")).unwrap();
        fs::rename(dir.join("report.tmp"), dir.join("report")).unwrap();
        wait(|| dir.join("stop").exists());
        drop(lock);
    }

    fn wait(done: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        while start.elapsed() < LIMIT {
            if done() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    struct Env {
        _tmp: tempfile::TempDir,
        root: PathBuf,
        instance: Instance,
        platform: WindowsPlatform,
    }

    fn env() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let root = doppel_core::paths::resolve(tmp.path());
        let app = root.join(r"WindowsApps\Claude_1.2.3.0_x64__pzs8sxrjxfjjc\app");
        fs::create_dir_all(&app).unwrap();
        fs::copy(std::env::current_exe().unwrap(), app.join("Claude.exe")).unwrap();
        let platform = WindowsPlatform::for_tests(&root);
        let instance = Store::in_dir(root.join("home"))
            .add(NewInstance {
                name: "Work".to_owned(),
                icon: IconSpec::default(),
                update_check: None,
                claude_config_dir: Some(root.join("claude config")),
                placement: Placement::Derived {
                    app_path: root.join("Work.lnk"),
                    data: platform.data_layout(&root),
                },
            })
            .unwrap();
        Env {
            _tmp: tmp,
            root,
            instance,
            platform,
        }
    }

    impl Env {
        fn launcher(&self, args: &[&str]) -> Command {
            let mut command = Command::new(env!("CARGO_BIN_EXE_doppel-launcher"));
            command
                .args(args)
                .env("DOPPEL_TEST_ROOT", &self.root)
                .env("DOPPEL_HOME", self.root.join("home"))
                .env("DOPPEL_TEST_NO_UI", "1")
                .env("NODE_OPTIONS", "--inspect")
                .env("ELECTRON_RUN_AS_NODE", "1")
                .env(FAKE, &self.root);
            command
        }

        fn report(&self) -> Vec<String> {
            let path = self.root.join("report");
            assert!(wait(|| path.exists()), "the fake Claude never started");
            let text = fs::read_to_string(path).unwrap();
            text.lines().map(str::to_owned).collect()
        }
    }

    fn stderr(output: &Output) -> String {
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    pub fn test() {
        opens_the_instance_on_its_own_data_folder();
        refuses_an_unknown_instance();
        a_dry_run_starts_nothing();
    }

    fn opens_the_instance_on_its_own_data_folder() {
        let env = env();
        let id = env.instance.id.to_string();
        let extra = ["--flag", "--user-data-dir=elsewhere", "--", "a b"];
        let mut args = vec!["--instance", id.as_str()];
        args.extend(extra);
        let mut child = env.launcher(&args).spawn().unwrap();
        let data = env.instance.data_dir.display();
        let config = env.root.join("claude config");
        assert_eq!(
            env.report(),
            [
                format!("--user-data-dir={data}"),
                "--flag".to_owned(),
                "--".to_owned(),
                "a b".to_owned(),
                format!("config={}", config.display()),
                "leaked=".to_owned(),
            ]
        );
        assert!(env.platform.is_running(&env.instance).unwrap());
        assert_eq!(env.platform.processes(&env.instance).len(), 1);
        // It stays with the instance.
        std::thread::sleep(Duration::from_millis(500));
        assert!(child.try_wait().unwrap().is_none());
        fs::write(env.root.join("stop"), "").unwrap();
        assert!(wait(|| !env.platform.is_running(&env.instance).unwrap()));
        assert!(wait(|| env.platform.processes(&env.instance).is_empty()));
        assert!(child.wait().unwrap().success());
    }

    fn refuses_an_unknown_instance() {
        let env = env();
        let unknown = "00000000-0000-4000-8000-000000000000";
        for args in [
            vec!["--instance", unknown],
            vec![],
            vec!["--user-data-dir=x"],
        ] {
            let output = env.launcher(&args).output().unwrap();
            assert!(!output.status.success(), "{args:?}");
            assert!(!stderr(&output).is_empty(), "{args:?}");
        }
        assert!(!env.root.join("report").exists());
    }

    fn a_dry_run_starts_nothing() {
        let env = env();
        let id = env.instance.id.to_string();
        let output = env
            .launcher(&["--instance", &id])
            .env("DOPPEL_DRY_RUN", "1")
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let data = env.instance.data_dir.display().to_string();
        assert!(text.contains(&data), "{text} {}", stderr(&output));
        assert!(!env.root.join("report").exists());
    }
}
