// What the app says differently on Windows, where an instance is a shortcut to the installed Claude. Everything else
// comes from strings.ts.

const COWORK =
  "Cowork may not run in several instances at the same time; this was not verified on Windows.";

export const windowsStrings = {
  welcome: {
    lead: "Doppel opens the installed Claude Desktop several times, once for each account you use, so you can run them side by side.",
    needs:
      "To get started, Doppel needs Claude Desktop to be installed on this PC. It never ships, copies or changes the original app.",
    waiting:
      "Doppel will continue on its own as soon as Claude Desktop is installed.",
    unsupported: "Doppel for Claude needs macOS 13 or Windows 11.",
  },
  banner: {
    claudeMissing:
      "Claude Desktop was not found. Your instances open again once it is installed; their logins and data are still there.",
  },
  grid: {
    emptyBody: `Create your first instance to use another account side by side with your main Claude app. Each instance keeps its own login, name and icon. ${COWORK}`,
    tileHint: "",
  },
  card: {
    builtFrom: () => "Follows the installed Claude",
    rebuild: "Repair",
    signInTooltip: "Opens the instance so you can sign in to its account.",
    brokenHint: "Repair this instance to make its shortcut again.",
    missingHint: "The shortcut was removed. Repair to create it again.",
  },
  status: {
    up_to_date: "Ready",
    missing_app: "Shortcut missing",
  },
  form: {
    nameHint:
      "Shown in the Start menu and on the taskbar. Up to 40 characters.",
    configDirHint:
      "Gives this instance its own Claude Code settings instead of sharing the .claude folder of your user folder. Leave empty to share. It is used the next time the instance opens.",
    configDirPlaceholder: "C:\\Users\\you\\.claude-work",
  },
  delete: {
    body: (name: string) =>
      `The ${name} shortcut will be removed from the Start menu. The installed Claude is not touched.`,
    dataDelete: (dir: string) =>
      `The login, chats and settings stored in ${dir} will go to the Recycle Bin.`,
  },
  login: {
    loading: "Getting ready…",
  },
  restore: {
    lead: "These instances were deleted with their login and data kept. Restoring one makes its shortcut again with the same data folder, so you are still signed in.",
  },
  settings: {
    diagnosticsHint:
      "Checks your instances and the Claude app, and reports problems.",
  },
  cli: {
    lead: "Add the `doppel` command to your PATH so you can manage instances from a terminal.",
    install: "Add to PATH",
    installed: (path: string) => `Installed: ${path} is on your PATH.`,
    notInstalled: (path: string) =>
      `Not installed. This adds ${path} to your user PATH.`,
    done: "The `doppel` command is ready. Open a new terminal to use it.",
    removed: "The `doppel` command was removed from your PATH.",
  },
  about: {
    description: `Create and manage several Claude Desktop instances, one per account, each with its own login, name and icon. ${COWORK}`,
  },
  toast: {
    rebuilt: (name: string) => `${name} was repaired.`,
  },
};
