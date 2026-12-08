// Every user-facing string lives here, so the UI can be translated later.
// Functions are used where a string needs numbers or names.

import { onWindows } from "./platform";
import { windowsStrings } from "./strings.windows";

export const REPO_URL = "https://github.com/caianmeirelescm/claude-doppel";

/** Article the macOS approach is based on. Must stay allowed by the opener scope in capabilities/default.json. */
export const CREDITS_ARTICLE_URL =
  "https://dev.to/rflpazini/claude-desktop-com-duas-contas-no-macos-como-rodar-pessoal-e-empresa-lado-a-lado-5aik";

/** One line of the About page credits, with an optional external link after the text. */
export interface Credit {
  text: string;
  link?: { label: string; url: string };
}
export const PRODUCT = "Doppel for Claude";

const base = {
  appName: PRODUCT,
  slogan: "Doppelgänger your Claude",
  tagline: "Run several Claude accounts side by side.",

  nav: {
    instances: "Instances",
    settings: "Settings",
    about: "About",
    main: "Main navigation",
  },

  common: {
    cancel: "Cancel",
    close: "Close",
    save: "Save",
    delete: "Delete",
    retry: "Retry",
    dismiss: "Dismiss",
    change: "Change…",
    choose: "Choose…",
    loading: "Loading…",
    working: "Working…",
    saved: "Saved",
    on: "On",
    off: "Off",
    busy: "Another build is running. Wait for it to finish and try again.",
    claudeMissingTitle: "Claude Desktop is not installed",
    unexpected: "Something went wrong.",
  },

  welcome: {
    title: "Welcome to Doppel for Claude",
    lead: "Doppel creates separate copies of the official Claude Desktop app, one for each account you use, so you can run them side by side.",
    needs:
      "To get started, Doppel needs Claude Desktop to be installed on this Mac. It never ships or changes the original app: it only copies the one you already have.",
    download: "Download Claude Desktop",
    elsewhere: "I installed it somewhere else…",
    checkAgain: "Check again",
    checking: "Checking…",
    stillMissing: "Claude Desktop was not found yet.",
    waiting:
      "Doppel will continue on its own as soon as Claude Desktop appears in your Applications folder.",
    unsupportedTitle: "This system is not supported yet",
    unsupported:
      "Doppel for Claude can only manage instances on macOS for now. Windows and Linux are planned.",
  },

  banner: {
    claudeMissing:
      "Claude Desktop was not found. Your instances still open normally, but creating and rebuilding instances is paused.",
    download: "Download Claude Desktop",
    locate: "Locate it…",
    checkAgain: "Check again",
  },

  header: {
    newInstance: "New instance",
    newMenu: "More ways to add an instance",
    importCopy: "Import an existing copy…",
    restoreDeleted: "Restore a deleted instance…",
    updateAll: "Update all outdated",
    updateAllCount: (n: number) => `Update all outdated (${n})`,
    limitTooltip: (n: number, max: number) =>
      `You have reached the limit of ${max} instances (${n}/${max}). Delete one or raise the limit in Settings.`,
    counter: (n: number, max: number) => `${n}/${max}`,
    missingTooltip: "Install Claude Desktop first.",
    signingTooltip: "Set up signing first (Settings → Signing).",
    claudeInstalled: (version: string) => `Claude ${version} installed`,
    claudeBehind: (version: string, n: number) =>
      `Claude ${version} installed · ${n === 1 ? "1 instance is" : `${n} instances are`} behind`,
  },

  grid: {
    title: "Your Claude instances",
    emptyTitle: "No instances yet",
    emptyBody:
      "Create your first instance to use another account side by side with your main Claude app. Each instance keeps its own login, name and icon.",
    emptyCta: "Create your first instance",
    updating: (done: number, total: number, name: string) =>
      `Updating ${name} (${done} of ${total})`,
    updatingAll: "Updating instances…",
    summaryOk: (n: number) =>
      n === 1 ? "1 instance was updated." : `${n} instances were updated.`,
    summaryFailed: (ok: number, failed: number) =>
      `${ok} updated, ${failed} failed.`,
    loadFailed: "Could not load your instances.",
    tileHint: "or import an existing copy of Claude",
  },

  official: {
    tag: "Official app",
    version: (v: string) => `Claude ${v}`,
    note: "Your main Claude app, with its own account. Doppel only opens or quits it and never changes it.",
    open: "Open",
    openTooltip: "Opens Claude with its own account and data.",
    quit: "Quit",
    quitTooltip: "Asks Claude to quit, as its own Quit does.",
    label: (name: string) => `${name}, official app`,
    actions: (name: string) => `Actions for ${name}, official app`,
  },

  card: {
    builtFrom: (v: string | null) =>
      v ? `Built from Claude ${v}` : "Built from an unknown Claude version",
    open: "Open",
    quit: "Quit",
    signIn: "Sign in",
    rebuild: "Rebuild",
    update: "Update",
    edit: "Edit",
    delete: "Delete",
    updateCheckOn: "Checks for Claude updates when opened",
    updateCheckOff: "Does not check for updates",
    skipped: (v: string) => `Skipped Claude ${v}`,
    rebuildRunning: "Close this instance first to rebuild it.",
    needsClaude: "Install Claude Desktop first.",
    busyTooltip: "Another build is running.",
    signInTooltip:
      "Opens the instance so you can sign in to its account. Other Claude apps are closed first.",
    brokenHint: "Rebuild this instance to repair it.",
    missingHint: "The app was removed. Rebuild to create it again.",
    iconAlt: (name: string) => `Icon of ${name}`,
    actions: (name: string) => `Actions for ${name}`,
    versionUpdate: (from: string | null, to: string | null) =>
      `Claude ${to ?? "?"} is installed, this instance uses ${from ?? "?"}`,
  },

  status: {
    up_to_date: "Up to date",
    outdated: "Update available",
    running: "Running",
    broken: "Broken",
    missing_app: "App missing",
  },

  form: {
    createTitle: "New instance",
    editTitle: (name: string) => `Edit ${name}`,
    nameLabel: "Name",
    namePlaceholder: "Work",
    nameHint: "Shown in the Dock and in the app list. Up to 40 characters.",
    nameEmpty: "Enter a name.",
    nameTooLong: "Use 40 characters or fewer.",
    nameForbidden: "The name cannot contain / : or \\.",
    nameForbiddenWindows: 'The name cannot contain < > : " / \\ | ? or *.',
    nameLeadingDot: "The name cannot start with a dot.",
    nameTrailingDot: "The name cannot end with a dot.",
    nameDevice: "Windows reserves this name. Choose another one.",
    nameReserved: "Choose a name that is not just “Claude”.",
    iconTitle: "Icon",
    presets: "Color presets",
    presetLabel: (label: string) => `${label} preset`,
    bg: "Background",
    star: "Star",
    customColors: "Custom colors",
    useImage: "Use an image…",
    removeImage: "Back to colors",
    imageChosen: (file: string) => `Image: ${file}`,
    imageMissing: "Choose an image, or go back to colors.",
    badge: "Badge",
    badgeHint: "1–2 letters or digits, shown in a small circle.",
    badgeInvalid: "Use 1 or 2 letters or digits.",
    preview: "Preview",
    previewAlt: "Preview of the icon",
    previewFailed: "Could not render the preview.",
    previewLoading: "Rendering the preview…",
    updateCheck: "Check for Claude updates when opening",
    updateCheckHint:
      "When the official Claude app is newer, the instance offers to rebuild itself.",
    advanced: "Advanced",
    configDir: "Separate Claude Code settings folder",
    configDirHint:
      "Gives this instance its own Claude Code and Cowork settings instead of sharing ~/.claude. Leave empty to share. Changing it rebuilds the instance, so close it first.",
    configDirPlaceholder: "~/.claude-work",
    create: "Create instance",
    saveChanges: "Save changes",
    nothingToChange: "Nothing to change.",
    building: "Building…",
    done: "Done",
    buildFailed: "The build failed.",
    anotherBuild: "Another build is running.",
    warnings: "Warnings",
  },

  progress: {
    label: "Build progress",
    starting: "Starting…",
  },

  delete: {
    title: (name: string) => `Delete ${name}?`,
    body: (name: string) =>
      `The ${name} app will be moved to the Trash. You can put it back from there.`,
    dataLabel: "Also delete login and data",
    dataKeep: (dir: string) =>
      `Your login and data stay in ${dir}. You can bring the instance back later from New instance ▾ → Restore a deleted instance.`,
    dataDelete: (dir: string) =>
      `The login, chats and settings stored in ${dir} will also go to the Trash.`,
    confirm: "Delete",
    running: "Close the instance first.",
  },

  login: {
    title: (name: string) => `Sign in to ${name}`,
    loading: "Checking which apps are open…",
    intro: (name: string) =>
      `Claude only delivers a sign-in to one app at a time, so every other Claude app has to be closed before ${name} opens.`,
    listTitle: "These apps will be quit",
    official:
      "Your main Claude app will be closed. Sessions running in it (including Claude Code) will stop.",
    officialTag: "Official app",
    nothing: (name: string) =>
      `No other Claude app is open. ${name} will open now.`,
    changed:
      "Something else started running, so the list changed. Review it and confirm again.",
    cancel: "Cancel",
    quitAndOpen: "Quit and open",
    open: "Open",
    working: "Opening…",
    failed: "Could not start the sign-in.",
    pasteIntro: (name: string) =>
      `Open ${name} and type your e-mail address in its window. Do not use "Continue with Google": that sign-in goes to the main Claude app.`,
    pasteWhy:
      "Claude e-mails you a link. Open it, and when the browser asks to open Claude, choose Cancel. Then choose to sign in with a code on that page and type the code in the instance. Pasting a claude:// link here is a fallback that has not been verified.",
    pasteLabel: "Sign-in link",
    pastePlaceholder: "claude://…",
    pasteHint:
      "Hidden as you type. It is handed to this instance only, and never stored.",
    pasteAction: "Use link",
    pasteInvalid: "Paste a link that starts with claude://.",
    pasteDone: (name: string) => `The link was handed to ${name}.`,
  },

  importCopy: {
    title: "Import an existing copy",
    working: (path: string) => `Importing ${path}`,
    hint: "Choose a hand-made copy of Claude (for example one with its own icon and data folder). Doppel keeps its login and data and rebuilds it with the launcher.",
    done: (name: string) => `${name} was imported.`,
    failed: "The copy could not be imported.",
    close: "Close",
    pickTitle: "Importing…",
  },

  restore: {
    title: "Restore a deleted instance",
    lead: "These instances were deleted with their login and data kept. Restoring one builds the app again with the same bundle id and data folder, so you are still signed in and macOS keeps its privacy permissions.",
    deletedOn: (date: string) => `Deleted ${date}`,
    folder: (dir: string) => `Data folder: ${dir}`,
    folderMissing:
      "The data folder is gone, so this one can only be forgotten.",
    restore: "Restore",
    restoreAria: (name: string) => `Restore ${name}`,
    forget: "Forget",
    forgetAria: (name: string) => `Forget ${name}`,
    forgetHint:
      "Forget removes the entry from this list only. The data folder stays on disk; delete it yourself if you do not need it.",
    working: (name: string) => `Restoring ${name}…`,
    nameLabel: "Name for the restored instance",
    nameHint:
      "The old name cannot be used (it is taken or not allowed). Choose another one; the login and data are not affected.",
    empty: "There are no deleted instances to restore.",
    failed: "The instance could not be restored.",
    close: "Close",
    limit: (n: number, max: number) =>
      `You have reached the limit of ${max} instances (${n}/${max}). Delete one or raise the limit in Settings.`,
  },

  settings: {
    title: "Settings",
    claude: "Claude Desktop",
    claudePath: "Location",
    claudeVersion: (v: string) => `Version ${v}`,
    claudeAuto: "Detected automatically",
    claudeCustom: "Chosen by you",
    claudeNone: "Not found",
    changeLocation: "Change…",
    useAuto: "Detect automatically",
    pickError: "That app cannot be used.",
    signing: "Signing",
    signingLead:
      "Instances are signed so macOS can keep their privacy permissions between rebuilds.",
    signingLocal: "Doppel Local Signing (recommended)",
    signingLocalHint:
      "A certificate Doppel creates on this Mac. No Apple account needed.",
    signingOther: "Use another certificate",
    signingOtherHint: "Choose a code-signing certificate from your keychain.",
    signingNoIdentities: "No code-signing certificates were found.",
    signingPick: "Choose a certificate…",
    signingAdhoc: "Ad-hoc (not recommended)",
    signingAdhocHint: "macOS will not remember privacy permissions.",
    signingStatusReady: "Ready",
    signingStatusNotReady: "Not ready",
    signingAdhocWarning:
      "With an ad-hoc signature macOS forgets the privacy permissions (Screen Recording, Accessibility, Microphone, ...) of every instance each time it is rebuilt, and asks for them again. Use it only if you cannot create the Doppel certificate.",
    limits: "Instances",
    maxInstances: "Maximum number of instances",
    maxInstancesHint: "Between 1 and 10.",
    defaultUpdateCheck: "Check for Claude updates when opening",
    defaultUpdateCheckHint: "Default for new instances.",
    maintenance: "Maintenance",
    updateAll: "Update all outdated",
    updateAllNone: "Every instance is up to date.",
    import: "Import an existing copy…",
    diagnostics: "Diagnostics",
    diagnosticsHint:
      "Checks your instances, signing and the Claude app, and reports problems.",
    runDiagnostics: "Run diagnostics",
    running: "Running…",
    diagnosticsEmpty: "No checks were reported.",
    statusPass: "Pass",
    statusWarn: "Warning",
    statusFail: "Fail",
    global: "General",
    saveFailed: "The setting could not be saved.",
  },

  cli: {
    title: "Terminal command",
    lead: "Install the `doppel` command so you can manage instances from a terminal.",
    install: "Install `doppel` command",
    replace: "Replace the link",
    remove: "Remove",
    working: "Working…",
    installed: (path: string) => `Installed: ${path} points to this app.`,
    notInstalled: (path: string) =>
      `Not installed. This creates the link ${path}.`,
    elsewhere: (target: string) => `The link points somewhere else: ${target}`,
    blocked:
      "A file named doppel already exists there and is not a link. Doppel will not overwrite it.",
    done: "The `doppel` command is installed.",
    removed: "The `doppel` command was removed.",
    replaced: "The `doppel` command now points to this app.",
    pathTitle: (dir: string) => `${dir} may not be on your PATH`,
    pathHint:
      "If the terminal says “command not found”, add this line to ~/.zshrc and open a new terminal:",
    pathLine: 'export PATH="$HOME/.local/bin:$PATH"',
    unavailable: "The command is not available in this copy of the app.",
  },

  signingSetup: {
    heading: "Doppel Local Signing",
    ready: "Ready",
    readyUntil: (date: string) => `Ready · valid until ${date}`,
    notSetUp: "Not set up",
    needsTrust: "Needs trust",
    expiresOn: (date: string) => `Expires on ${date}`,
    expired: "Expired",
    explain:
      "Doppel creates a certificate named “Doppel Local Signing” in your login keychain and trusts it for code signing. It is generated on this Mac and never leaves it. With it, macOS keeps the privacy permissions of your instances every time they are rebuilt. No Apple account is needed.",
    explainTrust:
      "The certificate is in your login keychain, but macOS does not trust it for code signing yet. Doppel adds that trust and keeps the certificate, so the permissions you already granted stay valid.",
    explainRenew:
      "The certificate is about to expire (or has expired). A new one has a different identity, so macOS will ask again for the privacy permissions of your instances.",
    passwordNote: "macOS will ask for your password once to allow this.",
    setUp: "Set up signing",
    fixTrust: "Set up signing",
    renew: "Create a new certificate",
    working: "Waiting for macOS…",
    doneCreated: "Doppel Local Signing was created.",
    doneRepaired: "Doppel Local Signing is trusted again.",
    doneRenewed:
      "A new Doppel Local Signing certificate was created. Grant the privacy permissions to your instances again.",
    doneReady: "Doppel Local Signing is already set up.",
    firstRunTitle: "Step 1: set up signing",
    firstRunLead:
      "Before your first instance, Doppel needs a signing certificate so macOS can remember the permissions you give it.",
    firstRunStep2: "Step 2: create your first instance",
    elsewhere: "Use another certificate in Settings",
  },

  about: {
    title: "About",
    version: (v: string) => `Version ${v}`,
    updateAvailable: (v: string) => `Version ${v} is available.`,
    openSettings: "Update in Settings",
    description:
      "Create and manage several Claude Desktop instances, one per account, each with its own login, name and icon.",
    repo: "Source code on GitHub",
    disclaimerTitle: "Unofficial tool",
    disclaimer:
      "Doppel for Claude is an unofficial community tool. It is not affiliated with, endorsed by or sponsored by Anthropic. “Claude” is a trademark of Anthropic.",
    creditsTitle: "Credits",
    credits: [
      {
        text: "The macOS approach is based on Rafael Pazini’s article",
        link: {
          label:
            "Claude Desktop com duas contas no macOS: como rodar pessoal e empresa lado a lado",
          url: CREDITS_ARTICLE_URL,
        },
      },
    ] as Credit[],
    license: "Released under the MIT license.",
  },

  update: {
    title: "Doppel for Claude",
    checking: "Checking for updates…",
    check: "Check for updates",
    checkFromWelcome: "Check for Doppel updates",
    upToDate: (v: string) => `Up to date (version ${v}).`,
    available: (latest: string, current: string) =>
      `Version ${latest} is available. You have ${current}.`,
    install: (v: string) => `Update to ${v}`,
    notes: "What’s new",
    openRelease: "Open the release page",
    restartNote:
      "Doppel for Claude downloads the update, checks it, installs it and opens again. Your instances are not touched and can stay open.",
    manualNote: "Install this version yourself:",
    phase: {
      downloading: "Downloading the update…",
      verifying: "Checking the download…",
      installing: "Installing the update…",
      restarting: "Opening the new version…",
    },
    auto: "Check for updates when Doppel opens",
    autoHint:
      "Looks at the latest release on GitHub. Nothing is downloaded or installed until you choose to update.",
    badge: "New version of Doppel available",
    toast: (v: string) =>
      `Doppel for Claude ${v} is available. Update it in Settings.`,
    toastWelcome: (v: string) =>
      `Doppel for Claude ${v} is available. Update it below.`,
  },

  toast: {
    created: (name: string) => `${name} is ready.`,
    updated: (name: string) => `${name} was updated.`,
    rebuilt: (name: string) => `${name} was rebuilt.`,
    deleted: (name: string) => `${name} was deleted.`,
    deletedKept: (name: string) =>
      `${name} was deleted. Its login and data are kept: restore it from New instance ▾ → Restore a deleted instance.`,
    restored: (name: string) => `${name} was restored.`,
    forgotten: (name: string, dir: string) =>
      `${name} was forgotten. Its data folder is still in ${dir}.`,
    opened: (name: string) => `Opening ${name}…`,
    quit: (name: string) => `${name} was asked to quit.`,
    withWarnings: (n: number) =>
      n === 1
        ? "1 warning, see Diagnostics."
        : `${n} warnings, see Diagnostics.`,
    failed: "Something went wrong.",
  },
};

type Strings = typeof base;
type Overrides = {
  [K in keyof Strings]?: Strings[K] extends string
    ? string
    : Partial<Strings[K]>;
};

/** `over` on top of the strings of each section. */
function withOverrides(over: Overrides): Strings {
  const merged: Record<string, unknown> = { ...base };
  for (const [key, value] of Object.entries(over)) {
    const section = merged[key];
    merged[key] =
      typeof value === "object" && typeof section === "object"
        ? { ...section, ...value }
        : value;
  }
  return merged as Strings;
}

export const macStrings = base;
export const winStrings = withOverrides(windowsStrings);

/** The words of this system. */
export const strings: Strings = onWindows ? winStrings : macStrings;

/** Friendly text for the status of an instance (running has its own chip). */
export type StatusKey = keyof typeof strings.status;
