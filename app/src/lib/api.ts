// Typed wrappers around the Tauri commands and events of the backend.
//
// Every command rejects with an `ApiError` (`{ code, message }`); use `isApiError` to narrow a caught value.
// While a create/edit/rebuild runs, the backend emits `build-progress` events and ends with `build-finished`
// or `build-failed`; subscribe with `onBuildProgress` & co. *before* calling the command.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";

import type {
  ApiError,
  AppStatus,
  BaseInfo,
  BuildFailed,
  BuildFinished,
  BuildProgress,
  BuildResult,
  CreateInstanceRequest,
  DoctorReport,
  EditInstanceRequest,
  ErrorCode,
  IconSpec,
  InstanceList,
  LoginPlan,
  LoginResult,
  PresetInfo,
  RebuildSummary,
  SettingKey,
  SettingsView,
  SigningIdentity,
} from "./types";

export type * from "./types";

const ERROR_CODES: readonly ErrorCode[] = [
  "claude_missing",
  "busy",
  "invalid",
  "not_found",
  "running",
  "signing_missing",
  "unsupported",
  "plan_changed",
  "cancelled",
  "failed",
];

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
export const getStatus = () => invoke<AppStatus>("get_status");

export const listInstances = () => invoke<InstanceList>("list_instances");

/** Builds a new instance. Rejects with `busy` while another build runs. */
export const createInstance = (req: CreateInstanceRequest) =>
  invoke<BuildResult>("create_instance", { req });

/** `key` is an id, slug or name. Rebuilds only when the name or the icon changed. */
export const editInstance = (key: string, req: EditInstanceRequest) =>
  invoke<BuildResult>("edit_instance", { key, req });

export const rebuildInstance = (key: string, launch = false) =>
  invoke<BuildResult>("rebuild_instance", { key, launch });

/** Rebuilds every outdated instance; per-instance failures are in the summary, not thrown. */
export const rebuildOutdated = () => invoke<RebuildSummary>("rebuild_outdated");

/** App and (unless `keepData`) data go to the Trash. */
export const deleteInstance = (key: string, keepData = true) =>
  invoke<void>("delete_instance", { key, keepData });

export const openInstance = (key: string) =>
  invoke<void>("open_instance", { key });

export const quitInstance = (key: string) =>
  invoke<void>("quit_instance", { key });

/** Which running apps would be quit to sign in to `key`. Show it and ask before `loginExecute`. */
export const loginPlan = (key: string) =>
  invoke<LoginPlan>("login_plan", { key });

/**
 * Quits the apps of the plan and opens the instance. Pass the plan the user confirmed: if something else is
 * running by now, it rejects with `plan_changed` instead of quitting it.
 */
export const loginExecute = (key: string, confirmed?: LoginPlan) =>
  invoke<LoginResult>("login_execute", {
    key,
    confirmed: confirmed ? confirmed.to_quit.map((item) => item.label) : null,
  });

export const doctor = () => invoke<DoctorReport>("doctor");

export const getSettings = () => invoke<SettingsView>("get_settings");

/** Returns the settings afterwards. `base-app-path` takes a path (validated) or `auto`. */
export const setSetting = (key: SettingKey, value: string | number | boolean) =>
  invoke<SettingsView>("set_setting", {
    key,
    value: typeof value === "boolean" ? (value ? "on" : "off") : String(value),
  });

export const listPresets = () => invoke<PresetInfo[]>("list_presets");

/** A 256 px PNG, base64 without the `data:` prefix. Use `previewDataUrl` for an `<img src>`. */
export const previewIcon = (spec: IconSpec) =>
  invoke<string>("preview_icon", { spec });

export const previewDataUrl = async (spec: IconSpec) =>
  `data:image/png;base64,${await previewIcon(spec)}`;

/** Validates an app as the official Claude app (not a Doppel instance) and saves it in the settings. */
export const pickBaseApp = (path: string) =>
  invoke<BaseInfo>("pick_base_app", { path });

/** Opens https://claude.ai/download in the default browser. */
export const openDownloadPage = () => invoke<void>("open_download_page");

export const signingIdentities = () =>
  invoke<SigningIdentity[]>("signing_identities");

// ---- file pickers -------------------------------------------------------------------------------

/** Lets the user choose a PNG or JPEG for a custom icon; `null` when cancelled. */
export async function pickIconImage(): Promise<string | null> {
  const picked = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "Images", extensions: ["png", "jpg", "jpeg"] }],
  });
  return typeof picked === "string" ? picked : null;
}

/** Lets the user choose a Claude.app that is not in the usual places; `null` when cancelled. */
export async function pickClaudeAppPath(): Promise<string | null> {
  const picked = await open({
    multiple: false,
    directory: false,
    defaultPath: "/Applications",
    filters: [{ name: "Applications", extensions: ["app"] }],
  });
  return typeof picked === "string" ? picked : null;
}

// ---- events -------------------------------------------------------------------------------------

export const onBuildProgress = (
  handler: (event: BuildProgress) => void,
): Promise<UnlistenFn> =>
  listen<BuildProgress>("build-progress", (e) => handler(e.payload));

export const onBuildFinished = (
  handler: (event: BuildFinished) => void,
): Promise<UnlistenFn> =>
  listen<BuildFinished>("build-finished", (e) => handler(e.payload));

export const onBuildFailed = (
  handler: (event: BuildFailed) => void,
): Promise<UnlistenFn> =>
  listen<BuildFailed>("build-failed", (e) => handler(e.payload));

/** Claude Desktop appeared or disappeared in `/Applications` or `~/Applications`. */
export const onBaseAppChanged = (
  handler: (status: AppStatus) => void,
): Promise<UnlistenFn> =>
  listen<AppStatus>("base-app-changed", (e) => handler(e.payload));
