// Typed wrappers around the Tauri commands and events of the backend.
//
// Every command rejects with an `ApiError` (`{ code, message }`); use `isApiError` to narrow a caught value.
// While a create/edit/rebuild runs, the backend emits `build-progress` events and ends with `build-finished`
// or `build-failed`; subscribe with `onBuildProgress` & co. *before* calling the command.
//
// Outside Tauri (a plain browser, `pnpm dev`, the unit tests) every call goes to the in-memory mock backend of
// `mock.ts`, which is loaded lazily and so never runs (nor ships in the startup path) inside the real app.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { openUrl as openUrlWithOpener } from "@tauri-apps/plugin-opener";

import type {
  ApiError,
  AppStatus,
  BaseInfo,
  BuildFailed,
  BuildFinished,
  BuildProgress,
  BuildResult,
  CliInstallStatus,
  CreateInstanceRequest,
  DeleteResult,
  DoctorReport,
  EditInstanceRequest,
  ErrorCode,
  IconSpec,
  InstanceList,
  KeptProfile,
  LoginPlan,
  LoginResult,
  PresetInfo,
  RebuildSummary,
  SettingKey,
  SettingsView,
  SetupSigningResult,
  SigningIdentity,
  SigningStatus,
  UpdateCheck,
  UpdateProgress,
} from "./types";

export type * from "./types";

const ERROR_CODES: readonly ErrorCode[] = [
  "claude_missing",
  "busy",
  "invalid",
  "not_found",
  "running",
  "signing_missing",
  "signing_untrusted",
  "unsupported",
  "plan_changed",
  "cancelled",
  "failed",
];

/** Whether the page runs inside the Tauri webview (otherwise the mock backend answers). */
export const inTauri = (): boolean =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

type MockModule = typeof import("./mock");
let mockModule: Promise<MockModule> | undefined;
const loadMock = (): Promise<MockModule> => (mockModule ??= import("./mock"));

const call = async <T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> =>
  inTauri()
    ? invoke<T>(command, args)
    : ((await loadMock()).mock.invoke(command, args) as Promise<T>);

const subscribe = async <T>(
  event: string,
  handler: (payload: T) => void,
): Promise<UnlistenFn> =>
  inTauri()
    ? listen<T>(event, (e) => handler(e.payload))
    : (await loadMock()).mock.listen(
        event,
        handler as (payload: unknown) => void,
      );

/** Whether a caught value is the `{ code, message }` error of a command. */
export function isApiError(value: unknown): value is ApiError {
  if (typeof value !== "object" || value === null) return false;
  const { code, message } = value as Record<string, unknown>;
  return (
    typeof message === "string" &&
    typeof code === "string" &&
    ERROR_CODES.includes(code as ErrorCode)
  );
}

/** Turns anything thrown by a command into an `ApiError`. */
export function toApiError(value: unknown): ApiError {
  if (isApiError(value)) return value;
  return {
    code: "failed",
    message: value instanceof Error ? value.message : String(value),
  };
}

// ---- commands -----------------------------------------------------------------------------------

/** Is Claude Desktop installed, how many instances exist, is signing ready. */
export const getStatus = () => call<AppStatus>("get_status");

export const listInstances = () => call<InstanceList>("list_instances");

/** Opens the official Claude app on its own profile (or brings it to the front). Nothing about it is changed. */
export const openOfficialApp = () => call<void>("open_official_app");

/** Asks the official Claude app to quit, as its own Quit would. */
export const quitOfficialApp = () => call<void>("quit_official_app");

/** The icon of the official Claude app as it is: a 256 px PNG, base64 without the `data:` prefix. */
export const officialIcon = () => call<string>("official_icon");

/** Builds a new instance. Rejects with `busy` while another build runs. */
export const createInstance = (req: CreateInstanceRequest) =>
  call<BuildResult>("create_instance", { req });

/** `key` is an id, slug or name. Rebuilds only when the name or the icon changed. */
export const editInstance = (key: string, req: EditInstanceRequest) =>
  call<BuildResult>("edit_instance", { key, req });

/**
 * Adopts a hand-made copy of Claude (wrapper script + `Claude-bin`) and rebuilds it with the launcher, keeping
 * its login and data. Build events use the path as `instanceKey`.
 */
export const adoptInstance = (path: string) =>
  call<BuildResult>("adopt_instance", { path });

export const rebuildInstance = (key: string, launch = false) =>
  call<BuildResult>("rebuild_instance", { key, launch });

/** Rebuilds every outdated instance; per-instance failures are in the summary, not thrown. */
export const rebuildOutdated = () => call<RebuildSummary>("rebuild_outdated");

/**
 * App and (unless `keepData`) data go to the Trash. With `keepData` the instance is remembered (`restorable`),
 * so `restoreKeptProfile` can bring it back with the same login and permissions.
 */
export const deleteInstance = (key: string, keepData = true) =>
  call<DeleteResult>("delete_instance", { key, keepData });

/** Deleted instances whose login and data were kept, oldest first. */
export const listKeptProfiles = () => call<KeptProfile[]>("list_kept_profiles");

/**
 * Brings a kept profile (id, slug or name) back as an instance with the same bundle id and data folder, and
 * builds it. `name` replaces the old name. Build events use `key` as `instanceKey`.
 */
export const restoreKeptProfile = (key: string, name?: string) =>
  call<BuildResult>("restore_kept_profile", { key, name: name ?? null });

/** Drops a kept profile. Only the record goes: the data folder stays on disk. */
export const forgetKeptProfile = (key: string) =>
  call<void>("forget_kept_profile", { key });

export const openInstance = (key: string) =>
  call<void>("open_instance", { key });

export const quitInstance = (key: string) =>
  call<void>("quit_instance", { key });

/** Hands a pasted `claude://` sign-in link to an instance (login mode `paste_link`). Never log or keep the link. */
export const loginPaste = (key: string, link: string) =>
  call<void>("login_paste", { key, link });

/** Which running apps would be quit to sign in to `key`. Show it and ask before `loginExecute`. */
export const loginPlan = (key: string) =>
  call<LoginPlan>("login_plan", { key });

/**
 * Quits the apps of the plan and opens the instance. Pass the plan the user confirmed: if something else is
 * running by now, it rejects with `plan_changed` instead of quitting it.
 */
export const loginExecute = (key: string, confirmed?: LoginPlan) =>
  call<LoginResult>("login_execute", {
    key,
    confirmed: confirmed ? confirmed.to_quit.map((item) => item.label) : null,
  });

export const doctor = () => call<DoctorReport>("doctor");

export const getSettings = () => call<SettingsView>("get_settings");

/** Returns the settings afterwards. `base-app-path` takes a path (validated) or `auto`. */
export const setSetting = (key: SettingKey, value: string | number | boolean) =>
  call<SettingsView>("set_setting", {
    key,
    value: typeof value === "boolean" ? (value ? "on" : "off") : String(value),
  });

export const listPresets = () => call<PresetInfo[]>("list_presets");

/** A 256 px PNG, base64 without the `data:` prefix. Use `previewDataUrl` for an `<img src>`. */
export const previewIcon = (spec: IconSpec) =>
  call<string>("preview_icon", { spec });

export const previewDataUrl = async (spec: IconSpec) =>
  `data:image/png;base64,${await previewIcon(spec)}`;

/** Validates an app as the official Claude app (not a Doppel instance) and saves it in the settings. */
export const pickBaseApp = (path: string) =>
  call<BaseInfo>("pick_base_app", { path });

/** Opens https://claude.ai/download in the default browser. */
export const openDownloadPage = () => call<void>("open_download_page");

export const signingIdentities = () =>
  call<SigningIdentity[]>("signing_identities");

/** The state of the signing certificate and whether builds can sign (read-only). */
export const signingStatus = () => call<SigningStatus>("signing_status");

/**
 * Creates the "Doppel Local Signing" certificate in the login keychain and trusts it for code signing, or adds
 * the trust again when only that is missing. Call it only from a button the user pressed: macOS asks for the
 * password. `renew` replaces an expiring certificate (privacy permissions then have to be granted again).
 * Rejects with `busy` while a build runs.
 */
export const setupLocalSigning = (renew = false) =>
  call<SetupSigningResult>("setup_local_signing", { renew });

/** Whether `~/.local/bin/doppel` is linked to this app, and whether that folder is on the PATH. */
export const cliInstallStatus = () =>
  call<CliInstallStatus>("cli_install_status");

/**
 * Links `~/.local/bin/doppel` to the `doppel` inside this app. Rejects with `invalid` when a regular file is in
 * the way, or when the link points elsewhere and `replace` is false. Only call it from a button.
 */
export const installCli = (replace = false) =>
  call<CliInstallStatus>("install_cli", { replace });

/** Removes the link when it points at this app (or nowhere). */
export const uninstallCli = () => call<CliInstallStatus>("uninstall_cli");

/** Looks for a newer release of Doppel for Claude on GitHub (only its `SHA256SUMS.txt` is downloaded). */
export const checkForUpdate = () => call<UpdateCheck>("check_for_update");

/**
 * Downloads, checks and installs the update the last check found, then the app quits and opens again (events:
 * `update-progress`). Only call it from a button. Rejects with `busy` while a build runs.
 */
export const installUpdate = () => call<void>("install_update");

// ---- file pickers and links ---------------------------------------------------------------------

type PickKind = "image" | "claude-app" | "copy" | "folder";

async function pick(kind: PickKind): Promise<string | null> {
  if (!inTauri()) return (await loadMock()).mock.pick(kind);
  const options =
    kind === "image"
      ? {
          filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg"] }],
        }
      : kind === "folder"
        ? { directory: true }
        : {
            defaultPath: "/Applications",
            filters: [{ name: "Applications", extensions: ["app"] }],
          };
  const picked = await open({
    multiple: false,
    directory: kind === "folder",
    ...options,
  });
  return typeof picked === "string" ? picked : null;
}

/** Lets the user choose a hand-made copy of Claude to import; `null` when cancelled. */
export const pickCopyPath = () => pick("copy");

/** Lets the user choose a folder (for the Claude Code settings of an instance); `null` when cancelled. */
export const pickFolder = () => pick("folder");

/** Opens a web page in the default browser (only GitHub links are allowed by the capability). */
export async function openUrl(url: string): Promise<void> {
  if (inTauri()) await openUrlWithOpener(url);
  else window.open(url, "_blank", "noopener");
}

/** Lets the user choose a PNG or JPEG for a custom icon; `null` when cancelled. */
export const pickIconImage = () => pick("image");

/** Lets the user choose a Claude.app that is not in the usual places; `null` when cancelled. */
export const pickClaudeAppPath = () => pick("claude-app");

// ---- events -------------------------------------------------------------------------------------

export const onBuildProgress = (
  handler: (event: BuildProgress) => void,
): Promise<UnlistenFn> => subscribe<BuildProgress>("build-progress", handler);

export const onBuildFinished = (
  handler: (event: BuildFinished) => void,
): Promise<UnlistenFn> => subscribe<BuildFinished>("build-finished", handler);

export const onBuildFailed = (
  handler: (event: BuildFailed) => void,
): Promise<UnlistenFn> => subscribe<BuildFailed>("build-failed", handler);

/** Where an update of Doppel itself is. */
export const onUpdateProgress = (
  handler: (event: UpdateProgress) => void,
): Promise<UnlistenFn> => subscribe<UpdateProgress>("update-progress", handler);

/** "Check for Updates…" was chosen in the app menu (macOS). */
export const onMenuCheckForUpdates = (
  handler: () => void,
): Promise<UnlistenFn> => subscribe<null>("menu-check-for-updates", handler);

/** Claude Desktop appeared or disappeared in `/Applications` or `~/Applications`. */
export const onBaseAppChanged = (
  handler: (status: AppStatus) => void,
): Promise<UnlistenFn> => subscribe<AppStatus>("base-app-changed", handler);

// ---- window ------------------------------------------------------------------------------------

/** Whether the window material (vibrancy) is behind the page, so the sidebar may be transparent. Never in a browser. */
export const windowVibrancy = async (): Promise<boolean> =>
  inTauri() ? invoke<boolean>("window_vibrancy").catch(() => false) : false;

/** Calls `handler` whenever the window gains or loses focus. Returns the function that stops listening. */
export const onWindowFocus = async (
  handler: (focused: boolean) => void,
): Promise<UnlistenFn> => {
  if (inTauri()) {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    return getCurrentWindow().onFocusChanged((e) => handler(e.payload));
  }
  const focus = () => handler(true);
  const blur = () => handler(false);
  window.addEventListener("focus", focus);
  window.addEventListener("blur", blur);
  return () => {
    window.removeEventListener("focus", focus);
    window.removeEventListener("blur", blur);
  };
};
