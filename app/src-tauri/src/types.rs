//! The data the commands take and return.
//!
//! Naming rule: the fields of these structs keep their Rust names (`snake_case`), exactly like the CLI's
//! `--json` output they embed ([`ListEntry`], [`SettingsView`], ...). Only the envelopes of events (see
//! [`crate::events`]) use `camelCase`. `src/lib/types.ts` mirrors this file.

use std::path::PathBuf;

use doppel_cli::ops::list::ListEntry;
use doppel_core::{IconSpec, InstanceStrategy, LocalSigningAction, LocalSigningStatus, LoginMode};
use serde::{Deserialize, Serialize};

/// The official Claude app that instances are built from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BaseInfo {
    /// Where the app is.
    pub path: PathBuf,
    /// Its version (`CFBundleShortVersionString`).
    pub version: String,
}

/// Whether instances can be signed with what the settings ask for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SigningStatus {
    /// The setting: `doppel-local`, `adhoc` or `identity:<name-or-sha1>`.
    pub choice: String,
    /// Whether a build can be signed right now (an ad-hoc choice is always "ready", with a warning).
    pub ready: bool,
    /// Whether the "Doppel Local Signing" identity exists in the keychain (trusted or not).
    pub local_identity_exists: bool,
    /// State of the "Doppel Local Signing" certificate: `missing`, `present`, `untrusted` or `expiring`.
    pub local: LocalSigningStatus,
    /// Why signing is not ready, or a warning.
    pub message: Option<String>,
}

/// The answer of `setup_local_signing`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SetupSigningResult {
    /// What the setup did: `created`, `trust_repaired`, `renewed` or `already_ready`.
    pub action: LocalSigningAction,
    /// The signing status afterwards.
    pub signing: SigningStatus,
}

/// The answer of `get_status`; also the payload of the `base-app-changed` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppStatus {
    /// Version of Doppel for Claude.
    pub app_version: String,
    /// Operating system (`macos`, `windows`, `linux`).
    pub platform: String,
    /// Whether this operating system can manage instances yet.
    pub supported: bool,
    /// How instances are made here: copies of Claude, or shortcuts to the installed one.
    pub strategy: InstanceStrategy,
    /// The official Claude app; `None` means the welcome screen is due.
    pub base: Option<BaseInfo>,
    /// Why the base app could not be used even though something is configured (for example a bad path).
    pub base_error: Option<String>,
    /// Number of instances in the store.
    pub instance_count: usize,
    /// The maximum number of instances.
    pub max_instances: usize,
    /// Whether "new instance" is possible (a base app exists and the limit is not reached).
    pub can_create: bool,
    /// Signing status.
    pub signing: SigningStatus,
}

/// An instance for the list: the CLI's row plus whether it is running.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstanceView {
    /// Everything `doppel list --json` reports.
    #[serde(flatten)]
    pub entry: ListEntry,
    /// Whether the app is running right now (best effort).
    pub running: bool,
}

/// The installed official Claude app, shown read-only next to the instances. Doppel only opens it: it never
/// changes, rebuilds, signs or deletes it, and it does not count toward the instance limit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OfficialApp {
    /// Display name (`Claude`).
    pub name: String,
    /// Where the app is (the `.app` bundle, or the package folder on Windows).
    pub path: PathBuf,
    /// Its version.
    pub version: String,
    /// Whether it is running right now (best effort).
    pub running: bool,
}

/// The answer of `list_instances`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstanceList {
    /// Version of the installed official Claude app.
    pub base_version: Option<String>,
    /// Maximum number of instances.
    pub max_instances: usize,
    /// The official app, when it is installed. Not an instance: it is not in `instances`.
    pub official: Option<OfficialApp>,
    /// The instances, in creation order.
    pub instances: Vec<InstanceView>,
}

/// What `create_instance` takes.
#[derive(Debug, Clone, Deserialize)]
pub struct CreateInstanceRequest {
    /// Display name (also the app's file name).
    pub name: String,
    /// The icon; omitted means the default preset.
    #[serde(default)]
    pub icon: Option<IconSpec>,
    /// `null` uses the `default_update_check` setting.
    #[serde(default)]
    pub update_check: Option<bool>,
    /// `CLAUDE_CONFIG_DIR` of the instance (isolates Claude Code and Cowork).
    #[serde(default)]
    pub claude_config_dir: Option<String>,
    /// Open the instance when it is ready.
    #[serde(default)]
    pub launch: bool,
}

/// What to do with the Claude config directory of an instance.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ConfigDirChange {
    /// Leave it as it is.
    #[default]
    Keep,
    /// Isolate Claude Code and Cowork in this directory.
    Set {
        /// The directory (`~` is expanded).
        path: String,
    },
    /// Go back to the shared `~/.claude`.
    Clear,
}

/// What `edit_instance` takes. Every omitted field leaves its setting alone.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EditInstanceRequest {
    /// New display name.
    #[serde(default)]
    pub name: Option<String>,
    /// The complete wanted icon (body and badge). Parts that equal the current icon change nothing.
    #[serde(default)]
    pub icon: Option<IconSpec>,
    /// New value of "check for updates on open".
    #[serde(default)]
    pub update_check: Option<bool>,
    /// Config directory change.
    #[serde(default)]
    pub claude_config_dir: ConfigDirChange,
}

/// What a create, edit or rebuild produced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuildResult {
    /// The instance afterwards.
    pub instance: InstanceView,
    /// Non-fatal problems of the build.
    pub warnings: Vec<String>,
    /// Whether the app was (re)built; `false` for an edit that only touched the store.
    pub rebuilt: bool,
}

/// The answer of `delete_instance`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeleteResult {
    /// Whether the data folder was kept.
    pub data_kept: bool,
    /// Whether the instance can be brought back with `restore_kept_profile`: the data was kept and exists.
    pub restorable: bool,
    /// Non-fatal problems (an app at the registered path that was not this instance's was left in place).
    pub warnings: Vec<String>,
}

/// The outcome for one instance of `rebuild_outdated`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RebuildItem {
    /// Instance id.
    pub id: String,
    /// Instance name.
    pub name: String,
    /// Whether the rebuild worked.
    pub ok: bool,
    /// Build warnings.
    pub warnings: Vec<String>,
    /// Why it failed.
    pub error: Option<crate::error::ApiError>,
}

/// The answer of `rebuild_outdated`: every outdated instance is attempted, failures do not stop the rest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RebuildSummary {
    /// One entry per instance that was outdated.
    pub items: Vec<RebuildItem>,
}

/// A reference to an instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct InstanceRef {
    /// Id (UUID).
    pub id: String,
    /// Slug.
    pub slug: String,
    /// Display name.
    pub name: String,
}

/// One running app a login would quit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuitItem {
    /// "Work" or "Claude (official app)".
    pub label: String,
    /// Whether it is the official Claude app (quitting it ends the user's current session there).
    pub official: bool,
}

/// What `login_plan` found: ask the user before calling `login_execute`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LoginPlan {
    /// How the sign-in works here.
    pub mode: LoginMode,
    /// The instance that will be opened.
    pub target: InstanceRef,
    /// The apps that will be quit first (empty when nothing is running).
    pub to_quit: Vec<QuitItem>,
}

/// What `login_execute` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LoginResult {
    /// Labels of the apps that were quit.
    pub quit: Vec<String>,
    /// The instance that was opened.
    pub target: InstanceRef,
}

/// A color preset of the icon editor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PresetInfo {
    /// Stable id (`white-orange`).
    pub id: String,
    /// Display name.
    pub label: String,
    /// Background color, `#RRGGBB`.
    pub bg: String,
    /// Star color, `#RRGGBB`.
    pub star: String,
}

/// The answer of `doctor`.
pub use doppel_cli::ops::doctor::DoctorReport;
/// A deleted instance whose login and data were kept: the answer of `list_kept_profiles` (the same row as
/// `doppel list --kept --json`).
pub use doppel_cli::ops::restore::KeptEntry as KeptProfileView;
/// The answer of `get_settings` and `set_setting`.
pub use doppel_cli::ops::settings::SettingsView;
/// A code-signing identity of the keychain.
pub use doppel_core::SigningIdentity;
