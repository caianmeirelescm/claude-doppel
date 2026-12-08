// The state of the app and the actions that change it. One `AppStore` is created by `App.svelte` and handed to
// the components through a Svelte context, so tests can mount the app with a fresh store every time.

import { getContext, setContext } from "svelte";
import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { UnlistenFn } from "@tauri-apps/api/event";

import * as api from "./api";
import type {
  ApiError,
  AppStatus,
  BuildResult,
  CreateInstanceRequest,
  EditInstanceRequest,
  IconSpec,
  InstanceList,
  InstanceView,
  KeptProfile,
  PresetInfo,
  RebuildSummary,
  SettingKey,
  SettingsView,
  UpdateCheck,
  UpdatePhase,
} from "./api";
import { strings } from "./strings";

/** How often the instance list is refreshed while the window is visible. */
const REFRESH_INTERVAL_MS = 4000;
/** After an icon fails to render, how long until it is tried again; the wait doubles up to the maximum. */
const ICON_RETRY_FIRST_MS = REFRESH_INTERVAL_MS;
const ICON_RETRY_MAX_MS = 60_000;

export type View = "instances" | "settings" | "about";
export type BuildKind =
  "create" | "edit" | "rebuild" | "rebuild_all" | "adopt" | "restore";

/** The build that runs (or just failed) right now. The backend runs one at a time. */
export interface BuildState {
  kind: BuildKind;
  /** The key the command was called with (name, instance id or path). */
  key: string;
  /** The key of the last progress event: differs from `key` for "update all". */
  activeKey: string;
  progress: { index: number; total: number; label: string } | null;
  running: boolean;
  error: ApiError | null;
  /** Runs the same build again (the "Retry" button). */
  retry: (() => Promise<unknown>) | null;
}

export type Dialog =
  | { type: "form"; mode: "create" }
  | { type: "form"; mode: "edit"; instance: InstanceView }
  | { type: "delete"; instance: InstanceView }
  | { type: "login"; instance: InstanceView }
  | { type: "import"; path: string }
  | { type: "restore" };

export interface Toast {
  id: number;
  kind: "info" | "error" | "warn";
  text: string;
}

/** The text to show for an error of a command. */
export function errorText(error: ApiError): string {
  if (error.code === "busy") return strings.common.busy;
  return error.message || strings.common.unexpected;
}

const iconKey = (spec: IconSpec) => JSON.stringify(spec);

export class AppStore {
  status = $state<AppStatus | null>(null);
  list = $state<InstanceList | null>(null);
  settings = $state<SettingsView | null>(null);
  /** Deleted instances whose login and data were kept, so they can be restored. */
  kept = $state<KeptProfile[]>([]);
  presets = $state<PresetInfo[]>([]);
  loading = $state(true);
  loadError = $state<string | null>(null);
  /** Claude Desktop was seen at least once: from then on a missing app is a banner, not the welcome screen. */
  seenClaude = $state(false);
  view = $state<View>("instances");
  dialog = $state<Dialog | null>(null);
  build = $state<BuildState | null>(null);
  summary = $state<RebuildSummary | null>(null);
  toasts = $state<Toast[]>([]);
  /** The signing setup is waiting for macOS (the password dialog). */
  signingBusy = $state(false);
  /** Why the last signing setup failed; `null` after a success. */
  signingError = $state<string | null>(null);
  /** Rendered icons (data URLs) by spec; shared by the cards and the editor. */
  icons = $state<Record<string, string>>({});
  /** The icon of the official app (a data URL); `null` until it is read, or when it cannot be. */
  officialIcon = $state<string | null>(null);
  /** What the last check for a newer Doppel found; `null` until one succeeded. */
  update = $state<UpdateCheck | null>(null);
  /** A check for a newer Doppel is running. */
  updateChecking = $state(false);
  /** Why the last check (one the user asked for) or the last update failed. */
  updateError = $state<string | null>(null);
  /** Where the update of Doppel is; `null` when none runs. */
  updatePhase = $state<UpdatePhase | null>(null);
  /** The user asked for a check (button or app menu), so its result is shown even when nothing is new. */
  updateRequested = $state(false);
  /** The user asked for a check while the one made at start was still running: that one reports like a manual one. */
  private manualJoined = false;

  private unlisten: UnlistenFn[] = [];
  private poll: ReturnType<typeof setInterval> | undefined;
  private pendingIcons = new SvelteSet<string>();
  /** Icons whose rendering failed, and when to try again. Removing a key makes its components ask again. */
  private failedIcons = new SvelteMap<string, number>();
  /** How long to wait after the next failure of an icon. */
  private iconRetryDelays = new SvelteMap<string, number>();
  private toastId = 0;
  /** Which install of the official app `officialIcon` belongs to (path and version). */
  private officialIconKey: string | null = null;
  /** After the official icon failed: when to try again, and how long to wait after the next failure. */
  private officialIconRetryAt = 0;
  private officialIconDelay = ICON_RETRY_FIRST_MS;
  private disposed = false;

  // ---- derived ----------------------------------------------------------------------------------

  instances = $derived(this.list?.instances ?? []);
  /** The installed official Claude app: read-only, not an instance, outside the limit. */
  official = $derived(this.list?.official ?? null);
  /** A newer Doppel for Claude was found. */
  updateAvailable = $derived(this.update?.available === true);
  outdated = $derived(this.instances.filter((i) => i.status === "outdated"));
  claudeMissing = $derived(this.status !== null && this.status.base === null);
  /** Instances are shortcuts to the installed Claude: nothing to sign, update or import. */
  shortcut = $derived(this.status?.strategy === "shortcut");
  unsupported = $derived(this.status !== null && !this.status.supported);
  /** The blocking welcome screen: Claude is missing and the user has not got past it yet. */
  showWelcome = $derived(
    this.status !== null &&
      (this.unsupported || (this.claudeMissing && !this.seenClaude)),
  );
  busy = $derived(this.build?.running === true);
  count = $derived(this.status?.instance_count ?? this.instances.length);
  max = $derived(this.status?.max_instances ?? this.list?.max_instances ?? 10);
  limitReached = $derived(this.count >= this.max);
  /** The default local certificate is selected but not usable yet: every build would fail until setup. */
  needsSigning = $derived(
    !this.shortcut &&
      this.status?.signing.choice === "doppel-local" &&
      this.status.signing.ready === false,
  );
  canBuild = $derived(
    this.status?.base != null && !this.busy && !this.needsSigning,
  );
  canCreate = $derived(
    this.status?.can_create === true &&
      !this.limitReached &&
      !this.busy &&
      !this.needsSigning,
  );

  // ---- lifecycle --------------------------------------------------------------------------------

  /** Subscribes to the backend events and loads everything. */
  async init(): Promise<void> {
    const handlers = await Promise.all([
      api.onBuildProgress((p) => {
        const build = this.build;
        if (!build) return;
        build.activeKey = p.instanceKey;
        build.progress = { index: p.index, total: p.total, label: p.label };
      }),
      api.onBuildFailed((f) => {
        const build = this.build;
        if (build?.running && build.kind !== "rebuild_all")
          build.error = f.error;
      }),
      api.onBuildFinished(() => {
        // The command that started the build refreshes the lists when it returns.
      }),
      api.onUpdateProgress((p) => {
        if (this.updatePhase) this.updatePhase = p.phase;
      }),
      api.onMenuCheckForUpdates(() => {
        this.view = "settings";
        void this.checkForUpdate(true);
      }),
      api.onBaseAppChanged((status) => {
        void this.applyStatus(status);
      }),
      // Instances are opened and quit outside Doppel (Dock, Cmd+Q): refresh when the window comes back.
      api.onWindowFocus((focused) => {
        if (focused) void this.refreshQuietly();
      }),
    ]);
    if (this.disposed) {
      handlers.forEach((stop) => stop());
      return;
    }
    this.unlisten = handlers;
    // ...and while it stays in front, so "Running" never sticks after an app was quit.
    this.poll = setInterval(
      () => void this.refreshQuietly(),
      REFRESH_INTERVAL_MS,
    );
    await this.load();
    if (this.settings?.check_app_updates) void this.checkForUpdate(false);
  }

  /** Refreshes the lists unless a build is running or the window is hidden. */
  private async refreshQuietly(): Promise<void> {
    if (this.busy || this.disposed || document.visibilityState === "hidden")
      return;
    this.retryFailedIcons();
    await this.refreshLists();
  }

  dispose(): void {
    this.disposed = true;
    clearInterval(this.poll);
    this.unlisten.forEach((stop) => stop());
    this.unlisten = [];
  }

  async load(): Promise<void> {
    this.loading = true;
    this.loadError = null;
    try {
      const [status, list, settings, presets, kept] = await Promise.all([
        api.getStatus(),
        api.listInstances(),
        api.getSettings(),
        api.listPresets(),
        api.listKeptProfiles(),
      ]);
      this.settings = settings;
      this.kept = kept;
      this.presets = presets;
      this.list = list;
      await this.applyStatus(status, false);
    } catch (e) {
      this.loadError = errorText(api.toApiError(e));
    } finally {
      this.loading = false;
    }
  }

  /** Takes a new status (from a command or the `base-app-changed` event). */
  private async applyStatus(status: AppStatus, reload = true): Promise<void> {
    const hadClaude = this.status?.base != null;
    this.status = status;
    if (status.base) this.seenClaude = true;
    if ((hadClaude && !status.base) || (!hadClaude && status.base)) {
      this.failedIcons.clear();
    }
    if (reload) await this.refreshLists();
  }

  async refreshStatus(): Promise<void> {
    await this.applyStatus(await api.getStatus());
  }

  /** The status, the instances and the settings, after anything changed. */
  async refreshLists(): Promise<void> {
    try {
      const [status, list, settings, kept] = await Promise.all([
        api.getStatus(),
        api.listInstances(),
        api.getSettings(),
        api.listKeptProfiles(),
      ]);
      await this.applyStatus(status, false);
      this.list = list;
      this.settings = settings;
      this.kept = kept;
    } catch (e) {
      this.toast("error", errorText(api.toApiError(e)));
    }
  }

  /** "Check again" on the welcome screen and the banner. Returns whether Claude is there now. */
  async checkAgain(): Promise<boolean> {
    await this.refreshStatus();
    return this.status?.base != null;
  }

  // ---- toasts -----------------------------------------------------------------------------------

  toast(kind: Toast["kind"], text: string): void {
    const id = ++this.toastId;
    this.toasts = [...this.toasts, { id, kind, text }];
    setTimeout(() => this.dismissToast(id), kind === "error" ? 9000 : 5000);
  }

  dismissToast(id: number): void {
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  // ---- icons ------------------------------------------------------------------------------------

  /** The cached picture of an icon, or `undefined` until it is rendered. */
  iconUrl(spec: IconSpec): string | undefined {
    return this.icons[iconKey(spec)];
  }

  /**
   * Renders the icon (once per spec) and caches it. A failure is not final: a slow first start, for example, can
   * make it fail once. The icon is tried again later (see `retryFailedIcons`).
   */
  async ensureIcon(spec: IconSpec): Promise<void> {
    const key = iconKey(spec);
    if (
      key in this.icons ||
      this.pendingIcons.has(key) ||
      this.failedIcons.has(key)
    )
      return;
    this.pendingIcons.add(key);
    try {
      this.icons[key] = await api.previewDataUrl(spec);
      this.iconRetryDelays.delete(key);
    } catch {
      const delay = this.iconRetryDelays.get(key) ?? ICON_RETRY_FIRST_MS;
      this.failedIcons.set(key, Date.now() + delay);
      this.iconRetryDelays.set(key, Math.min(delay * 2, ICON_RETRY_MAX_MS));
    } finally {
      this.pendingIcons.delete(key);
    }
  }

  /**
   * Reads the icon of the official app once per install (a new version may bring a new icon). Like an instance
   * icon, a failure is tried again later, after growing waits; the card asks again on every refresh of the list.
   */
  async ensureOfficialIcon(now = Date.now()): Promise<void> {
    const official = this.official;
    if (!official) return;
    const key = `${official.path}
${official.version}`;
    if (this.officialIconKey === key || now < this.officialIconRetryAt) return;
    this.officialIconKey = key;
    try {
      const png = await api.officialIcon();
      if (this.officialIconKey === key) {
        this.officialIcon = `data:image/png;base64,${png}`;
        this.officialIconRetryAt = 0;
        this.officialIconDelay = ICON_RETRY_FIRST_MS;
      }
    } catch {
      if (this.officialIconKey === key) {
        this.officialIcon = null;
        this.officialIconKey = null;
        this.officialIconRetryAt = Date.now() + this.officialIconDelay;
        this.officialIconDelay = Math.min(
          this.officialIconDelay * 2,
          ICON_RETRY_MAX_MS,
        );
      }
    }
  }

  /** Forgets the failures whose wait is over, so the icons showing them are rendered again. */
  private retryFailedIcons(now = Date.now()): void {
    for (const [key, retryAt] of this.failedIcons)
      if (retryAt <= now) this.failedIcons.delete(key);
  }

  // ---- builds -----------------------------------------------------------------------------------

  /**
   * Runs a build command with progress tracking. Resolves with the result, or `null` when it failed (the error
   * is in `build.error` for the dialogs, or in a toast when `inline` is false).
   */
  async runBuild<T>(
    kind: BuildKind,
    key: string,
    work: () => Promise<T>,
    inline = true,
  ): Promise<T | null> {
    if (this.build?.running) {
      this.toast("error", strings.common.busy);
      return null;
    }
    this.build = {
      kind,
      key,
      activeKey: key,
      progress: null,
      running: true,
      error: null,
      retry: () => this.runBuild(kind, key, work, inline),
    };
    try {
      const result = await work();
      this.build = null;
      await this.refreshLists();
      return result;
    } catch (e) {
      const error = api.toApiError(e);
      if (inline) {
        const build = this.build;
        if (build) {
          build.running = false;
          build.error = error;
        }
      } else {
        this.build = null;
        this.toast("error", errorText(error));
      }
      if (error.code === "claude_missing")
        await this.refreshStatus().catch(() => {});
      return null;
    }
  }

  /** Forgets a failed build (closing the dialog). */
  clearBuild(): void {
    if (!this.build?.running) this.build = null;
  }

  private warn(result: BuildResult): void {
    if (result.warnings.length > 0)
      this.toast("warn", strings.toast.withWarnings(result.warnings.length));
  }

  async createInstance(
    req: CreateInstanceRequest,
  ): Promise<BuildResult | null> {
    const result = await this.runBuild("create", req.name, () =>
      api.createInstance(req),
    );
    if (result) {
      this.toast("info", strings.toast.created(result.instance.name));
      this.warn(result);
    }
    return result;
  }

  async editInstance(
    instance: InstanceView,
    req: EditInstanceRequest,
  ): Promise<BuildResult | null> {
    const result = await this.runBuild("edit", instance.id, () =>
      api.editInstance(instance.id, req),
    );
    if (result) {
      this.toast("info", strings.toast.updated(result.instance.name));
      this.warn(result);
    }
    return result;
  }

  async rebuild(instance: InstanceView): Promise<void> {
    const result = await this.runBuild(
      "rebuild",
      instance.id,
      () => api.rebuildInstance(instance.id),
      false,
    );
    if (result) {
      this.toast("info", strings.toast.rebuilt(instance.name));
      this.warn(result);
    }
  }

  async rebuildAll(): Promise<void> {
    this.summary = null;
    const summary = await this.runBuild(
      "rebuild_all",
      "",
      () => api.rebuildOutdated(),
      false,
    );
    if (!summary) return;
    if (summary.items.some((i) => !i.ok)) this.summary = summary;
    else if (summary.items.length > 0)
      this.toast("info", strings.grid.summaryOk(summary.items.length));
  }

  /** Picks an existing hand-made copy and adopts it. */
  async startImport(): Promise<void> {
    if (this.busy) return;
    try {
      const path = await api.pickCopyPath();
      if (!path) return;
      this.dialog = { type: "import", path };
      const result = await this.runBuild("adopt", path, () =>
        api.adoptInstance(path),
      );
      if (result) {
        this.dialog = null;
        this.toast("info", strings.importCopy.done(result.instance.name));
        this.warn(result);
      }
    } catch (e) {
      this.toast("error", errorText(api.toApiError(e)));
    }
  }

  // ---- deleted instances --------------------------------------------------------------------------

  /** Opens the "Restore a deleted instance" dialog (only when there is something to restore). */
  openRestore(): void {
    if (this.kept.length > 0) this.dialog = { type: "restore" };
  }

  /**
   * Brings a deleted instance back with the same bundle id and data folder. Resolves with the result, or `null`
   * when it failed (the error is in `build.error`, for the dialog).
   */
  async restoreKept(
    profile: KeptProfile,
    name?: string,
  ): Promise<BuildResult | null> {
    const result = await this.runBuild("restore", profile.id, () =>
      api.restoreKeptProfile(profile.id, name),
    );
    if (result) {
      this.toast("info", strings.toast.restored(result.instance.name));
      this.warn(result);
    }
    return result;
  }

  /** Drops a kept profile; its data folder stays on disk. Resolves whether it worked. */
  async forgetKept(profile: KeptProfile): Promise<boolean> {
    try {
      await api.forgetKeptProfile(profile.id);
      this.toast(
        "info",
        strings.toast.forgotten(profile.name, profile.data_dir),
      );
      await this.refreshLists();
      return true;
    } catch (e) {
      this.toast("error", errorText(api.toApiError(e)));
      return false;
    }
  }

  // ---- instance actions -------------------------------------------------------------------------

  async deleteInstance(
    instance: InstanceView,
    deleteData: boolean,
  ): Promise<boolean> {
    try {
      const result = await api.deleteInstance(instance.id, !deleteData);
      this.toast(
        "info",
        result.restorable
          ? strings.toast.deletedKept(instance.name)
          : strings.toast.deleted(instance.name),
      );
      if (result.warnings.length > 0)
        this.toast("warn", strings.toast.withWarnings(result.warnings.length));
      await this.refreshLists();
      return true;
    } catch (e) {
      this.toast("error", errorText(api.toApiError(e)));
      return false;
    }
  }

  async open(instance: InstanceView): Promise<void> {
    try {
      await api.openInstance(instance.id);
      await this.refreshLists();
    } catch (e) {
      this.toast("error", errorText(api.toApiError(e)));
    }
  }

  /** Opens the official Claude app (or brings it to the front). Doppel offers nothing else for it. */
  async openOfficial(): Promise<void> {
    try {
      await api.openOfficialApp();
      await this.refreshLists();
    } catch (e) {
      this.toast("error", errorText(api.toApiError(e)));
    }
  }

  async quitOfficial(): Promise<void> {
    try {
      await api.quitOfficialApp();
      this.toast("info", strings.toast.quit(this.official?.name ?? "Claude"));
      await this.refreshLists();
    } catch (e) {
      this.toast("error", errorText(api.toApiError(e)));
    }
  }

  async quit(instance: InstanceView): Promise<void> {
    try {
      await api.quitInstance(instance.id);
      this.toast("info", strings.toast.quit(instance.name));
      await this.refreshLists();
    } catch (e) {
      this.toast("error", errorText(api.toApiError(e)));
    }
  }

  // ---- signing ----------------------------------------------------------------------------------

  /**
   * Creates the Doppel Local Signing certificate (or adds its trust again). Only called from a button: macOS
   * asks for the password. Resolves with the error text when it failed or was cancelled.
   */
  async setupSigning(renew = false): Promise<string | null> {
    if (this.signingBusy) return null;
    this.signingBusy = true;
    this.signingError = null;
    try {
      const result = await api.setupLocalSigning(renew);
      await this.refreshLists();
      const t = strings.signingSetup;
      this.toast(
        result.action === "renewed" ? "warn" : "info",
        result.action === "created"
          ? t.doneCreated
          : result.action === "trust_repaired"
            ? t.doneRepaired
            : result.action === "renewed"
              ? t.doneRenewed
              : t.doneReady,
      );
      return null;
    } catch (e) {
      const text = errorText(api.toApiError(e));
      this.signingError = text;
      await this.refreshLists();
      return text;
    } finally {
      this.signingBusy = false;
    }
  }

  // ---- updates of Doppel itself -----------------------------------------------------------------

  /**
   * Looks for a newer release of Doppel. The check made when the app opens (`manual` false) never shows an
   * error, and announces a new version once with a toast. A manual check asked while another one runs joins it.
   */
  async checkForUpdate(manual = true): Promise<void> {
    if (manual) {
      this.updateRequested = true;
      this.updateError = null;
    }
    if (this.updatePhase) return;
    if (this.updateChecking) {
      if (manual) this.manualJoined = true;
      return;
    }
    this.updateChecking = true;
    try {
      const found = await api.checkForUpdate();
      if (this.disposed) return;
      this.update = found;
      this.updateError = null;
      if (!manual && !this.manualJoined && found.available)
        this.toast(
          "info",
          this.showWelcome
            ? strings.update.toastWelcome(found.latest_version)
            : strings.update.toast(found.latest_version),
        );
    } catch (e) {
      if (manual || this.manualJoined)
        this.updateError = errorText(api.toApiError(e));
    } finally {
      this.updateChecking = false;
      this.manualJoined = false;
    }
  }

  /** Installs the update found by the last check; the app then quits and opens again. Only from a button. */
  async installUpdate(): Promise<void> {
    const found = this.update;
    if (!found?.available || found.install !== "automatic") return;
    if (this.updatePhase || this.busy) return;
    this.updateError = null;
    this.updatePhase = "downloading";
    try {
      await api.installUpdate();
      this.updatePhase = "restarting";
    } catch (e) {
      this.updatePhase = null;
      this.updateError = errorText(api.toApiError(e));
    }
  }

  // ---- settings ---------------------------------------------------------------------------------

  /** Saves one setting. Resolves with the error text when it was refused. */
  async setSetting(
    key: SettingKey,
    value: string | number | boolean,
  ): Promise<string | null> {
    try {
      this.settings = await api.setSetting(key, value);
      await this.refreshLists();
      return null;
    } catch (e) {
      return errorText(api.toApiError(e));
    }
  }
}

const KEY = Symbol("doppel-store");

export const provideStore = (store: AppStore): AppStore =>
  setContext(KEY, store);
export const useStore = (): AppStore => getContext<AppStore>(KEY);
