//! The command-line definition (`clap`).

use std::path::PathBuf;

use clap::builder::BoolishValueParser;
use clap::{ArgAction, ArgGroup, Args, Parser, Subcommand, ValueEnum};

use crate::context::Options;

/// Manage multiple isolated instances of the Claude Desktop app, one per account.
///
/// Instances run the installed Claude app (on macOS, a signed copy of it) with their own data directory, so several
/// accounts can be open side by side.
#[derive(Debug, Parser)]
#[command(name = "doppel", version, about, long_about, propagate_version = true)]
pub struct Cli {
    /// Options shared by every command.
    #[command(flatten)]
    pub global: GlobalArgs,

    /// What to do.
    #[command(subcommand)]
    pub command: Command,
}

/// Options shared by every command. Most of them exist for tests and power users.
#[derive(Debug, Clone, Args)]
pub struct GlobalArgs {
    /// Folder that receives the instance apps (default: /Applications, or ~/Applications when you cannot write to
    /// /Applications; on Windows, a Start menu folder).
    #[arg(long, global = true, env = "DOPPEL_APPS_DIR", value_name = "DIR")]
    pub apps_dir: Option<PathBuf>,

    /// Folder that holds the data directories of instances (default: the per-user application data folder).
    #[arg(long, global = true, env = "DOPPEL_DATA_ROOT", value_name = "DIR")]
    pub data_root: Option<PathBuf>,

    /// The `doppel-launcher` binary to install into instances (default: next to this executable).
    #[arg(long, global = true, env = "DOPPEL_LAUNCHER", value_name = "FILE")]
    pub launcher: Option<PathBuf>,

    /// Do not register new apps with Launch Services or refresh the Dock (macOS).
    #[arg(long, global = true)]
    pub no_register: bool,

    /// Skip the AMFI smoke check of builds (it takes about a second and keeps macOS from killing a new instance).
    #[arg(long, global = true)]
    pub no_amfi_smoke: bool,

    /// Print what would be opened, quit or notified instead of doing it.
    #[arg(
        long,
        global = true,
        env = "DOPPEL_DRY_RUN",
        hide = true,
        action = ArgAction::SetTrue,
        value_parser = BoolishValueParser::new()
    )]
    pub dry_run: bool,

    /// Move trashed apps into this folder instead of the Trash.
    #[arg(
        long,
        global = true,
        env = "DOPPEL_TRASH_DIR",
        value_name = "DIR",
        hide = true
    )]
    pub trash_dir: Option<PathBuf>,
}

impl GlobalArgs {
    /// The options of the operations layer. The store folder comes from `DOPPEL_HOME` (handled by the core).
    #[must_use]
    pub fn options(&self) -> Options {
        Options {
            home: None,
            apps_dir: self
                .apps_dir
                .clone()
                .unwrap_or_else(crate::context::default_apps_dir),
            data_root: self.data_root.clone(),
            launcher: self.launcher.clone(),
            register: !self.no_register,
            amfi_smoke: !self.no_amfi_smoke,
            dry_run: self.dry_run,
            trash_dir: self.trash_dir.clone(),
            notifications: true,
        }
    }
}

/// The subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// List the instances with their version and status.
    List(ListArgs),
    /// Create a new instance and build it.
    Create(CreateArgs),
    /// Change an instance (name, icon, update check, Claude config directory).
    Edit(EditArgs),
    /// Rebuild instances from the installed Claude app (after Claude updates).
    Rebuild(RebuildArgs),
    /// Delete an instance: its app and, unless kept, its data.
    Delete(DeleteArgs),
    /// Import a hand-made copy of Claude as an instance and rebuild it with the launcher.
    Adopt(AdoptArgs),
    /// Bring back an instance that was deleted with its login and data kept (see `list --kept`).
    Restore(RestoreArgs),
    /// Drop the record of a deleted instance whose data was kept (the data stays on disk).
    Forget(KeptArg),
    /// Open an instance.
    Open(InstanceArg),
    /// Quit an instance.
    Quit(InstanceArg),
    /// Sign in to an instance: quit the other Claude apps, then open only this one.
    Login(LoginArgs),
    /// Check instances, signatures, the signing identity and the Chrome native messaging host.
    Doctor(JsonArg),
    /// Set up and choose the code-signing identity of instances.
    Signing {
        /// What to do with signing.
        #[command(subcommand)]
        action: SigningCommand,
    },
    /// Show or change the settings.
    Settings {
        /// What to do with the settings.
        #[command(subcommand)]
        action: SettingsCommand,
    },
}

/// `list`.
#[derive(Debug, Args)]
pub struct ListArgs {
    /// Print JSON (a stable format for scripts and the app).
    #[arg(long)]
    pub json: bool,

    /// List the deleted instances whose login and data were kept and that `doppel restore` can bring back.
    #[arg(long)]
    pub kept: bool,
}

/// A command that only takes `--json`.
#[derive(Debug, Args)]
pub struct JsonArg {
    /// Print JSON (a stable format for scripts and the app).
    #[arg(long)]
    pub json: bool,
}

/// A command that takes one instance.
#[derive(Debug, Args)]
pub struct InstanceArg {
    /// The instance: its id, slug or name.
    #[arg(value_name = "INSTANCE")]
    pub instance: String,
}

/// A command that takes one kept profile.
#[derive(Debug, Args)]
pub struct KeptArg {
    /// The deleted instance: its id, slug or name (see `doppel list --kept`).
    #[arg(value_name = "DELETED")]
    pub instance: String,
}

/// `restore`.
#[derive(Debug, Args)]
pub struct RestoreArgs {
    /// The deleted instance: its id, slug or name (see `doppel list --kept`).
    #[arg(value_name = "DELETED")]
    pub instance: String,

    /// Name for the restored instance (default: the name it had). Use it when that name is taken now.
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,
}

/// How the icon is chosen (shared by `create` and `edit`).
#[derive(Debug, Clone, Args)]
pub struct IconArgs {
    /// Built-in icon preset, for example `blue-white` (see the list in the error of an unknown id).
    #[arg(long, value_name = "ID", conflicts_with_all = ["bg", "star", "custom_icon"])]
    pub preset: Option<String>,

    /// Icon background color, `#RRGGBB` (use with --star).
    #[arg(
        long,
        value_name = "#HEX",
        requires = "star",
        conflicts_with = "custom_icon"
    )]
    pub bg: Option<String>,

    /// Icon star color, `#RRGGBB` (use with --bg).
    #[arg(
        long,
        value_name = "#HEX",
        requires = "bg",
        conflicts_with = "custom_icon"
    )]
    pub star: Option<String>,

    /// Use your own PNG or JPEG image as the icon.
    #[arg(long, value_name = "PNG")]
    pub custom_icon: Option<PathBuf>,
}

/// `create`.
#[derive(Debug, Args)]
pub struct CreateArgs {
    /// Display name; it is also the app's file name.
    #[arg(long, value_name = "NAME")]
    pub name: String,

    /// Icon choice.
    #[command(flatten)]
    pub icon: IconArgs,

    /// Letter or digit(s) drawn in a corner of the icon (one or two characters).
    #[arg(long, value_name = "XY")]
    pub badge: Option<String>,

    /// Do not offer to update this instance when Claude updates.
    #[arg(long)]
    pub no_update_check: bool,

    /// Isolate Claude Code and Cowork: `CLAUDE_CONFIG_DIR` for this instance.
    #[arg(long, value_name = "DIR")]
    pub claude_config_dir: Option<PathBuf>,

    /// Open the instance when it is ready.
    #[arg(long)]
    pub launch: bool,
}

/// On or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OnOff {
    /// Enabled.
    On,
    /// Disabled.
    Off,
}

impl OnOff {
    /// The value as a boolean.
    #[must_use]
    pub fn as_bool(self) -> bool {
        self == Self::On
    }
}

/// `edit`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("badge_change").args(["badge", "no_badge"])))]
#[command(group(ArgGroup::new("config_change").args(["claude_config_dir", "no_claude_config_dir"])))]
pub struct EditArgs {
    /// The instance: its id, slug or name.
    #[arg(value_name = "INSTANCE")]
    pub instance: String,

    /// New display name (renames the app; the login and permissions are kept).
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,

    /// Icon choice.
    #[command(flatten)]
    pub icon: IconArgs,

    /// Set the badge of the icon (one or two characters).
    #[arg(long, value_name = "XY")]
    pub badge: Option<String>,

    /// Remove the badge of the icon.
    #[arg(long)]
    pub no_badge: bool,

    /// Turn "check for updates on open" on or off.
    #[arg(long, value_name = "on|off", value_enum)]
    pub update_check: Option<OnOff>,

    /// Isolate Claude Code and Cowork: `CLAUDE_CONFIG_DIR` for this instance.
    #[arg(long, value_name = "DIR")]
    pub claude_config_dir: Option<PathBuf>,

    /// Stop isolating Claude Code and Cowork (use the shared `~/.claude` again).
    #[arg(long)]
    pub no_claude_config_dir: bool,
}

/// `rebuild`.
#[derive(Debug, Args)]
#[command(group(ArgGroup::new("target").required(true).args(["instance", "all", "outdated"])))]
pub struct RebuildArgs {
    /// The instance: its id, slug or name.
    #[arg(value_name = "INSTANCE")]
    pub instance: Option<String>,

    /// Rebuild every instance.
    #[arg(long)]
    pub all: bool,

    /// Rebuild the instances built from an older Claude than the installed one.
    #[arg(long)]
    pub outdated: bool,

    /// Wait for the instance to quit if it is running, rebuild it and open it again. This is what the
    /// instance launcher runs when you choose to update.
    #[arg(long, conflicts_with_all = ["all", "outdated"])]
    pub launch: bool,
}

/// `delete`.
#[derive(Debug, Args)]
pub struct DeleteArgs {
    /// The instance: its id, slug or name.
    #[arg(value_name = "INSTANCE")]
    pub instance: String,

    /// Keep the data directory (your login and chats) and only delete the app.
    #[arg(long)]
    pub keep_data: bool,

    /// Do not ask for confirmation.
    #[arg(long, short = 'y')]
    pub yes: bool,
}

/// `adopt`.
#[derive(Debug, Args)]
pub struct AdoptArgs {
    /// The hand-made copy, for example `/Applications/Claude Personal.app`.
    #[arg(value_name = "APP")]
    pub app: PathBuf,

    /// Name for the instance (default: the app's file name without `.app`).
    #[arg(long, value_name = "NAME")]
    pub name: Option<String>,
}

/// `login`.
#[derive(Debug, Args)]
pub struct LoginArgs {
    /// The instance: its id, slug or name.
    #[arg(value_name = "INSTANCE")]
    pub instance: String,

    /// Do not ask before quitting the other Claude apps.
    #[arg(long, short = 'y', action = ArgAction::SetTrue)]
    pub yes: bool,

    /// Read the sign-in link (claude://…) from standard input and hand it to the instance (Windows).
    #[arg(long, action = ArgAction::SetTrue, conflicts_with = "yes")]
    pub paste: bool,
}

/// `signing`.
#[derive(Debug, Subcommand)]
pub enum SigningCommand {
    /// Show the state of the signing identity.
    Status(JsonArg),
    /// Create the "Doppel Local Signing" certificate in your login keychain (or repair its trust).
    Setup(SigningSetupArgs),
    /// Choose the identity that signs instances (the same as `settings set signing`).
    Use {
        /// One of: doppel-local (recommended), adhoc (last resort) or identity:<name-or-sha1>.
        #[arg(value_name = "CHOICE", allow_hyphen_values = true)]
        choice: String,
    },
}

/// `signing setup`.
#[derive(Debug, Args)]
pub struct SigningSetupArgs {
    /// Do not ask for confirmation.
    #[arg(long, short = 'y', action = ArgAction::SetTrue)]
    pub yes: bool,

    /// Replace a certificate that is expiring or has expired with a new one. Privacy permissions granted to
    /// instances signed with the old one have to be granted again.
    #[arg(long, action = ArgAction::SetTrue)]
    pub renew: bool,
}

/// `settings`.
#[derive(Debug, Subcommand)]
pub enum SettingsCommand {
    /// Show the settings.
    Get(JsonArg),
    /// Change a setting.
    Set {
        /// One of: base-app-path (a path or `auto`), signing (doppel-local, adhoc or identity:<name-or-sha1>),
        /// max-instances (1 to 10), default-update-check (on or off), check-app-updates (on or off).
        #[arg(value_name = "KEY")]
        key: String,
        /// The new value.
        #[arg(value_name = "VALUE", allow_hyphen_values = true)]
        value: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        let mut full = vec!["doppel"];
        full.extend_from_slice(args);
        Cli::try_parse_from(full)
    }

    fn ok(args: &[&str]) -> Cli {
        parse(args).unwrap_or_else(|e| panic!("{args:?}: {e}"))
    }

    fn rejected(args: &[&str]) {
        assert!(parse(args).is_err(), "{args:?} should be rejected");
    }

    #[test]
    fn the_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn list_and_doctor_take_json() {
        assert!(matches!(
            ok(&["list"]).command,
            Command::List(ListArgs {
                json: false,
                kept: false
            })
        ));
        assert!(matches!(
            ok(&["list", "--json"]).command,
            Command::List(ListArgs {
                json: true,
                kept: false
            })
        ));
        assert!(matches!(
            ok(&["doctor", "--json"]).command,
            Command::Doctor(JsonArg { json: true })
        ));
    }

    #[test]
    fn create_takes_a_name_and_an_icon() {
        let Command::Create(args) = ok(&[
            "create",
            "--name",
            "Work",
            "--preset",
            "blue-white",
            "--badge",
            "W",
            "--no-update-check",
            "--launch",
        ])
        .command
        else {
            panic!()
        };
        assert_eq!(args.name, "Work");
        assert_eq!(args.icon.preset.as_deref(), Some("blue-white"));
        assert_eq!(args.badge.as_deref(), Some("W"));
        assert!(args.no_update_check && args.launch);

        let Command::Create(args) = ok(&[
            "create",
            "--name",
            "A",
            "--bg",
            "#112233",
            "--star",
            "#FFFFFF",
            "--claude-config-dir",
            "~/.claude-a",
        ])
        .command
        else {
            panic!()
        };
        assert_eq!(args.icon.bg.as_deref(), Some("#112233"));
        assert_eq!(args.claude_config_dir, Some(PathBuf::from("~/.claude-a")));

        rejected(&["create"]);
        rejected(&["create", "--name", "A", "--bg", "#112233"]);
        rejected(&["create", "--name", "A", "--star", "#112233"]);
        rejected(&[
            "create", "--name", "A", "--preset", "x", "--bg", "#1", "--star", "#2",
        ]);
        rejected(&[
            "create",
            "--name",
            "A",
            "--preset",
            "x",
            "--custom-icon",
            "a.png",
        ]);
        rejected(&[
            "create",
            "--name",
            "A",
            "--bg",
            "#1",
            "--star",
            "#2",
            "--custom-icon",
            "a.png",
        ]);
    }

    #[test]
    fn edit_takes_an_instance_and_changes() {
        let Command::Edit(args) = ok(&[
            "edit",
            "work",
            "--name",
            "Office",
            "--no-badge",
            "--update-check",
            "off",
            "--no-claude-config-dir",
        ])
        .command
        else {
            panic!()
        };
        assert_eq!(args.instance, "work");
        assert_eq!(args.name.as_deref(), Some("Office"));
        assert!(args.no_badge && args.no_claude_config_dir);
        assert_eq!(args.update_check, Some(OnOff::Off));
        assert!(!OnOff::Off.as_bool() && OnOff::On.as_bool());

        rejected(&["edit"]);
        rejected(&["edit", "work", "--badge", "W", "--no-badge"]);
        rejected(&[
            "edit",
            "work",
            "--claude-config-dir",
            "/x",
            "--no-claude-config-dir",
        ]);
        rejected(&["edit", "work", "--update-check", "maybe"]);
    }

    #[test]
    fn rebuild_needs_exactly_one_target() {
        assert!(matches!(
            ok(&["rebuild", "work"]).command,
            Command::Rebuild(_)
        ));
        let Command::Rebuild(args) = ok(&["rebuild", "work", "--launch"]).command else {
            panic!()
        };
        assert!(args.launch);
        let Command::Rebuild(args) = ok(&["rebuild", "--all"]).command else {
            panic!()
        };
        assert!(args.all);
        let Command::Rebuild(args) = ok(&["rebuild", "--outdated"]).command else {
            panic!()
        };
        assert!(args.outdated);
        rejected(&["rebuild"]);
        rejected(&["rebuild", "work", "--all"]);
        rejected(&["rebuild", "--all", "--outdated"]);
        rejected(&["rebuild", "--all", "--launch"]);
    }

    #[test]
    fn delete_adopt_open_quit_login_parse() {
        let Command::Delete(args) = ok(&["delete", "work", "--keep-data", "--yes"]).command else {
            panic!()
        };
        assert!(args.keep_data && args.yes);
        let Command::Adopt(args) = ok(&[
            "adopt",
            "/Applications/Claude Personal.app",
            "--name",
            "Personal",
        ])
        .command
        else {
            panic!()
        };
        assert_eq!(args.app, PathBuf::from("/Applications/Claude Personal.app"));
        assert_eq!(args.name.as_deref(), Some("Personal"));
        assert!(matches!(ok(&["open", "work"]).command, Command::Open(_)));
        assert!(matches!(ok(&["quit", "work"]).command, Command::Quit(_)));
        let Command::Login(args) = ok(&["login", "work", "--yes"]).command else {
            panic!()
        };
        assert!(args.yes);
        rejected(&["delete"]);
        rejected(&["adopt"]);
        rejected(&["login"]);
    }

    #[test]
    fn restore_forget_and_list_kept_parse() {
        let Command::Restore(args) = ok(&["restore", "work", "--name", "Work again"]).command
        else {
            panic!()
        };
        assert_eq!(args.instance, "work");
        assert_eq!(args.name.as_deref(), Some("Work again"));
        let Command::Restore(args) = ok(&["restore", "work"]).command else {
            panic!()
        };
        assert_eq!(args.name, None);
        let Command::Forget(args) = ok(&["forget", "work"]).command else {
            panic!()
        };
        assert_eq!(args.instance, "work");
        assert!(matches!(
            ok(&["list", "--kept", "--json"]).command,
            Command::List(ListArgs {
                json: true,
                kept: true
            })
        ));
        rejected(&["restore"]);
        rejected(&["forget"]);
        rejected(&["forget", "work", "--name", "x"]);
    }

    #[test]
    fn settings_get_and_set_parse() {
        assert!(matches!(
            ok(&["settings", "get", "--json"]).command,
            Command::Settings {
                action: SettingsCommand::Get(JsonArg { json: true })
            }
        ));
        let Command::Settings {
            action: SettingsCommand::Set { key, value },
        } = ok(&["settings", "set", "signing", "identity:ABC"]).command
        else {
            panic!()
        };
        assert_eq!((key.as_str(), value.as_str()), ("signing", "identity:ABC"));
        rejected(&["settings", "set", "signing"]);
        rejected(&["settings"]);
    }

    #[test]
    fn signing_commands_parse() {
        assert!(matches!(
            ok(&["signing", "status", "--json"]).command,
            Command::Signing {
                action: SigningCommand::Status(JsonArg { json: true })
            }
        ));
        assert!(matches!(
            ok(&["signing", "status"]).command,
            Command::Signing {
                action: SigningCommand::Status(JsonArg { json: false })
            }
        ));
        let Command::Signing {
            action: SigningCommand::Setup(args),
        } = ok(&["signing", "setup", "--yes", "--renew"]).command
        else {
            panic!()
        };
        assert!(args.yes && args.renew);
        let Command::Signing {
            action: SigningCommand::Setup(args),
        } = ok(&["signing", "setup"]).command
        else {
            panic!()
        };
        assert!(!args.yes && !args.renew);
        for choice in ["doppel-local", "adhoc", "identity:0123ABCD"] {
            let Command::Signing {
                action: SigningCommand::Use { choice: parsed },
            } = ok(&["signing", "use", choice]).command
            else {
                panic!()
            };
            assert_eq!(parsed, choice);
        }
        rejected(&["signing"]);
        rejected(&["signing", "use"]);
        rejected(&["signing", "setup", "--nope"]);
    }

    #[test]
    fn global_flags_become_options() {
        let cli = ok(&[
            "--apps-dir",
            "/tmp/apps",
            "--data-root",
            "/tmp/data",
            "--launcher",
            "/tmp/l",
            "--no-register",
            "--no-amfi-smoke",
            "list",
        ]);
        let options = cli.global.options();
        assert_eq!(options.apps_dir, PathBuf::from("/tmp/apps"));
        assert_eq!(options.data_root, Some(PathBuf::from("/tmp/data")));
        assert_eq!(options.launcher, Some(PathBuf::from("/tmp/l")));
        assert!(!options.register && !options.amfi_smoke);
        // Global flags also work after the subcommand.
        let cli = ok(&["list", "--no-register", "--apps-dir", "/x"]);
        assert!(!cli.global.options().register);
        assert_eq!(cli.global.options().apps_dir, PathBuf::from("/x"));
    }

    #[test]
    fn defaults_are_safe_for_real_use() {
        // The environment is not touched: this only checks the flag defaults when nothing is set.
        let options = ok(&["list"]).global.options();
        assert!(options.register);
        assert!(options.amfi_smoke, "the AMFI smoke check is on by default");
    }

    #[test]
    fn unknown_commands_and_flags_are_usage_errors() {
        rejected(&["frobnicate"]);
        rejected(&["list", "--nope"]);
        rejected(&[]);
        let err = parse(&["--version"]).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::DisplayVersion);
    }
}
