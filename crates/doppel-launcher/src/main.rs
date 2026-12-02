//! Tiny launcher that becomes the main executable (`Contents/MacOS/Claude`) of every Doppel instance.
//!
//! On open it (1) finds which instance it is from its own `Info.plist`, (2) optionally offers to rebuild the
//! instance when the installed official Claude app is newer, and (3) `exec`s the real Electron binary
//! (`Claude-bin`) with the instance's `--user-data-dir`. It never blocks the use of an instance: a missing
//! store, base app or CLI just means "launch". The one thing it refuses to do is start `Claude-bin` without an
//! explicit data dir, because that would open the official app's (work) account data.
//!
//! `DOPPEL_SKIP_UPDATE_CHECK=1` (set by `doppel rebuild --launch` when it reopens an instance after a failed
//! update, through `open --env`) skips the update prompt for that one launch, so the update the user just
//! accepted is not offered again in an endless loop. The variable is removed from the environment of
//! `Claude-bin`.
//!
//! Test hooks: `DOPPEL_DRY_RUN=1` prints what would happen (`decision=…`, `answer=…`, `spawn=…`, `env …`,
//! `exec=…`) instead of doing it; together with it `DOPPEL_DIALOG_ANSWER=update|later|skip` answers the dialog
//! without UI (`DOPPEL_TEST_NO_UI=1` makes any real dialog panic instead, for tests). `DOPPEL_HOME` points at the store folder, `DOPPEL_BASE_APP` overrides the base app path and
//! `DOPPEL_CLI` the `doppel` executable.

mod bundle;
mod cli;
mod dialog;
mod running;
mod strings;

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use doppel_core::{Instance, Store, StoreData, Version};

use dialog::Answer;

/// Default locations of the official app (after `~/Applications`, which is tried first when `HOME` is set).
const DEFAULT_BASE_APP: &str = "/Applications/Claude.app";

/// Environment variable that skips the update prompt for one launch.
const SKIP_UPDATE_CHECK_ENV: &str = "DOPPEL_SKIP_UPDATE_CHECK";

/// Flag that prints the launcher version. Deliberately not `--version`: every other argument is forwarded to
/// Electron, which has its own `--version`.
const VERSION_FLAG: &str = "--doppel-launcher-version";

fn main() -> ExitCode {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == VERSION_FLAG) {
        println!("doppel-launcher {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    Launcher::from_env().run(args)
}

/// Process-wide switches taken from the environment.
struct Launcher {
    dry_run: bool,
    test_answer: Option<Answer>,
    skip_update_check: bool,
}

impl Launcher {
    fn from_env() -> Self {
        let dry_run = env::var("DOPPEL_DRY_RUN").is_ok_and(|v| !v.is_empty() && v != "0");
        // The answer override only exists for dry runs, so it cannot silently skip a real prompt.
        let test_answer = dry_run
            .then(|| env::var("DOPPEL_DIALOG_ANSWER").ok())
            .flatten()
            .map(|value| Answer::from_test_value(&value));
        let skip_update_check =
            env::var(SKIP_UPDATE_CHECK_ENV).is_ok_and(|v| !v.is_empty() && v != "0");
        Self {
            dry_run,
            test_answer,
            skip_update_check,
        }
    }

    /// Prints one dry-run line (nothing outside dry-run mode).
    fn emit(&self, line: impl AsRef<str>) {
        if self.dry_run {
            println!("{}", line.as_ref());
        }
    }

    fn run(&self, args: Vec<OsString>) -> ExitCode {
        let Ok(exe) = env::current_exe() else {
            return self.fatal("unresolved", strings::BINARY_MISSING);
        };
        let own = bundle::inspect(&exe);
        if !own.real_binary.is_file() {
            return self.fatal("binary-missing", strings::BINARY_MISSING);
        }

        let store = Store::open().ok();
        let data = store.as_ref().and_then(|store| store.load().ok());
        let instance = data.as_ref().and_then(|data| {
            let id = own.instance_id.as_deref()?;
            data.instances
                .iter()
                .find(|i| i.id.to_string().eq_ignore_ascii_case(id))
        });

        // Never start Claude-bin without an explicit data dir.
        let data_dir = instance
            .map(|i| i.data_dir.clone())
            .filter(|dir| !dir.as_os_str().is_empty())
            .or(own.data_dir);
        let Some(data_dir) = data_dir else {
            return self.fatal("unregistered", strings::NOT_REGISTERED);
        };

        if running::is_running(&data_dir) {
            self.emit("decision=already-running");
        } else if self.skip_update_check {
            self.emit("decision=skip-update-check");
        } else if let (Some(instance), Some(store), Some(data)) = (instance, &store, &data) {
            if let Some(base) = pending_update(instance, data) {
                self.emit("decision=prompt-update");
                if self.prompt(instance, store, &base) == Next::Exit {
                    return ExitCode::SUCCESS;
                }
            } else {
                self.emit("decision=launch");
            }
        } else {
            self.emit("decision=launch");
        }

        // The store is the source of truth while it is readable (the user may have changed the folder, or gone
        // back to the shared `~/.claude`, without a rebuild). Only when the instance cannot be read from the
        // store does the folder recorded in the Info.plist keep Claude Code isolated.
        let config_dir = match instance {
            Some(instance) => instance.claude_config_dir.as_deref(),
            None => own.claude_config_dir.as_deref(),
        };
        self.launch(&own.real_binary, &data_dir, &args, config_dir)
    }

    /// Asks the user and acts on the answer.
    fn prompt(&self, instance: &Instance, store: &Store, base: &Version) -> Next {
        let old = instance
            .built_from_version
            .as_ref()
            .map_or("an earlier version", Version::as_str);
        let answer = self
            .test_answer
            .unwrap_or_else(|| dialog::ask_update(&instance.name, old, base.as_str()));
        self.emit(format!("answer={}", answer.name()));
        match answer {
            Answer::Later => Next::Launch,
            Answer::Skip => {
                // Best effort: failing to remember the choice must not stop the instance from opening.
                let _ = store.update(instance.id, |i| {
                    i.skipped_version = Some(base.clone());
                    Ok(())
                });
                Next::Launch
            }
            Answer::Update => self.start_rebuild(instance),
        }
    }

    /// Starts `doppel rebuild <id> --launch` detached. Without a usable CLI the instance just opens.
    fn start_rebuild(&self, instance: &Instance) -> Next {
        let Some(cli) = cli::find() else {
            self.emit("decision=cli-missing");
            if self.dry_run {
                self.emit(format!("info={}", strings::CLI_MISSING));
            } else {
                dialog::info(strings::CLI_MISSING);
            }
            return Next::Launch;
        };
        let id = instance.id.to_string();
        self.emit(format!("spawn={} rebuild {id} --launch", cli.display()));
        if self.dry_run {
            return Next::Exit;
        }
        match spawn_detached(&cli, &id) {
            Ok(()) => Next::Exit,
            Err(_) => {
                dialog::info(strings::CLI_MISSING);
                Next::Launch
            }
        }
    }

    /// Replaces this process with the real Electron binary.
    fn launch(
        &self,
        real_binary: &Path,
        data_dir: &Path,
        args: &[OsString],
        config_dir: Option<&Path>,
    ) -> ExitCode {
        let mut data_flag = OsString::from("--user-data-dir=");
        data_flag.push(data_dir);

        if self.dry_run {
            if let Some(dir) = config_dir {
                self.emit(format!("env CLAUDE_CONFIG_DIR={}", dir.display()));
            }
            let mut line = format!(
                "exec={} {}",
                real_binary.display(),
                data_flag.to_string_lossy()
            );
            for arg in args {
                line.push(' ');
                line.push_str(&arg.to_string_lossy());
            }
            self.emit(line);
            return ExitCode::SUCCESS;
        }

        let mut command = Command::new(real_binary);
        command.arg(&data_flag).args(args);
        // One-launch switch for this launcher only: Claude and its children must not inherit it.
        command.env_remove(SKIP_UPDATE_CHECK_ENV);
        if let Some(dir) = config_dir {
            command.env("CLAUDE_CONFIG_DIR", dir);
        }
        exec(command)
    }

    /// Reports an unrecoverable problem and exits with status 1.
    fn fatal(&self, decision: &str, message: &str) -> ExitCode {
        if self.dry_run {
            self.emit(format!("decision={decision}"));
            eprintln!("{message}");
        } else {
            dialog::error(message);
        }
        ExitCode::FAILURE
    }
}

/// What to do after the update dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    Launch,
    Exit,
}

/// The base app's version if the dialog should be shown for this launch.
fn pending_update(instance: &Instance, data: &StoreData) -> Option<Version> {
    // Cheap checks first: no plist is read for instances that opted out.
    if !instance.update_check || instance.built_from_version.is_none() {
        return None;
    }
    let candidates = base_app_candidates(
        env::var_os("DOPPEL_BASE_APP"),
        &data.settings,
        env::var_os("HOME").map(PathBuf::from).as_deref(),
    );
    // The first candidate that is a readable official app wins; an instance bundle is never one.
    let version = candidates
        .iter()
        .find_map(|app| bundle::base_version(app))
        .and_then(|text| Version::parse(&text).ok())?;
    instance.should_prompt_update(&version).then_some(version)
}

/// Where to look for the official app, in order: `DOPPEL_BASE_APP`, the user's explicit `base_app_path`, the
/// path the CLI resolved at the last build, `~/Applications/Claude.app`, `/Applications/Claude.app`.
///
/// An explicit choice (the environment variable, then the setting) is exclusive: if it points at nothing, there
/// is no update check, exactly like the CLI, which then reports the base app as missing. No search (`mdfind`)
/// happens here, so the launcher stays fast.
fn base_app_candidates(
    env_override: Option<OsString>,
    settings: &doppel_core::Settings,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    if let Some(explicit) = env_override.filter(|value| !value.is_empty()) {
        return vec![PathBuf::from(explicit)];
    }
    if let Some(explicit) = &settings.base_app_path {
        return vec![explicit.clone()];
    }
    let mut list: Vec<PathBuf> = settings.resolved_base_app_path.iter().cloned().collect();
    if let Some(home) = home.filter(|home| home.is_absolute()) {
        list.push(home.join("Applications/Claude.app"));
    }
    list.push(PathBuf::from(DEFAULT_BASE_APP));
    list
}

/// Runs `<cli> rebuild <id> --launch` in its own process group with no stdio, so it survives this process.
fn spawn_detached(cli: &Path, id: &str) -> std::io::Result<()> {
    let mut command = Command::new(cli);
    command
        .args(["rebuild", id, "--launch"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command.spawn().map(drop)
}

#[cfg(unix)]
fn exec(mut command: Command) -> ExitCode {
    use std::os::unix::process::CommandExt;
    let err = command.exec();
    dialog::error(&format!("Could not start Claude: {err}"));
    ExitCode::FAILURE
}

#[cfg(not(unix))]
fn exec(mut command: Command) -> ExitCode {
    match command.spawn() {
        Ok(_) => ExitCode::SUCCESS,
        Err(err) => {
            dialog::error(&format!("Could not start Claude: {err}"));
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(list: Vec<PathBuf>) -> Vec<String> {
        list.iter().map(|p| p.display().to_string()).collect()
    }

    #[test]
    fn the_base_app_lookup_order_is_fixed() {
        let settings = doppel_core::Settings {
            resolved_base_app_path: Some("/found/Claude.app".into()),
            ..doppel_core::Settings::default()
        };
        assert_eq!(
            paths(base_app_candidates(
                None,
                &settings,
                Some(Path::new("/home/u"))
            )),
            [
                "/found/Claude.app",
                "/home/u/Applications/Claude.app",
                "/Applications/Claude.app"
            ]
        );
        // Without a resolved path or a home folder only the standard location is left.
        assert_eq!(
            paths(base_app_candidates(
                None,
                &doppel_core::Settings::default(),
                None
            )),
            ["/Applications/Claude.app"]
        );
    }

    #[test]
    fn explicit_choices_are_exclusive() {
        let settings = doppel_core::Settings {
            base_app_path: Some("/mine/Claude.app".into()),
            resolved_base_app_path: Some("/found/Claude.app".into()),
            ..doppel_core::Settings::default()
        };
        let home = Some(Path::new("/home/u"));
        assert_eq!(
            paths(base_app_candidates(None, &settings, home)),
            ["/mine/Claude.app"]
        );
        assert_eq!(
            paths(base_app_candidates(
                Some("/env/Claude.app".into()),
                &settings,
                home
            )),
            ["/env/Claude.app"]
        );
        // An empty variable counts as unset.
        assert_eq!(
            paths(base_app_candidates(Some(OsString::new()), &settings, home)),
            ["/mine/Claude.app"]
        );
    }
}
