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
const CONFIG_DIR_KEY: &str = "DoppelClaudeConfigDir";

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
    /// `DoppelClaudeConfigDir` written to the bundle's Info.plist (relative to the temp root).
    plist_config_dir: Option<&'static str>,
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
            plist_config_dir: None,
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
        let plist_config = scenario
            .plist_config_dir
            .map(|dir| root.join(dir).display().to_string());
        if let Some(dir) = &plist_config {
            entries.push((CONFIG_DIR_KEY, dir.as_str()));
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
        let mut command = self.command(answer, args, true);
        command.output().unwrap()
    }

    /// Runs the launcher in dry-run mode without `DOPPEL_BASE_APP` (it must find the base app by itself; `HOME`
    /// is the temp root, so `~/Applications` is `<root>/Applications`).
    fn run_auto_base(&self, answer: Option<&str>) -> Output {
        let mut command = self.command(answer, &[], false);
        command.output().unwrap()
    }

    /// The launcher command with a clean environment (dry-run on).
    fn command(&self, answer: Option<&str>, args: &[&str], base_env: bool) -> Command {
        let mut command = Command::new(&self.launcher);
        command
            .args(args)
            .env_clear()
            .env("DOPPEL_TEST_NO_UI", "1")
            .env("HOME", &self.root)
            .env("PATH", "/nonexistent")
            .env("DOPPEL_HOME", &self.home)
            .env("DOPPEL_DRY_RUN", "1");
        if base_env {
            command.env("DOPPEL_BASE_APP", &self.base_app);
        }
        if let Some(answer) = answer {
            command.env("DOPPEL_DIALOG_ANSWER", answer);
        }
        command
    }

    /// Copies the fake base app (an Info.plist only) to `<root>/<relative>`.
    fn copy_base_to(&self, relative: &str) -> PathBuf {
        let target = self.root.join(relative);
        fs::create_dir_all(target.join("Contents")).unwrap();
        fs::copy(
            self.base_app.join("Contents/Info.plist"),
            target.join("Contents/Info.plist"),
        )
        .unwrap();
        target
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
        .env("DOPPEL_TEST_NO_UI", "1")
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
        .env("DOPPEL_TEST_NO_UI", "1")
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

// ---- review findings: Claude Code isolation without the store, base app lookup, endless update prompt ----

#[test]
fn k_unreadable_store_keeps_the_claude_code_isolation_from_the_plist() {
    let fx = Fixture::new(&Scenario {
        registered: false,
        plist_data_dir: true,
        plist_config_dir: Some(".claude-work"),
        ..Scenario::default()
    });
    fs::remove_dir_all(&fx.home).unwrap();
    let out = fx.run(Some("update"), &[]);
    assert!(out.status.success());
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

    // An unreadable (corrupt) store behaves the same.
    let fx = Fixture::new(&Scenario {
        plist_data_dir: true,
        plist_config_dir: Some(".claude-work"),
        ..Scenario::default()
    });
    fs::write(Store::in_dir(&fx.home).path(), "{ not json").unwrap();
    let out = fx.run(Some("update"), &[]);
    assert!(
        lines(&out).iter().any(|l| l
            == &format!(
                "env CLAUDE_CONFIG_DIR={}",
                fx.root.join(".claude-work").display()
            )),
        "{:?}",
        lines(&out)
    );
}

#[test]
fn l_the_store_value_wins_over_the_plist_when_the_store_is_readable() {
    // Store says a different folder: the store wins.
    let fx = Fixture::new(&Scenario {
        built_from: "7.2.0",
        config_dir: Some(".claude-store"),
        plist_config_dir: Some(".claude-plist"),
        ..Scenario::default()
    });
    assert_eq!(
        lines(&fx.run(None, &[])),
        [
            "decision=launch".to_owned(),
            format!(
                "env CLAUDE_CONFIG_DIR={}",
                fx.root.join(".claude-store").display()
            ),
            fx.exec_line(""),
        ]
    );
    // The user went back to the shared ~/.claude (edit only changes the store): no stale plist value.
    let fx = Fixture::new(&Scenario {
        built_from: "7.2.0",
        config_dir: None,
        plist_config_dir: Some(".claude-plist"),
        ..Scenario::default()
    });
    assert_eq!(
        lines(&fx.run(None, &[])),
        ["decision=launch".to_owned(), fx.exec_line("")]
    );
}

#[test]
fn m_a_base_app_only_in_home_applications_is_found() {
    // Versions far above anything installed on a developer machine, so that a stray real
    // /Applications/Claude.app can never produce the same decision as the fake base app.
    let fx = Fixture::new(&Scenario {
        base_version: Some("99.0.0"),
        built_from: "98.0.0",
        ..Scenario::default()
    });
    fx.copy_base_to("Applications/Claude.app");
    fs::remove_dir_all(&fx.base_app).unwrap();
    let out = fx.run_auto_base(Some("later"));
    assert_eq!(
        lines(&out),
        [
            "decision=prompt-update".to_owned(),
            "answer=later".to_owned(),
            fx.exec_line("")
        ]
    );
}

#[test]
fn n_the_resolved_base_app_path_of_the_settings_is_used() {
    // Versions far above anything installed on a developer machine, so that a stray real
    // /Applications/Claude.app can never produce the same decision as the fake base app.
    let fx = Fixture::new(&Scenario {
        base_version: Some("99.0.0"),
        built_from: "98.0.0",
        ..Scenario::default()
    });
    let resolved = fx.copy_base_to("elsewhere/Claude.app");
    Store::in_dir(&fx.home)
        .update_settings(|s| s.resolved_base_app_path = Some(resolved.clone()))
        .unwrap();
    let out = fx.run_auto_base(Some("later"));
    assert_eq!(
        lines(&out),
        [
            "decision=prompt-update".to_owned(),
            "answer=later".to_owned(),
            fx.exec_line("")
        ]
    );
}

#[test]
fn o_the_base_app_lookup_order_is_env_then_explicit_setting_then_resolved() {
    // The explicit setting (same version as the build: no prompt) beats the resolved path (newer: would prompt).
    let fx = Fixture::new(&Scenario::default());
    let explicit = fx.root.join("explicit/Claude.app");
    fs::create_dir_all(explicit.join("Contents")).unwrap();
    write_plist(
        &explicit.join("Contents/Info.plist"),
        &[("CFBundleShortVersionString", "7.1.0")],
    );
    let resolved = fx.copy_base_to("elsewhere/Claude.app");
    Store::in_dir(&fx.home)
        .update_settings(|s| {
            s.base_app_path = Some(explicit.clone());
            s.resolved_base_app_path = Some(resolved.clone());
        })
        .unwrap();
    assert_eq!(
        lines(&fx.run_auto_base(Some("later"))),
        ["decision=launch".to_owned(), fx.exec_line("")]
    );
    // DOPPEL_BASE_APP (newer version) beats both.
    assert_eq!(
        lines(&fx.run(Some("later"), &[]))[0],
        "decision=prompt-update"
    );
}

#[test]
fn p_an_instance_bundle_is_never_taken_as_the_base_app() {
    // Versions far above anything installed on a developer machine, so that a stray real
    // /Applications/Claude.app can never produce the same decision as the fake base app.
    let fx = Fixture::new(&Scenario {
        base_version: Some("99.0.0"),
        built_from: "98.0.0",
        ..Scenario::default()
    });
    // The resolved path points at an instance (it has DoppelInstanceId): skipped, the next candidate is used.
    let bogus = fx.root.join("Work.app");
    Store::in_dir(&fx.home)
        .update_settings(|s| s.resolved_base_app_path = Some(bogus.clone()))
        .unwrap();
    fx.copy_base_to("Applications/Claude.app");
    fs::remove_dir_all(&fx.base_app).unwrap();
    let out = fx.run_auto_base(Some("later"));
    assert_eq!(lines(&out)[0], "decision=prompt-update");
}

#[test]
fn q_an_old_store_without_the_resolved_path_still_loads() {
    let fx = Fixture::new(&Scenario::default());
    let store = Store::in_dir(&fx.home);
    // The store file is pretty-printed JSON with one key per line: dropping the line makes it an old file.
    let text = fs::read_to_string(store.path()).unwrap();
    let old: Vec<&str> = text
        .lines()
        .filter(|line| !line.contains("resolved_base_app_path"))
        .collect();
    assert_eq!(old.len() + 1, text.lines().count(), "{text}");
    fs::write(store.path(), old.join("\n")).unwrap();
    assert_eq!(store.settings().unwrap().resolved_base_app_path, None);
    let out = fx.run(Some("later"), &[]);
    assert_eq!(lines(&out)[0], "decision=prompt-update");
}

#[test]
fn r_skip_update_check_launches_without_prompting() {
    let fx = Fixture::new(&Scenario::default());
    let mut command = fx.command(Some("update"), &[], true);
    let out = command
        .env("DOPPEL_SKIP_UPDATE_CHECK", "1")
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(
        lines(&out),
        ["decision=skip-update-check".to_owned(), fx.exec_line("")]
    );
    // "0" and empty do not count.
    for off in ["0", ""] {
        let mut command = fx.command(Some("later"), &[], true);
        let out = command
            .env("DOPPEL_SKIP_UPDATE_CHECK", off)
            .output()
            .unwrap();
        assert_eq!(lines(&out)[0], "decision=prompt-update", "value {off:?}");
    }
    // Nothing is recorded: the next normal launch asks again.
    assert_eq!(
        lines(&fx.run(Some("later"), &[]))[0],
        "decision=prompt-update"
    );
}

#[test]
fn s_skip_update_check_is_not_forwarded_to_claude_bin() {
    let fx = Fixture::new(&Scenario::default());
    let report = fx.root.join("report.txt");
    fs::write(
        &fx.claude_bin,
        format!(
            "#!/bin/sh\nprintf 'skip=%s\\n' \"${{DOPPEL_SKIP_UPDATE_CHECK-unset}}\" > '{0}'\n",
            report.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&fx.claude_bin, fs::Permissions::from_mode(0o755)).unwrap();

    // Real exec (no dry run): outdated instance, but the prompt is skipped and the variable stays behind.
    let out = Command::new(&fx.launcher)
        .env_clear()
        .env("DOPPEL_TEST_NO_UI", "1")
        .env("HOME", &fx.root)
        .env("DOPPEL_HOME", &fx.home)
        .env("DOPPEL_BASE_APP", &fx.base_app)
        .env("DOPPEL_SKIP_UPDATE_CHECK", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert_eq!(fs::read_to_string(report).unwrap(), "skip=unset\n");
}
