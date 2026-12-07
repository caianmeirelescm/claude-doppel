// Types of the Tauri backend (`app/src-tauri/src/{types,events,error}.rs`).
//
// Naming rule: entities keep their Rust field names (snake_case, like `doppel list --json`); only the
// envelopes of events are camelCase. Keep this file in sync with the Rust structs.

// ---- errors -------------------------------------------------------------------------------------

export type ErrorCode =
  | "claude_missing" // Claude Desktop is not installed: show the welcome screen
  | "busy" // another build is running
  | "invalid" // bad input (name, icon, duplicate, limit, ...)
  | "not_found"
  | "running" // the instance is running and must be closed first
  | "signing_missing" // the chosen code-signing identity does not exist
  | "signing_untrusted" // Doppel Local Signing exists but is not trusted for code signing: run the setup again
  | "unsupported" // this operating system has no backend yet
  | "plan_changed" // login: the apps to quit changed since the plan was shown
  | "cancelled"
  | "failed";

/** What every command rejects with. */
export interface ApiError {
  code: ErrorCode;
  message: string;
}

// ---- icons --------------------------------------------------------------------------------------

/** `#RRGGBB`. */
export type HexColor = string;

export type IconSpec =
  | { type: "preset"; bg: HexColor; star: HexColor; badge?: string }
  | { type: "custom"; png_path: string; badge?: string };

export interface PresetInfo {
  id: string;
  label: string;
  bg: HexColor;
  star: HexColor;
}

// ---- status -------------------------------------------------------------------------------------

export interface BaseInfo {
  path: string;
  version: string;
}

/** State of the self-signed "Doppel Local Signing" certificate on this Mac. */
export type LocalSigningState =
  | { state: "missing" }
  | { state: "present"; sha1: string; expires: string | null }
  | { state: "untrusted"; sha1: string }
  | {
      state: "expiring";
      sha1: string;
      expires: string | null;
      /** Zero or negative once it has expired. */
      days_left: number;
    };

export interface SigningStatus {
  /** `doppel-local`, `adhoc` or `identity:<name-or-sha1>`. */
  choice: string;
  ready: boolean;
  /** The certificate is in the keychain (trusted or not). */
  local_identity_exists: boolean;
  local: LocalSigningState;
  message: string | null;
}

/** What `setup_local_signing` did. */
export type SetupAction =
  "created" | "trust_repaired" | "renewed" | "already_ready";

/** Answer of `setup_local_signing`. */
export interface SetupSigningResult {
  action: SetupAction;
  signing: SigningStatus;
}

/** What `~/.local/bin/doppel` is (the "install the doppel command" feature). */
export type CliLinkState =
  | { state: "not_installed" }
  | { state: "installed" }
  | { state: "points_elsewhere"; target: string }
  | { state: "blocked" };

/** Answer of `cli_install_status`, `install_cli` and `uninstall_cli`. */
export interface CliInstallStatus {
  /** This copy of the app ships `doppel` and runs from a stable place. */
  available: boolean;
  unavailable_reason: string | null;
  /** Written with `~` for the home folder. */
  link_path: string;
  bin_dir: string;
  target: string | null;
  link: CliLinkState;
  /** The folder is on the PATH of a new terminal (best effort). */
  on_path: boolean;
}

/** Answer of `get_status` and payload of the `base-app-changed` event. */
export type InstanceStrategy = "bundle_copy" | "shortcut";

export interface AppStatus {
  app_version: string;
  /** `macos`, `windows` or `linux`. */
  platform: string;
  supported: boolean;
  /** Copies of Claude (macOS) or shortcuts to the installed one (Windows). */
  strategy: InstanceStrategy;
  /** `null` means Claude Desktop is missing: show the welcome screen. */
  base: BaseInfo | null;
  base_error: string | null;
  instance_count: number;
  max_instances: number;
  can_create: boolean;
  signing: SigningStatus;
}

// ---- instances ----------------------------------------------------------------------------------

export type InstanceStatus =
  "up_to_date" | "outdated" | "missing_app" | "broken";

export interface InstanceView {
  id: string;
  name: string;
  slug: string;
  bundle_id: string;
  app_path: string;
  data_dir: string;
  built_from_version: string | null;
  base_version: string | null;
  skipped_version: string | null;
  status: InstanceStatus;
  status_detail: string | null;
  update_check: boolean;
  claude_config_dir: string | null;
  icon: IconSpec;
  running: boolean;
}

/**
 * The installed official Claude app, shown read-only before the instances. Doppel only opens it: it never changes,
 * rebuilds, signs or deletes it, and it does not count toward the instance limit.
 */
export interface OfficialApp {
  /** `Claude`. */
  name: string;
  path: string;
  version: string;
  running: boolean;
}

export interface InstanceList {
  base_version: string | null;
  max_instances: number;
  /** `null` when Claude Desktop is not installed. Never part of `instances`. */
  official: OfficialApp | null;
  instances: InstanceView[];
}

export interface CreateInstanceRequest {
  name: string;
  /** Omitted: the default preset. */
  icon?: IconSpec;
  /** Omitted: the `default_update_check` setting. */
  update_check?: boolean;
  claude_config_dir?: string;
  launch?: boolean;
}

export type ConfigDirChange =
  { action: "keep" } | { action: "set"; path: string } | { action: "clear" };

/** Omitted fields leave their setting alone. */
export interface EditInstanceRequest {
  name?: string;
  /** The complete wanted icon (body and badge); parts equal to the current icon change nothing. */
  icon?: IconSpec;
  update_check?: boolean;
  claude_config_dir?: ConfigDirChange;
}

export interface BuildResult {
  instance: InstanceView;
  warnings: string[];
  /** `false` for an edit that only touched the store (no build ran). */
  rebuilt: boolean;
}

/** Answer of `delete_instance`. */
export interface DeleteResult {
  data_kept: boolean;
  /** The instance was remembered and can be brought back with `restore_kept_profile`. */
  restorable: boolean;
  /** Non-fatal problems, for example an app that was not this instance's and was left in place. */
  warnings: string[];
}

/** A deleted instance whose login and data folder were kept (`doppel list --kept --json`). */
export interface KeptProfile {
  id: string;
  name: string;
  slug: string;
  bundle_id: string;
  data_dir: string;
  /** `false`: the folder is gone, so the profile can only be forgotten. */
  data_exists: boolean;
  icon: IconSpec;
  claude_config_dir: string | null;
  update_check: boolean;
  /** RFC 3339, UTC. */
  deleted_at: string;
}

export interface RebuildItem {
  id: string;
  name: string;
  ok: boolean;
  warnings: string[];
  error: ApiError | null;
}

export interface RebuildSummary {
  items: RebuildItem[];
}

// ---- login --------------------------------------------------------------------------------------

export interface InstanceRef {
  id: string;
  slug: string;
  name: string;
}

export interface QuitItem {
  label: string;
  /** Quitting the official app ends the user's session there: say so in the confirmation. */
  official: boolean;
}

/** `paste_link`: nothing is quit; sign in with an e-mail code or paste the link (Windows). */
export type LoginMode = "quit_others" | "paste_link";

export interface LoginPlan {
  mode: LoginMode;
  target: InstanceRef;
  to_quit: QuitItem[];
}

export interface LoginResult {
  quit: string[];
  target: InstanceRef;
}

// ---- doctor, settings, signing --------------------------------------------------------------------

export type CheckStatus = "pass" | "warn" | "fail";

export interface Check {
  /** `global` or the name of an instance. */
  scope: string;
  name: string;
  status: CheckStatus;
  detail: string;
}

export interface NativeHost {
  browser: string;
  manifest: string;
  host_name: string | null;
  binary_path: string;
  app_path: string;
  kind: "instance" | "official" | "other";
  instance: string | null;
  app_exists: boolean;
}

export interface DoctorReport {
  checks: Check[];
  native_hosts: NativeHost[];
}

export interface SettingsView {
  /** `null`: autodetect. */
  base_app_path: string | null;
  /** `doppel-local`, `adhoc` or `identity:<name-or-sha1>`. */
  signing: string;
  max_instances: number;
  default_update_check: boolean;
  /** Whether Doppel looks for a newer release of itself when it opens. */
  check_app_updates: boolean;
}

export type SettingKey =
  | "base-app-path"
  | "signing"
  | "max-instances"
  | "default-update-check"
  | "check-app-updates";

// ---- updates of Doppel itself -------------------------------------------------------------------

/**
 * How an available update can be installed here: `automatic` (download, check, install, reopen), `no_build` (the
 * release has no file for this computer) or `manual` (this copy cannot replace itself; `reason` says why).
 */
export type InstallSupport = "automatic" | "no_build" | "manual";

/** The answer of `check_for_update`. */
export interface UpdateCheck {
  current_version: string;
  latest_version: string;
  /** Whether the latest release is newer than the running app. */
  available: boolean;
  /** The GitHub page of the latest release. */
  release_url: string;
  install: InstallSupport;
  reason: string | null;
}

export type UpdatePhase =
  "downloading" | "verifying" | "installing" | "restarting";

/** Payload of `update-progress`. */
export interface UpdateProgress {
  phase: UpdatePhase;
}

export interface SigningIdentity {
  name: string;
  sha1: string;
}

// ---- events -------------------------------------------------------------------------------------

export type BuildStep =
  | "validate"
  | "copy"
  | "wrap"
  | "plist"
  | "icon"
  | "sign"
  | "verify"
  | "swap"
  | "register"
  | "done";

export type Operation =
  "create" | "edit" | "rebuild" | "rebuild_outdated" | "adopt" | "restore";

/**
 * `build-progress`. The key is the one the command was called with: the requested name for
 * `create_instance`, the instance id for each instance of `rebuild_outdated`.
 */
export interface BuildProgress {
  instanceKey: string;
  step: BuildStep;
  /** Zero-based; the bar position is `index / (total - 1)`. */
  index: number;
  total: number;
  /** English text of the step. */
  label: string;
}

export interface BuildFinished {
  instanceKey: string;
  operation: Operation;
  result: BuildResult;
}

export interface BuildFailed {
  instanceKey: string;
  operation: Operation;
  error: ApiError;
}
