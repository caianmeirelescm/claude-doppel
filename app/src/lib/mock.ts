// In-memory stand-in for the Tauri backend, used only when the page runs outside Tauri (`pnpm dev` in a normal
// browser, `vite preview`, the unit tests). `api.ts` loads this module lazily, so inside the real app it is
// never evaluated. Everything here is made up: no real paths, accounts or certificates.
//
// Scenarios, picked with the URL query `?mock=<name>`:
//   (none)           Claude is installed, three sample instances
//   claude-missing   Claude Desktop is not installed (welcome screen)
//   empty            Claude is installed, no instances
//   limit            the maximum number of instances is reached
//   no-signing       like the default, but the "Doppel Local Signing" certificate does not exist yet
//   untrusted        the certificate exists but macOS does not trust it for code signing yet
//   expiring         the certificate expires in a few weeks
//   update           a newer Doppel for Claude is released and can be installed from Settings
//   update-manual    a newer Doppel is released, but this copy cannot replace itself (a development build)
//   official-running like the default, with the official Claude app running

import type {
  ApiError,
  AppStatus,
  BuildFailed,
  BuildFinished,
  BuildProgress,
  BuildResult,
  BuildStep,
  Check,
  CliInstallStatus,
  CliLinkState,
  CreateInstanceRequest,
  DeleteResult,
  DoctorReport,
  EditInstanceRequest,
  IconSpec,
  InstanceList,
  InstanceView,
  KeptProfile,
  LoginPlan,
  LocalSigningState,
  LoginResult,
  Operation,
  PresetInfo,
  RebuildSummary,
  SettingsView,
  SetupSigningResult,
  SigningIdentity,
  SigningStatus,
  UpdateCheck,
  UpdatePhase,
} from "./types";
import { onWindows } from "./platform";
import { nameError } from "./validate";

export type Scenario =
  | "default"
  | "claude-missing"
  | "empty"
  | "limit"
  | "no-signing"
  | "untrusted"
  | "expiring"
  | "update"
  | "update-manual"
  | "official-running";

export type PickKind = "image" | "claude-app" | "copy" | "folder";

const SCENARIOS: readonly Scenario[] = [
  "default",
  "claude-missing",
  "empty",
  "limit",
  "no-signing",
  "untrusted",
  "expiring",
  "update",
  "update-manual",
  "official-running",
];

/** The version of Doppel the mock runs, and the one its "newer release" has. */
const APP_VERSION = "0.1.0";
const NEWER_APP_VERSION = "0.2.0";
const RELEASES_URL =
  "https://github.com/caianmeirelescm/claude-doppel/releases/tag/v";

const INSTALLED_VERSION = "1.4.2";
const OLD_VERSION = "1.3.9";
const MAX_NAME_CHARS = 40;

const STEPS: readonly { step: BuildStep; label: string }[] = [
  { step: "validate", label: "Validating" },
  { step: "copy", label: "Copying the app" },
  { step: "wrap", label: "Installing the launcher" },
  { step: "plist", label: "Updating Info.plist" },
  { step: "icon", label: "Rendering the icon" },
  { step: "sign", label: "Signing" },
  { step: "verify", label: "Verifying the signature" },
  { step: "swap", label: "Replacing the old app" },
  { step: "register", label: "Registering the app" },
  { step: "done", label: "Done" },
];

const PRESETS: PresetInfo[] = [
  {
    id: "white-orange",
    label: "White and orange",
    bg: "#FAF9F5",
    star: "#D97757",
  },
  {
    id: "dark-orange",
    label: "Dark and orange",
    bg: "#1F1E1D",
    star: "#D97757",
  },
  { id: "blue-white", label: "Blue", bg: "#3B6FD8", star: "#FFFFFF" },
  { id: "green-white", label: "Green", bg: "#2E8B57", star: "#FFFFFF" },
  { id: "purple-white", label: "Purple", bg: "#7B5CD6", star: "#FFFFFF" },
  { id: "red-white", label: "Red", bg: "#C8433C", star: "#FFFFFF" },
  { id: "teal-white", label: "Teal", bg: "#1F8A8A", star: "#FFFFFF" },
  { id: "amber-dark", label: "Amber", bg: "#F2B134", star: "#1F1E1D" },
];

const LOCAL_IDENTITY = "Doppel Local Signing";
const LOCAL_SHA1 = "C".repeat(40);

const READY: LocalSigningState = {
  state: "present",
  sha1: LOCAL_SHA1,
  expires: "2046-12-02",
};

const err = (code: ApiError["code"], message: string): ApiError => ({
  code,
  message,
});

const inTestRun = (): boolean => {
  try {
    return import.meta.env.MODE === "test";
  } catch {
    return false;
  }
};

const sleep = (ms: number) =>
  ms > 0
    ? new Promise<void>((resolve) => setTimeout(resolve, ms))
    : Promise.resolve();

/** A 1x1 transparent PNG, for environments without a canvas. */
const BLANK_PNG =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

/** Draws the preview of an icon spec on a canvas (a squircle, the star, an optional badge). */
function drawIcon(spec: IconSpec): string {
  if (typeof document === "undefined" || navigator.userAgent.includes("jsdom"))
    return BLANK_PNG;
  const size = 256;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d");
  if (!ctx) return BLANK_PNG;

  const bg = spec.type === "preset" ? spec.bg : "#8A8A93";
  const star = spec.type === "preset" ? spec.star : "#FFFFFF";
  ctx.beginPath();
  ctx.roundRect(8, 8, size - 16, size - 16, 56);
  ctx.fillStyle = bg;
  ctx.fill();

  ctx.save();
  ctx.translate(size / 2, size / 2);
  ctx.fillStyle = star;
  if (spec.type === "preset") {
    // An eight-pointed sparkle, not the real logo: this is only a stand-in.
    ctx.beginPath();
    for (let i = 0; i < 16; i++) {
      const radius = i % 2 === 0 ? 78 : 22;
      const angle = (Math.PI / 8) * i - Math.PI / 2;
      const x = Math.cos(angle) * radius;
      const y = Math.sin(angle) * radius;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.closePath();
    ctx.fill();
  } else {
    ctx.font = "600 44px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText("IMG", 0, 0);
  }
  ctx.restore();

  if (spec.badge) {
    ctx.beginPath();
    ctx.arc(190, 190, 40, 0, Math.PI * 2);
    ctx.fillStyle = "#C9572F";
    ctx.fill();
    ctx.lineWidth = 6;
    ctx.strokeStyle = "#FFFFFF";
    ctx.stroke();
    ctx.fillStyle = "#FFFFFF";
    ctx.font = "700 40px system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(spec.badge, 190, 192);
  }
  return canvas.toDataURL("image/png").split(",")[1] ?? BLANK_PNG;
}

function nameProblem(name: string): string | null {
  const trimmed = name.trim();
  if (!trimmed) return "The name cannot be empty.";
  if ([...trimmed].length > MAX_NAME_CHARS)
    return `The name is too long (${[...trimmed].length} characters, the maximum is ${MAX_NAME_CHARS}).`;
  const forbidden = /[/:\\]|\p{Cc}/u.exec(trimmed);
  if (forbidden)
    return `The name cannot contain ${JSON.stringify(forbidden[0])}.`;
  if (trimmed.startsWith(".")) return "The name cannot start with a dot.";
  if (trimmed.toLowerCase() === "claude")
    return "“Claude” is reserved for the official app; choose another name.";
  return null;
}

const slugify = (name: string) =>
  name
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "") || "instance";

type Listener = (payload: unknown) => void;

/** Knobs for tests and demos. */
export interface MockControl {
  /** Delay of every command, in ms. */
  latencyMs: number;
  /** Delay of every build step, in ms. */
  stepDelayMs: number;
  /** When set, a build waits for it after the third step (to inspect the progress UI). */
  hold: Promise<void> | null;
  /** The next build fails with this error (after a few steps). */
  failNext: ApiError | null;
  /** What the file pickers return; `undefined` means the default path, `null` a cancelled dialog. */
  picks: Partial<Record<PickKind, string | null>>;
  /** The next `setup_local_signing` fails with this error (for example the password dialog was cancelled). */
  failSetup: ApiError | null;
  /** When set, `setup_local_signing` waits for it (to inspect the "working" state). */
  holdSetup: Promise<void> | null;
  /** When set, `preview_icon` waits for it (to inspect the loading state of the preview). */
  holdPreview: Promise<void> | null;
  /** How many of the next `preview_icon` calls fail (a slow first start, for example). */
  failPreviews: number;
  /** How many of the next `official_icon` calls fail. */
  failOfficialIcons: number;
  /** What `~/.local/bin/doppel` is at the start (`reset` puts it back to not installed). */
  cliLink: CliLinkState;
  /** Whether `~/.local/bin` is on the PATH. */
  cliOnPath: boolean;
  /** Whether the mock app ships the command. */
  cliAvailable: boolean;
  /** Apps `login_plan` lists (labels; the official one is `Claude (official app)`); `null` is the default list. */
  running: string[] | null;
  /** What `check_for_update` finds. */
  update: UpdateCheck;
  /** The next `check_for_update` fails with this error (GitHub cannot be reached, ...). */
  failCheck: ApiError | null;
  /** When set, `check_for_update` waits for it before answering (a slow network). */
  holdCheck: Promise<void> | null;
  /** The next `install_update` fails with this error, after the download. */
  failUpdate: ApiError | null;
  /** When set, `install_update` waits for it after the download starts (to inspect the progress). */
  holdUpdate: Promise<void> | null;
  /** Set when `install_update` finished: the real app would quit and open the new version now. */
  restarted: boolean;
}

/** What `check_for_update` finds in a scenario. */
function updateFor(scenario: Scenario): UpdateCheck {
  const newer = scenario === "update" || scenario === "update-manual";
  const latest = newer ? NEWER_APP_VERSION : APP_VERSION;
  return {
    current_version: APP_VERSION,
    latest_version: latest,
    available: newer,
    release_url: RELEASES_URL + latest,
    install: scenario === "update-manual" ? "manual" : "automatic",
    reason:
      scenario === "update-manual"
        ? "This copy of Doppel is a development build, not an installed app."
        : null,
  };
}

class MockBackend {
  readonly control: MockControl;
  private listeners = new Map<string, Set<Listener>>();
  private claude: { path: string; version: string } | null = null;
  /** Whether the official app runs (it is not an instance: Doppel only opens it and asks it to quit). */
  private officialRunning = false;
  private baseError: string | null = null;
  private windows = onWindows;
  private instances: InstanceView[] = [];
  private kept: KeptProfile[] = [];
  private settings: SettingsView = {
    base_app_path: null,
    signing: "doppel-local",
    max_instances: 10,
    default_update_check: true,
    check_app_updates: true,
  };
  private local: LocalSigningState = READY;
  private identities: SigningIdentity[] = [];
  private installTimer: ReturnType<typeof setTimeout> | undefined;
  /** Command log, for tests. */
  readonly calls: { command: string; args?: Record<string, unknown> }[] = [];

  constructor(scenario: Scenario = "default") {
    const test = inTestRun();
    this.control = {
      latencyMs: test ? 0 : 140,
      stepDelayMs: test ? 0 : 320,
      hold: null,
      failNext: null,
      picks: {},
      failSetup: null,
      holdSetup: null,
      holdPreview: null,
      failPreviews: 0,
      failOfficialIcons: 0,
      running: null,
      cliLink: { state: "not_installed" },
      cliOnPath: true,
      cliAvailable: true,
      update: updateFor(scenario),
      failCheck: null,
      holdCheck: null,
      failUpdate: null,
      holdUpdate: null,
      restarted: false,
    };
    this.reset(scenario);
  }

  /** Puts the backend back to the start of a scenario, on macOS or Windows. */
  reset(scenario: Scenario = "default", windows = onWindows): void {
    this.windows = windows;
    clearTimeout(this.installTimer);
    this.calls.length = 0;
    this.control.hold = null;
    this.control.failNext = null;
    this.control.picks = {};
    this.control.failSetup = null;
    this.control.holdSetup = null;
    this.control.holdPreview = null;
    this.control.failPreviews = 0;
    this.control.failOfficialIcons = 0;
    this.control.running = null;
    this.control.cliLink = { state: "not_installed" };
    this.control.cliOnPath = true;
    this.control.cliAvailable = true;
    this.control.update = updateFor(scenario);
    this.control.failCheck = null;
    this.control.holdCheck = null;
    this.control.failUpdate = null;
    this.control.holdUpdate = null;
    this.control.restarted = false;
    this.baseError = null;
    this.officialRunning = scenario === "official-running";
    this.claude =
      scenario === "claude-missing"
        ? null
        : { path: this.claudePath(), version: INSTALLED_VERSION };
    this.settings = {
      base_app_path: null,
      signing: "doppel-local",
      max_instances: scenario === "limit" ? 3 : 10,
      default_update_check: true,
      check_app_updates: true,
    };
    this.local =
      scenario === "no-signing"
        ? { state: "missing" }
        : scenario === "untrusted"
          ? { state: "untrusted", sha1: LOCAL_SHA1 }
          : scenario === "expiring"
            ? {
                state: "expiring",
                sha1: LOCAL_SHA1,
                expires: "2027-01-15",
                days_left: 45,
              }
            : READY;
    this.identities = [
      {
        name: "Apple Development: Example Developer (ABCDE12345)",
        sha1: "A".repeat(40),
      },
      { name: "Sample Code Signing", sha1: "B".repeat(40) },
    ];
    this.instances = scenario === "empty" ? [] : this.samples();
    this.kept = [];
  }

  private samples(): InstanceView[] {
    const make = (
      n: number,
      name: string,
      icon: IconSpec,
      extra: Partial<InstanceView> = {},
    ): InstanceView => {
      const slug = slugify(name);
      return {
        id: `00000000-0000-4000-8000-00000000000${n}`,
        name,
        slug,
        bundle_id: `com.anthropic.claudefordesktop.doppel.${slug}`,
        app_path: this.appPath(name),
        data_dir: this.dataDir(slug),
        built_from_version: this.builtFrom(INSTALLED_VERSION),
        base_version: this.claude?.version ?? null,
        skipped_version: null,
        status: "up_to_date",
        status_detail: null,
        update_check: true,
        claude_config_dir: null,
        icon,
        running: false,
        ...extra,
      };
    };
    return [
      make(
        1,
        "Work",
        { type: "preset", bg: "#3B6FD8", star: "#FFFFFF", badge: "W" },
        {
          running: true,
        },
      ),
      make(
        2,
        "Personal",
        { type: "preset", bg: "#FAF9F5", star: "#D97757" },
        {
          ...(this.windows
            ? { status: "missing_app" as const }
            : {
                built_from_version: OLD_VERSION,
                status: "outdated" as const,
                skipped_version: "1.4.0",
              }),
        },
      ),
      make(
        3,
        "Side project",
        { type: "preset", bg: "#2E8B57", star: "#FFFFFF", badge: "SP" },
        {
          update_check: false,
          claude_config_dir: "~/.claude-side",
        },
      ),
    ];
  }

  private appPath(name: string): string {
    return this.windows
      ? `Start menu\\Claude Instances\\${name}.lnk`
      : `~/Applications/${name}.app`;
  }

  private dataDir(slug: string): string {
    return this.windows
      ? `%LOCALAPPDATA%\\Claude-Data\\Doppel-${slug}`
      : `~/Library/Application Support/Doppel/${slug}`;
  }

  /** A shortcut is never built from a version. */
  private builtFrom(version: string | null): string | null {
    return this.windows ? null : version;
  }

  private claudePath(): string {
    return this.windows ? "Claude for Windows" : "/Applications/Claude.app";
  }

  // ---- events -----------------------------------------------------------------------------------

  listen(event: string, handler: Listener): () => void {
    const set = this.listeners.get(event) ?? new Set();
    set.add(handler);
    this.listeners.set(event, set);
    return () => set.delete(handler);
  }

  /** Delivers an event to the listeners (tests and demos use it to simulate the backend). */
  emit(event: string, payload: unknown): void {
    for (const handler of [...(this.listeners.get(event) ?? [])])
      handler(payload);
  }

  /** Simulates Claude Desktop being installed: updates the state and emits `base-app-changed`. */
  installClaude(version = INSTALLED_VERSION): void {
    this.claude = { path: this.claudePath(), version };
    this.baseError = null;
    this.emit("base-app-changed", this.status());
  }

  /** Puts the Doppel Local Signing certificate in a state (tests and demos). */
  setLocalSigning(local: LocalSigningState): void {
    this.local = local;
  }

  /** Simulates Claude Desktop being removed. */
  uninstallClaude(): void {
    this.claude = null;
    this.emit("base-app-changed", this.status());
  }

  // ---- pickers ----------------------------------------------------------------------------------

  async pick(kind: PickKind): Promise<string | null> {
    await sleep(this.control.latencyMs);
    if (kind in this.control.picks) return this.control.picks[kind] ?? null;
    switch (kind) {
      case "image":
        return "~/Pictures/logo.png";
      case "claude-app":
        return "/Applications/Claude.app";
      case "copy":
        return "/Applications/Claude Legacy.app";
      case "folder":
        return "~/.claude-custom";
    }
  }

  // ---- commands ---------------------------------------------------------------------------------

  async invoke(
    command: string,
    args: Record<string, unknown> = {},
  ): Promise<unknown> {
    this.calls.push({ command, args });
    await sleep(this.control.latencyMs);
    switch (command) {
      case "get_status":
        return this.status();
      case "list_instances":
        return this.list();
      case "open_official_app":
        if (!this.claude)
          throw err("claude_missing", "Claude Desktop is not installed.");
        this.officialRunning = true;
        return undefined;
      case "quit_official_app":
        if (!this.claude)
          throw err("claude_missing", "Claude Desktop is not installed.");
        this.officialRunning = false;
        return undefined;
      case "official_icon":
        if (!this.claude)
          throw err("claude_missing", "Claude Desktop is not installed.");
        if (this.control.failOfficialIcons > 0) {
          this.control.failOfficialIcons -= 1;
          throw err("failed", "The icon could not be read.");
        }
        // The stand-in sparkle in its default colors: what the installed app's own icon looks like here.
        return drawIcon({ type: "preset", bg: "#FAF9F5", star: "#D97757" });
      case "create_instance":
        return this.create(args.req as CreateInstanceRequest);
      case "edit_instance":
        return this.edit(args.key as string, args.req as EditInstanceRequest);
      case "adopt_instance":
        return this.adopt(args.path as string);
      case "rebuild_instance":
        return this.rebuild(args.key as string, Boolean(args.launch));
      case "rebuild_outdated":
        return this.rebuildOutdated();
      case "delete_instance":
        return this.remove(args.key as string, Boolean(args.keepData));
      case "list_kept_profiles":
        return this.kept.map((k) => ({ ...k }));
      case "restore_kept_profile":
        return this.restoreKept(
          args.key as string,
          (args.name as string | null) ?? undefined,
        );
      case "forget_kept_profile":
        return this.forgetKept(args.key as string);
      case "open_instance":
        this.find(args.key as string).running = true;
        return undefined;
      case "quit_instance":
        this.find(args.key as string).running = false;
        return undefined;
      case "login_plan":
        return this.loginPlan(args.key as string);
      case "login_execute":
        return this.loginExecute(
          args.key as string,
          args.confirmed as string[] | null,
        );
      case "login_paste":
        // The link signs an account in: not even the command log of the mock keeps it.
        this.calls[this.calls.length - 1].args = { key: args.key };
        if (!/^claude:\S+$/i.test(String(args.link).trim()))
          throw err(
            "failed",
            "this is not a sign-in link: it must start with claude://",
          );
        this.find(args.key as string).running = true;
        return undefined;
      case "doctor":
        return this.doctor();
      case "get_settings":
        return { ...this.settings };
      case "set_setting":
        return this.setSetting(args.key as string, args.value as string);
      case "list_presets":
        return PRESETS.map((p) => ({ ...p }));
      case "preview_icon":
        await this.control.holdPreview;
        if (this.control.failPreviews > 0) {
          this.control.failPreviews -= 1;
          throw err("failed", "The icon could not be rendered.");
        }
        return this.preview(args.spec as IconSpec);
      case "pick_base_app":
        return this.pickBase(args.path as string);
      case "open_download_page":
        this.simulateInstall();
        return undefined;
      case "signing_identities":
        // Like `security find-identity -v`: the local certificate only shows up once it is trusted.
        return [
          ...(this.local.state === "present" || this.local.state === "expiring"
            ? [{ name: LOCAL_IDENTITY, sha1: LOCAL_SHA1 }]
            : []),
          ...this.identities.map((i) => ({ ...i })),
        ];
      case "signing_status":
        return this.signing();
      case "setup_local_signing":
        return this.setupSigning(Boolean(args.renew));
      case "cli_install_status":
        return this.cliStatus();
      case "install_cli":
        return this.installCli(Boolean(args.replace));
      case "uninstall_cli":
        return this.uninstallCli();
      case "check_for_update":
        return this.checkForUpdate();
      case "install_update":
        return this.installUpdate();
      default:
        throw err(
          "failed",
          `The mock backend does not know the command ${command}.`,
        );
    }
  }

  private async checkForUpdate(): Promise<UpdateCheck> {
    await this.control.holdCheck;
    const failure = this.control.failCheck;
    if (failure) {
      this.control.failCheck = null;
      throw failure;
    }
    return { ...this.control.update };
  }

  /** Pretends to download, check and install the update. Nothing real happens, ever. */
  private async installUpdate(): Promise<void> {
    const update = this.control.update;
    if (!update.available || update.install !== "automatic")
      throw err(
        "invalid",
        "There is no update to install. Check for updates first.",
      );
    const phase = async (p: UpdatePhase) => {
      this.emit("update-progress", { phase: p });
      await sleep(this.control.stepDelayMs);
    };
    await phase("downloading");
    await this.control.holdUpdate;
    await phase("verifying");
    const failure = this.control.failUpdate;
    if (failure) {
      this.control.failUpdate = null;
      throw failure;
    }
    await phase("installing");
    this.emit("update-progress", { phase: "restarting" });
    this.control.restarted = true;
  }

  private cliStatus(): CliInstallStatus {
    const c = this.control;
    return {
      available: c.cliAvailable,
      unavailable_reason: c.cliAvailable
        ? null
        : "This copy of Doppel for Claude does not include the command line tool (it is a development build).",
      link_path: this.windows
        ? "%LOCALAPPDATA%\\Doppel for Claude"
        : "~/.local/bin/doppel",
      bin_dir: this.windows
        ? "%LOCALAPPDATA%\\Doppel for Claude"
        : "~/.local/bin",
      target: c.cliAvailable
        ? "/Applications/Doppel for Claude.app/Contents/MacOS/doppel"
        : null,
      link: { ...c.cliLink },
      on_path: c.cliOnPath,
    };
  }

  private installCli(replace: boolean): CliInstallStatus {
    const link = this.control.cliLink;
    if (!this.control.cliAvailable)
      throw err("invalid", "This copy cannot install the command.");
    if (link.state === "blocked")
      throw err(
        "invalid",
        "~/.local/bin/doppel already exists and is not a link, so Doppel will not overwrite it. Move or delete it and try again.",
      );
    if (link.state === "points_elsewhere" && !replace)
      throw err(
        "invalid",
        `~/.local/bin/doppel is a link to ${link.target}. Choose Replace to point it at this app instead.`,
      );
    this.control.cliLink = { state: "installed" };
    return this.cliStatus();
  }

  private uninstallCli(): CliInstallStatus {
    if (this.control.cliLink.state === "installed")
      this.control.cliLink = { state: "not_installed" };
    return this.cliStatus();
  }

  private signing(): SigningStatus {
    const choice = this.settings.signing;
    const local = { ...this.local };
    const usable =
      local.state === "present" ||
      (local.state === "expiring" && local.days_left > 0);
    let ready = true;
    let message: string | null = null;
    if (choice === "adhoc") {
      message =
        "Ad-hoc signing: macOS will not keep the privacy permissions of instances.";
    } else if (choice === "doppel-local") {
      ready = usable;
      if (local.state === "missing")
        message = `${LOCAL_IDENTITY} has not been set up.`;
      else if (local.state === "untrusted")
        message = `${LOCAL_IDENTITY} exists but macOS does not trust it for code signing.`;
      else if (local.state === "expiring")
        message = `${LOCAL_IDENTITY} expires on ${local.expires ?? "soon"}.`;
    }
    return {
      choice,
      ready,
      local_identity_exists: local.state !== "missing",
      local,
      message,
    };
  }

  private async setupSigning(renew: boolean): Promise<SetupSigningResult> {
    await this.control.holdSetup;
    const failure = this.control.failSetup;
    if (failure) {
      this.control.failSetup = null;
      throw failure;
    }
    let action: SetupSigningResult["action"] = "already_ready";
    if (this.local.state === "missing") action = "created";
    else if (this.local.state === "untrusted") action = "trust_repaired";
    else if (
      this.local.state === "expiring" &&
      (renew || this.local.days_left <= 0)
    )
      action = "renewed";
    if (action !== "already_ready") this.local = READY;
    return { action, signing: this.signing() };
  }

  private status(): AppStatus {
    const count = this.instances.length;
    const max = this.settings.max_instances;
    return {
      app_version: APP_VERSION,
      platform: this.windows ? "windows" : "macos",
      supported: true,
      strategy: this.windows ? "shortcut" : "bundle_copy",
      base: this.claude ? { ...this.claude } : null,
      base_error: this.baseError,
      instance_count: count,
      max_instances: max,
      can_create: this.claude !== null && count < max,
      signing: this.signing(),
    };
  }

  private list(): InstanceList {
    for (const i of this.instances)
      i.base_version = this.claude?.version ?? null;
    return {
      base_version: this.claude?.version ?? null,
      max_instances: this.settings.max_instances,
      official: this.claude
        ? {
            name: "Claude",
            path: this.claude.path,
            version: this.claude.version,
            running: this.officialRunning,
          }
        : null,
      instances: this.instances.map((i) => ({ ...i })),
    };
  }

  /** Test/demo control: the official app was opened or quit outside Doppel. */
  setOfficialRunning(running: boolean): void {
    this.officialRunning = running;
  }

  /** Test/demo control: an app was opened or quit outside Doppel. */
  setRunning(name: string, running: boolean): void {
    this.find(name).running = running;
  }

  private find(key: string): InstanceView {
    const found = this.instances.find(
      (i) =>
        i.id === key ||
        i.slug === key ||
        i.name.toLowerCase() === key.toLowerCase(),
    );
    if (!found) throw err("not_found", `No instance matches ${key}.`);
    return found;
  }

  private requireClaude(): void {
    if (!this.claude)
      throw err(
        "claude_missing",
        "Claude Desktop was not found. Download it from https://claude.ai/download and try again.",
      );
  }

  private async build(
    key: string,
    operation: Operation,
    work: () => BuildResult,
  ): Promise<BuildResult> {
    const failure = this.control.failNext;
    for (const [index, { step, label }] of STEPS.entries()) {
      if (failure && index === 5) {
        this.control.failNext = null;
        const event: BuildFailed = {
          instanceKey: key,
          operation,
          error: failure,
        };
        this.emit("build-failed", event);
        throw failure;
      }
      const progress: BuildProgress = {
        instanceKey: key,
        step,
        index,
        total: STEPS.length,
        label,
      };
      this.emit("build-progress", progress);
      if (index === 2 && this.control.hold) await this.control.hold;
      await sleep(this.control.stepDelayMs);
    }
    const result = work();
    const event: BuildFinished = { instanceKey: key, operation, result };
    this.emit("build-finished", event);
    return result;
  }

  private check(req: { name?: string }, ignore?: string): void {
    if (req.name === undefined) return;
    const problem = nameProblem(req.name) ?? nameError(req.name, this.windows);
    if (problem) throw err("invalid", problem);
    const taken = this.instances.some(
      (i) =>
        i.id !== ignore &&
        i.name.toLowerCase() === req.name?.trim().toLowerCase(),
    );
    if (taken)
      throw err(
        "invalid",
        `An instance named “${req.name.trim()}” already exists.`,
      );
  }

  private async create(req: CreateInstanceRequest): Promise<BuildResult> {
    this.requireClaude();
    this.check(req);
    if (this.instances.length >= this.settings.max_instances)
      throw err(
        "invalid",
        `You already have the maximum of ${this.settings.max_instances} instances.`,
      );
    return this.build(req.name, "create", () => {
      const name = req.name.trim();
      const slug = slugify(name);
      const instance: InstanceView = {
        id: crypto.randomUUID(),
        name,
        slug,
        bundle_id: `com.anthropic.claudefordesktop.doppel.${slug}`,
        app_path: this.appPath(name),
        data_dir: this.dataDir(slug),
        built_from_version: this.builtFrom(this.claude?.version ?? null),
        base_version: this.claude?.version ?? null,
        skipped_version: null,
        status: "up_to_date",
        status_detail: null,
        update_check: req.update_check ?? this.settings.default_update_check,
        claude_config_dir: req.claude_config_dir?.trim() || null,
        icon: req.icon ?? { type: "preset", bg: "#FAF9F5", star: "#D97757" },
        running: false,
      };
      this.instances.push(instance);
      return { instance: { ...instance }, warnings: [], rebuilt: true };
    });
  }

  private async edit(
    key: string,
    req: EditInstanceRequest,
  ): Promise<BuildResult> {
    const current = this.find(key);
    this.check(req, current.id);
    // The name, the icon and the Claude Code folder are written into the app, so they rebuild it; the update
    // check only lives in the store.
    const dirChange = req.claude_config_dir;
    const dirChanged =
      (dirChange?.action === "set" &&
        dirChange.path !== current.claude_config_dir) ||
      (dirChange?.action === "clear" && current.claude_config_dir !== null);
    const changesApp =
      (req.name !== undefined && req.name.trim() !== current.name) ||
      (req.icon !== undefined &&
        JSON.stringify(req.icon) !== JSON.stringify(current.icon)) ||
      dirChanged;
    const apply = (): BuildResult => {
      if (req.name !== undefined) current.name = req.name.trim();
      if (req.icon) current.icon = req.icon;
      if (req.update_check !== undefined)
        current.update_check = req.update_check;
      const dir = req.claude_config_dir;
      if (dir?.action === "set") current.claude_config_dir = dir.path;
      if (dir?.action === "clear") current.claude_config_dir = null;
      return { instance: { ...current }, warnings: [], rebuilt: changesApp };
    };
    if (!changesApp) {
      const result = apply();
      this.emit("build-finished", {
        instanceKey: key,
        operation: "edit",
        result,
      } satisfies BuildFinished);
      return result;
    }
    this.requireClaude();
    if (current.running)
      throw err("running", `${current.name} is running. Close it first.`);
    return this.build(key, "edit", apply);
  }

  private async adopt(path: string): Promise<BuildResult> {
    this.requireClaude();
    if (!/\.app$/.test(path))
      throw err("invalid", `${path} is not an app bundle`);
    if (!path.includes("Legacy"))
      throw err(
        "invalid",
        `${path} has no Contents/MacOS/Claude-bin; this does not look like a manual copy`,
      );
    return this.build(path, "adopt", () => {
      const name =
        path
          .split("/")
          .pop()
          ?.replace(/\.app$/, "") ?? "Imported copy";
      const slug = slugify(name);
      const instance: InstanceView = {
        id: crypto.randomUUID(),
        name,
        slug,
        bundle_id: `com.anthropic.claudefordesktop.${slug}`,
        app_path: path,
        data_dir: `~/Library/Application Support/Claude-${slug}`,
        built_from_version: this.builtFrom(this.claude?.version ?? null),
        base_version: this.claude?.version ?? null,
        skipped_version: null,
        status: "up_to_date",
        status_detail: null,
        update_check: this.settings.default_update_check,
        claude_config_dir: null,
        icon: { type: "preset", bg: "#FAF9F5", star: "#D97757" },
        running: false,
      };
      this.instances.push(instance);
      return { instance: { ...instance }, warnings: [], rebuilt: true };
    });
  }

  private async rebuild(key: string, launch: boolean): Promise<BuildResult> {
    this.requireClaude();
    const current = this.find(key);
    if (current.running)
      throw err("running", `${current.name} is running. Close it first.`);
    return this.build(key, "rebuild", () => {
      current.built_from_version = this.builtFrom(this.claude?.version ?? null);
      current.status = "up_to_date";
      current.status_detail = null;
      current.running = launch;
      return { instance: { ...current }, warnings: [], rebuilt: true };
    });
  }

  private async rebuildOutdated(): Promise<RebuildSummary> {
    this.requireClaude();
    const items: RebuildSummary["items"] = [];
    for (const target of this.instances.filter(
      (i) => i.status === "outdated",
    )) {
      try {
        const done = await this.build(target.id, "rebuild_outdated", () => {
          target.built_from_version = this.claude?.version ?? null;
          target.status = "up_to_date";
          return { instance: { ...target }, warnings: [], rebuilt: true };
        });
        items.push({
          id: target.id,
          name: target.name,
          ok: true,
          warnings: done.warnings,
          error: null,
        });
      } catch (e) {
        items.push({
          id: target.id,
          name: target.name,
          ok: false,
          warnings: [],
          error: e as ApiError,
        });
      }
    }
    return { items };
  }

  private remove(key: string, keepData: boolean): DeleteResult {
    const current = this.find(key);
    if (current.running)
      throw err("running", `${current.name} is running. Close it first.`);
    this.instances = this.instances.filter((i) => i.id !== current.id);
    if (!keepData) return { data_kept: false, restorable: false, warnings: [] };
    this.kept = this.kept.filter((k) => k.id !== current.id);
    this.kept.push({
      id: current.id,
      name: current.name,
      slug: current.slug,
      bundle_id: current.bundle_id,
      data_dir: current.data_dir,
      data_exists: true,
      icon: current.icon,
      claude_config_dir: current.claude_config_dir,
      update_check: current.update_check,
      deleted_at: new Date().toISOString(),
    });
    return { data_kept: true, restorable: true, warnings: [] };
  }

  /** Test/demo control: a deleted instance whose data was kept (the folder can be marked as gone). */
  addKept(name: string, extra: Partial<KeptProfile> = {}): KeptProfile {
    const slug = slugify(name);
    const profile: KeptProfile = {
      id: crypto.randomUUID(),
      name,
      slug,
      bundle_id: `com.anthropic.claudefordesktop.doppel.${slug}`,
      data_dir: `~/Library/Application Support/Claude-${slug}`,
      data_exists: true,
      icon: { type: "preset", bg: "#7B5CD6", star: "#FFFFFF" },
      claude_config_dir: null,
      update_check: true,
      deleted_at: new Date().toISOString(),
      ...extra,
    };
    this.kept.push(profile);
    return { ...profile };
  }

  private findKept(key: string): KeptProfile {
    const found =
      this.kept.find((k) => k.id === key) ??
      this.kept.find((k) => k.slug === key) ??
      this.kept.find((k) => k.name.toLowerCase() === key.toLowerCase());
    if (!found) throw err("not_found", `No instance matches ${key}.`);
    return found;
  }

  private async restoreKept(key: string, name?: string): Promise<BuildResult> {
    this.requireClaude();
    const profile = this.findKept(key);
    if (!profile.data_exists)
      throw err(
        "invalid",
        `The data folder of “${profile.name}” is gone (${profile.data_dir}), so there is nothing to restore. Forget it, or create a new instance.`,
      );
    this.check({ name: name ?? profile.name });
    if (this.instances.length >= this.settings.max_instances)
      throw err(
        "invalid",
        `You already have the maximum of ${this.settings.max_instances} instances.`,
      );
    return this.build(key, "restore", () => {
      const instance: InstanceView = {
        id: profile.id,
        name: (name ?? profile.name).trim(),
        slug: profile.slug,
        bundle_id: profile.bundle_id,
        app_path: this.appPath((name ?? profile.name).trim()),
        data_dir: profile.data_dir,
        built_from_version: this.builtFrom(this.claude?.version ?? null),
        base_version: this.claude?.version ?? null,
        skipped_version: null,
        status: "up_to_date",
        status_detail: null,
        update_check: profile.update_check,
        claude_config_dir: profile.claude_config_dir,
        icon: profile.icon,
        running: false,
      };
      this.instances.push(instance);
      this.kept = this.kept.filter((k) => k.id !== profile.id);
      return { instance: { ...instance }, warnings: [], rebuilt: true };
    });
  }

  private forgetKept(key: string): void {
    const profile = this.findKept(key);
    this.kept = this.kept.filter((k) => k.id !== profile.id);
  }

  private plan(key: string): LoginPlan {
    const target = this.find(key);
    const labels =
      this.control.running ??
      ["Work", "Claude (official app)"].filter((l) => l !== target.name);
    return {
      target: { id: target.id, slug: target.slug, name: target.name },
      mode: this.windows ? "paste_link" : "quit_others",
      to_quit: (this.windows ? [] : labels).map((label) => ({
        label,
        official: label.includes("official"),
      })),
    };
  }

  private loginPlan(key: string): LoginPlan {
    return this.plan(key);
  }

  private loginExecute(key: string, confirmed: string[] | null): LoginResult {
    const plan = this.plan(key);
    if (confirmed) {
      const extra = plan.to_quit.find((q) => !confirmed.includes(q.label));
      if (extra)
        throw err(
          "plan_changed",
          `${extra.label} is now running too. Review the plan and confirm again.`,
        );
    }
    this.find(key).running = true;
    return { quit: plan.to_quit.map((q) => q.label), target: plan.target };
  }

  private doctor(): DoctorReport {
    const checks: Check[] = [
      {
        scope: "global",
        name: "Claude Desktop",
        status: this.claude ? "pass" : "fail",
        detail: this.claude
          ? `Found version ${this.claude.version}.`
          : "Not installed.",
      },
      {
        scope: "global",
        name: "Signing identity",
        status: this.signing().ready ? "pass" : "fail",
        detail: this.signing().ready
          ? "Doppel Local Signing is ready."
          : "Doppel Local Signing is not ready. Run `doppel signing setup`.",
      },
    ];
    for (const i of this.instances) {
      checks.push({
        scope: i.name,
        name: "App bundle",
        status:
          i.status === "broken" || i.status === "missing_app" ? "fail" : "pass",
        detail: "Contents/MacOS/Claude is the Doppel launcher.",
      });
      if (i.status === "outdated")
        checks.push({
          scope: i.name,
          name: "Claude version",
          status: "warn",
          detail: `Built from ${i.built_from_version}, Claude ${this.claude?.version} is installed. Rebuild to update.`,
        });
    }
    return { checks, native_hosts: [] };
  }

  private setSetting(key: string, value: string): SettingsView {
    switch (key) {
      case "max-instances": {
        const n = Number(value);
        if (!Number.isInteger(n) || n < 1 || n > 10)
          throw err(
            "invalid",
            "The maximum must be a whole number from 1 to 10.",
          );
        this.settings.max_instances = n;
        break;
      }
      case "default-update-check":
        this.settings.default_update_check = value === "on";
        break;
      case "check-app-updates":
        this.settings.check_app_updates = value === "on";
        break;
      case "signing":
        this.settings.signing = value;
        break;
      case "base-app-path":
        if (value === "auto") {
          this.settings.base_app_path = null;
        } else {
          const info = this.pickBase(value);
          this.settings.base_app_path = info.path;
        }
        break;
      default:
        throw err("invalid", `Unknown setting ${key}.`);
    }
    return { ...this.settings };
  }

  private pickBase(path: string): { path: string; version: string } {
    if (!/\.app$/.test(path))
      throw err("invalid", `${path} is not an app bundle`);
    if (!path.includes("Claude") || path.includes("Legacy"))
      throw err(
        "invalid",
        `${path} is not Claude Desktop (its bundle id is not com.anthropic.claudefordesktop)`,
      );
    this.claude = { path, version: INSTALLED_VERSION };
    this.settings.base_app_path = path;
    this.baseError = null;
    this.emit("base-app-changed", this.status());
    return { ...this.claude };
  }

  private preview(spec: IconSpec): string {
    if (spec.type === "preset" && !this.claude)
      throw err("claude_missing", "Claude Desktop was not found.");
    return drawIcon(spec);
  }

  /** In a browser demo, "Download" pretends Claude gets installed a few seconds later. */
  private simulateInstall(): void {
    if (inTestRun() || this.claude) return;
    clearTimeout(this.installTimer);
    this.installTimer = setTimeout(() => this.installClaude(), 4000);
  }
}

function scenarioFromUrl(): Scenario {
  if (typeof location === "undefined") return "default";
  const wanted = new URLSearchParams(location.search).get("mock");
  return SCENARIOS.find((s) => s === wanted) ?? "default";
}

/** The one mock backend of the page. Tests call `mock.reset(...)`, `mock.control` and `mock.emit(...)`. */
export const mock = new MockBackend(scenarioFromUrl());

// Handy in the browser console of a demo: `__doppelMock.uninstallClaude()`, `__doppelMock.installClaude()`.
if (typeof window !== "undefined") {
  (window as unknown as { __doppelMock?: MockBackend }).__doppelMock = mock;
}
