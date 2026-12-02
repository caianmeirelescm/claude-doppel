//! End-to-end tests of the launcher in dry-run mode against a fake layout in a temp dir:
//! a fake official `Claude.app` (only its Info.plist), a fake instance bundle that contains the freshly
//! compiled launcher as `Contents/MacOS/Claude` plus a fake `Claude-bin`, and a store in `DOPPEL_HOME`.
//! Nothing outside the temp dir is touched and no real Claude is ever started.
#![cfg(target_os = "macos")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use doppel_core::{IconSpec, NewInstance, Placement, Store, Version};
use tempfile::TempDir;

const ID_KEY: &str = "DoppelInstanceId";
const DATA_DIR_KEY: &str = "DoppelDataDir";

/// Knobs of one scenario; the defaults describe an outdated instance with the toggle on.
struct Scenario {
    base_version: Option<&'static str>,
    built_from: &'static str,
    update_check: bool,
    skipped: Option<&'static str>,
    config_dir: Option<&'static str>,
    /// Whether the instance is registered in the store.
    registered: bool,
    /// `DoppelDataDir` written to the bundle's Info.plist.
    plist_data_dir: bool,
}

impl Default for Scenario {
    fn default() -> Self {
        Self {
            base_version: Some("7.2.0"),
            built_from: "7.1.0",
            update_check: true,
            skipped: None,
            config_dir: None,
            registered: true,
            plist_data_dir: false,
        }
    }
}

struct Fixture {
    _tmp: TempDir,
    root: PathBuf,
    home: PathBuf,
    base_app: PathBuf,
    launcher: PathBuf,
    claude_bin: PathBuf,
    data_dir: PathBuf,
    instance_id: String,
}

fn write_plist(path: &Path, entries: &[(&str, &str)]) {
    let mut dict = plist::Dictionary::new();
    for (key, value) in entries {
        dict.insert((*key).to_owned(), plist::Value::String((*value).to_owned()));
    }
    plist::Value::Dictionary(dict).to_file_xml(path).unwrap();
}

impl Fixture {
    fn new(scenario: &Scenario) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        // `current_exe` reports the canonical path (`/private/var/...` on macOS), so build on that.
        let root = tmp.path().canonicalize().unwrap();
        let home = root.join("doppel-home");
        let data_dir = root.join("data").join("Claude-work");
        let base_app = root.join("Claude.app");
        let bundle = root.join("Work.app");
        let macos = bundle.join("Contents/MacOS");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(base_app.join("Contents")).unwrap();
        fs::create_dir_all(&macos).unwrap();

        if let Some(version) = scenario.base_version {
            write_plist(
                &base_app.join("Contents/Info.plist"),
                &[("CFBundleShortVersionString", version)],
            );
        }

        let launcher = macos.join("Claude");
        fs::copy(env!("CARGO_BIN_EXE_doppel-launcher"), &launcher).unwrap();
        let claude_bin = macos.join("Claude-bin");
        fs::write(&claude_bin, "#!/bin/sh\nexit 0\n").unwrap();

        let store = Store::in_dir(&home);
        let instance_id = if scenario.registered {
            let instance = store
                .add(NewInstance {
                    name: "Work".to_owned(),
                    icon: IconSpec::default(),
                    update_check: Some(scenario.update_check),
                    claude_config_dir: scenario.config_dir.map(|dir| root.join(dir)),
                    placement: Placement::Adopted {
                        slug: "work".to_owned(),
                        bundle_id: "com.anthropic.claudefordesktop.doppel.work".to_owned(),
                        app_path: bundle.clone(),
                        data_dir: data_dir.clone(),
                    },
                })
                .unwrap();
            store
                .update(instance.id, |i| {
                    i.built_from_version = Some(Version::parse(scenario.built_from)?);
                    i.skipped_version = scenario.skipped.map(Version::parse).transpose()?;
                    Ok(())
                })
                .unwrap();
            instance.id.to_string()
        } else {
            "5b9f7f0e-2f0c-4a53-9d3b-0d6a1f0c1111".to_owned()
        };

        let mut entries = vec![(ID_KEY, instance_id.as_str())];
        let plist_dir = data_dir.display().to_string();
        if scenario.plist_data_dir {
            entries.push((DATA_DIR_KEY, plist_dir.as_str()));
        }
        write_plist(&bundle.join("Contents/Info.plist"), &entries);

        Self {
            _tmp: tmp,
            root,
            home,
            base_app,
            launcher,
            claude_bin,
            data_dir,
            instance_id,
        }
    }

    /// Runs the launcher in dry-run mode.
    fn run(&self, answer: Option<&str>, args: &[&str]) -> Output {
        let mut command = Command::new(&self.launcher);
        command
            .args(args)
            .env_clear()
            .env("HOME", &self.root)
            .env("PATH", "/nonexistent")
            .env("DOPPEL_HOME", &self.home)
            .env("DOPPEL_BASE_APP", &self.base_app)
            .env("DOPPEL_DRY_RUN", "1");
        if let Some(answer) = answer {
            command.env("DOPPEL_DIALOG_ANSWER", answer);
        }
        command.output().unwrap()
    }

    fn exec_line(&self, extra_args: &str) -> String {
        format!(
            "exec={} --user-data-dir={}{}",
            self.claude_bin.display(),
            self.data_dir.display(),
            extra_args
        )
    }

    fn stored(&self) -> doppel_core::Instance {
        Store::in_dir(&self.home).find(&self.instance_id).unwrap()
    }
}

fn lines(output: &Output) -> Vec<String> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_up_to_date_launches_with_user_data_dir() {
    let fx = Fixture::new(&Scenario {
        built_from: "7.2.0",
        ..Scenario::default()
    });
    let out = fx.run(None, &[]);
    assert!(out.status.success());
    assert_eq!(
        lines(&out),
        ["decision=launch".to_owned(), fx.exec_line("")]
    );
}

#[test]
fn b_outdated_and_later_prompts_then_launches() {
    let fx = Fixture::new(&Scenario::default());
    let out = fx.run(Some("later"), &[]);
    assert!(out.status.success());
    assert_eq!(
        lines(&out),
        [
            "decision=prompt-update".to_owned(),
            "answer=later".to_owned(),
            fx.exec_line("")
        ]
    );
    assert_eq!(fx.stored().skipped_version, None);
}

#[test]
fn c_skip_records_the_version_and_launches() {
    let fx = Fixture::new(&Scenario::default());
    let out = fx.run(Some("skip"), &[]);
    assert!(out.status.success());
    assert_eq!(
        lines(&out),
        [
            "decision=prompt-update".to_owned(),
            "answer=skip".to_owned(),
            fx.exec_line("")
        ]
    );
    assert_eq!(
        fx.stored().skipped_version,
        Some(Version::parse("7.2.0").unwrap())
    );
    // The next launch no longer asks.
    let again = fx.run(Some("later"), &[]);
    assert_eq!(
        lines(&again),
        ["decision=launch".to_owned(), fx.exec_line("")]
    );
}

#[test]
fn d_update_spawns_the_cli_and_does_not_exec() {
    let fx = Fixture::new(&Scenario::default());
    let cli = fx.root.join("fake-doppel");
    fs::write(&cli, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();

    let mut command = Command::new(&fx.launcher);
    let out = command
        .env_clear()
        .env("PATH", "/nonexistent")
        .env("DOPPEL_HOME", &fx.home)
        .env("DOPPEL_BASE_APP", &fx.base_app)
        .env("DOPPEL_DRY_RUN", "1")
        .env("DOPPEL_DIALOG_ANSWER", "update")
        .env("DOPPEL_CLI", &cli)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        lines(&out),
        [
            "decision=prompt-update".to_owned(),
            "answer=update".to_owned(),
            format!(
                "spawn={} rebuild {} --launch",
                cli.display(),
                fx.instance_id
            ),
        ]
    );
}

#[test]
fn e_toggle_off_does_not_prompt() {
    let fx = Fixture::new(&Scenario {
        update_check: false,
        ..Scenario::default()
    });
    let out = fx.run(Some("update"), &[]);
    assert_eq!(
        lines(&out),
        ["decision=launch".to_owned(), fx.exec_line("")]
    );
}

#[test]
fn f_skipped_version_equal_to_base_does_not_prompt() {
    let fx = Fixture::new(&Scenario {
        skipped: Some("7.2.0"),
        ..Scenario::default()
    });
    let out = fx.run(Some("update"), &[]);
    assert_eq!(
        lines(&out),
        ["decision=launch".to_owned(), fx.exec_line("")]
    );
}

#[test]
fn f2_a_newer_version_than_the_skipped_one_prompts_again() {
    let fx = Fixture::new(&Scenario {
        skipped: Some("7.1.5"),
        ..Scenario::default()
    });
    let out = fx.run(Some("later"), &[]);
    assert_eq!(lines(&out)[0], "decision=prompt-update");
}

#[test]
fn g_unregistered_instance_uses_the_plist_data_dir() {
    let fx = Fixture::new(&Scenario {
        registered: false,
        plist_data_dir: true,
        ..Scenario::default()
    });
    let out = fx.run(Some("update"), &[]);
    assert!(out.status.success());
    assert_eq!(
        lines(&out),
        ["decision=launch".to_owned(), fx.exec_line("")]
    );
}

#[test]
fn h_unregistered_without_plist_data_dir_fails_and_never_execs() {
    let fx = Fixture::new(&Scenario {
        registered: false,
        ..Scenario::default()
    });
    let out = fx.run(None, &[]);
    assert!(!out.status.success());
    let stdout = lines(&out);
    assert_eq!(stdout, ["decision=unregistered".to_owned()]);
    assert!(stdout.iter().all(|line| !line.starts_with("exec=")));
    assert!(String::from_utf8_lossy(&out.stderr).contains("not registered"));
}

#[test]
fn i_claude_config_dir_is_exported() {
    let fx = Fixture::new(&Scenario {
        built_from: "7.2.0",
        config_dir: Some(".claude-work"),
        ..Scenario::default()
    });
    let out = fx.run(None, &[]);
    assert_eq!(
        lines(&out),
        [
            "decision=launch".to_owned(),
            format!(
                "env CLAUDE_CONFIG_DIR={}",
                fx.root.join(".claude-work").display()
            ),
            fx.exec_line(""),
        ]
    );
}

#[test]
fn j_original_arguments_are_forwarded_after_user_data_dir() {
    let fx = Fixture::new(&Scenario {
        built_from: "7.2.0",
        ..Scenario::default()
    });
    let out = fx.run(None, &["claude://login/callback?x=1", "-psn_0_12345"]);
    assert_eq!(
        lines(&out),
        [
            "decision=launch".to_owned(),
            fx.exec_line(" claude://login/callback?x=1 -psn_0_12345")
        ]
    );
}

#[test]
fn missing_base_app_just_launches() {
    let fx = Fixture::new(&Scenario {
        base_version: None,
        ..Scenario::default()
    });
    let out = fx.run(Some("update"), &[]);
    assert_eq!(
        lines(&out),
        ["decision=launch".to_owned(), fx.exec_line("")]
    );
}

#[test]
fn missing_store_file_with_plist_data_dir_just_launches() {
    let fx = Fixture::new(&Scenario {
        registered: false,
        plist_data_dir: true,
        ..Scenario::default()
    });
    fs::remove_dir_all(&fx.home).unwrap();
    let out = fx.run(Some("update"), &[]);
    assert_eq!(
        lines(&out),
        ["decision=launch".to_owned(), fx.exec_line("")]
    );
}

#[test]
fn live_singleton_lock_skips_the_update_check() {
    let fx = Fixture::new(&Scenario::default());
    fs::create_dir_all(&fx.data_dir).unwrap();
    std::os::unix::fs::symlink(
        format!("some-host-{}", std::process::id()),
        fx.data_dir.join("SingletonLock"),
    )
    .unwrap();
    let out = fx.run(Some("update"), &[]);
    assert_eq!(
        lines(&out),
        ["decision=already-running".to_owned(), fx.exec_line("")]
    );
}

#[test]
fn stale_singleton_lock_does_not_skip_the_update_check() {
    let fx = Fixture::new(&Scenario::default());
    fs::create_dir_all(&fx.data_dir).unwrap();
    std::os::unix::fs::symlink("some-host-2147483646", fx.data_dir.join("SingletonLock")).unwrap();
    let out = fx.run(Some("later"), &[]);
    assert_eq!(lines(&out)[0], "decision=prompt-update");
}

#[test]
fn launcher_never_execs_without_user_data_dir() {
    // Every scenario that prints an exec line includes the flag.
    for scenario in [
        Scenario::default(),
        Scenario {
            registered: false,
            plist_data_dir: true,
            ..Scenario::default()
        },
    ] {
        let fx = Fixture::new(&scenario);
        let out = fx.run(Some("later"), &[]);
        for line in lines(&out).iter().filter(|l| l.starts_with("exec=")) {
            assert!(line.contains(" --user-data-dir="), "{line}");
        }
    }
}

#[test]
fn real_exec_runs_claude_bin_with_flag_args_and_config_dir() {
    let fx = Fixture::new(&Scenario {
        built_from: "7.2.0",
        config_dir: Some(".claude-work"),
        ..Scenario::default()
    });
    let report = fx.root.join("report.txt");
    fs::write(
        &fx.claude_bin,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" > '{0}'\nprintf 'cfg=%s\\n' \"$CLAUDE_CONFIG_DIR\" >> '{0}'\n",
            report.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&fx.claude_bin, fs::Permissions::from_mode(0o755)).unwrap();

    // No DOPPEL_DRY_RUN: the launcher really replaces itself with the fake Claude-bin.
    let out = Command::new(&fx.launcher)
        .arg("claude://x")
        .env_clear()
        .env("DOPPEL_HOME", &fx.home)
        .env("DOPPEL_BASE_APP", &fx.base_app)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let report = fs::read_to_string(report).unwrap();
    assert_eq!(
        report,
        format!(
            "--user-data-dir={}\nclaude://x\ncfg={}\n",
            fx.data_dir.display(),
            fx.root.join(".claude-work").display()
        )
    );
}
