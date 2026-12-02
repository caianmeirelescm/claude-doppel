//! Tiny launcher that becomes the main executable (`Contents/MacOS/Claude`) of every Doppel instance.
//!
//! On open it (1) finds which instance it is from its own `Info.plist`, (2) optionally offers to rebuild the
//! instance when the installed official Claude app is newer, and (3) `exec`s the real Electron binary
//! (`Claude-bin`) with the instance's `--user-data-dir`. It never blocks the use of an instance: a missing
//! store, base app or CLI just means "launch". The one thing it refuses to do is start `Claude-bin` without an
//! explicit data dir, because that would open the official app's (work) account data.
//!
//! Test hooks: `DOPPEL_DRY_RUN=1` prints what would happen (`decision=…`, `answer=…`, `spawn=…`, `env …`,
//! `exec=…`) instead of doing it; together with it `DOPPEL_DIALOG_ANSWER=update|later|skip` answers the dialog
//! without UI. `DOPPEL_HOME` points at the store folder, `DOPPEL_BASE_APP` overrides the base app path and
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

/// Default location of the official app when neither `DOPPEL_BASE_APP` nor the settings name one.
const DEFAULT_BASE_APP: &str = "/Applications/Claude.app";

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
}

impl Launcher {
    fn from_env() -> Self {
        let dry_run = env::var("DOPPEL_DRY_RUN").is_ok_and(|v| !v.is_empty() && v != "0");
        // The answer override only exists for dry runs, so it cannot silently skip a real prompt.
        let test_answer = dry_run
            .then(|| env::var("DOPPEL_DIALOG_ANSWER").ok())
            .flatten()
            .map(|value| Answer::from_test_value(&value));
        Self {
            dry_run,
            test_answer,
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

        self.launch(
            &own.real_binary,
            &data_dir,
            &args,
            instance.and_then(|i| i.claude_config_dir.as_deref()),
        )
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
    let base_app = base_app_path(data);
    let version = Version::parse(&bundle::base_version(&base_app)?).ok()?;
    instance.should_prompt_update(&version).then_some(version)
}

/// `DOPPEL_BASE_APP`, then the settings, then the standard location.
fn base_app_path(data: &StoreData) -> PathBuf {
    env::var_os("DOPPEL_BASE_APP")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| data.settings.base_app_path.clone())
        .unwrap_or_else(|| PathBuf::from(DEFAULT_BASE_APP))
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
