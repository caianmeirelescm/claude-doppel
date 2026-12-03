# Doppel for Claude

**Doppelgänger your Claude.**

<div align="center">

**English** | [Português (Brasil)](README.pt-BR.md)

</div>

Run several isolated instances of the **Claude Desktop** app side by side on macOS and Windows, one per account (for example
*Work* and *Personal*), each with its own login, history, settings, name and icon.

![Doppel for Claude: the instances screen](docs/images/instances.png)

<p>
  <img src="docs/images/new-instance.png" alt="The new instance sheet with the icon editor" width="49%">
  <img src="docs/images/settings.png" alt="The settings page with signing and the terminal command" width="49%">
</p>

> The screenshots show the interface running on made-up sample data (the mock backend of the repository). No real
> accounts, paths or certificates appear in them.

## Disclaimer

Doppel for Claude is an unofficial community tool. It is not affiliated with, endorsed by or sponsored by
Anthropic. "Claude" is a trademark of Anthropic. Doppel does not redistribute Claude: it only works with the copy
already installed on your machine, which you download from [claude.ai/download](https://claude.ai/download). It
never modifies that original app.

## Features

- Create, rename, re-icon, rebuild and delete up to 10 instances from a GUI, or from the `doppel` command line.
- Each instance has its own data folder, so its login, chats and settings never mix with another account.
- Icons: color presets that recolor the Claude star, your own image, and an optional one or two character badge.
- Instances are signed with a stable identity, so macOS keeps their privacy permissions (Screen Recording,
  Accessibility, Microphone, ...) between rebuilds. By default Doppel creates a self-signed certificate on your
  Mac for this; no Apple account is needed.
- Optional update check when an instance opens: if the official Claude app is newer, the instance offers to
  rebuild itself. The check can be turned off per instance.
- Copies are made with APFS clones, so they take little extra disk space.
- A guided sign-in that closes the other Claude apps first (see [Sign in](#sign-in-to-an-instance)).
- `doppel doctor` checks signatures, the signing identity and a few known conflicts.
- macOS and Windows 11 (see [Windows](#windows) for what differs). Linux is on the [roadmap](#roadmap).

## Requirements

For macOS; those for Windows are in [Windows](#windows).

- macOS 13 or later, on Apple Silicon or Intel.
- The official Claude Desktop app installed (from [claude.ai/download](https://claude.ai/download)).
- Free disk space for each instance. APFS clones share most of the data with the original until it changes.
- No Apple Developer account. Doppel creates its own local signing certificate; an Apple Development certificate
  is optional.

The prebuilt releases (the installer and the `.dmg`) are built for Apple Silicon. On an Intel Mac, build from source.

## Install

On Windows, see [Windows](#windows). On macOS, pick one of three ways.

### 1. One-line installer (recommended)

```bash
curl -fsSL https://raw.githubusercontent.com/caianmeirelescm/claude-doppel/main/install.sh | bash
```

The script downloads the latest release from GitHub, checks its SHA-256 checksum, and installs
**Doppel for Claude** in `/Applications` (or `~/Applications` if you cannot write to `/Applications`). It needs no
administrator rights, refuses to run while Doppel is open or while another installer is working in the same folder,
and only ever replaces an older Doppel for Claude. "Latest" means the latest stable release: a prerelease
(for example `v0.2.0-rc.1`) is never picked. Set `DOPPEL_VERSION=v0.1.0` to install a specific version (a prerelease
too) or `DOPPEL_INSTALL_DIR=<folder>` to choose the folder.

Why this does not trigger the macOS "unidentified developer" warning: macOS marks files that a *browser*
downloads with a quarantine attribute (`com.apple.quarantine`), and Gatekeeper blocks a quarantined app that is not
notarized. `curl` does not set that attribute, so the app opens normally. The app is still ad-hoc signed and not
notarized (see the [roadmap](#roadmap)), and the checksum comes from the same release as the file, so it protects
against a corrupt download, not against a compromised release. As with any `curl | bash`, **read the script first**:
[install.sh](install.sh) is short, and you can download it, read it and run it with `bash install.sh`.

### 2. Download the `.dmg`

1. Download the `.dmg` (named like `Doppel-for-Claude_<version>_aarch64.dmg`) from the
   [Releases](https://github.com/caianmeirelescm/claude-doppel/releases) page. A `SHA256SUMS.txt` file is next to it.
2. Open it and drag **Doppel for Claude** to your Applications folder.
3. A browser download is quarantined and the app is not notarized, so macOS refuses the first launch. To allow it,
   either:
   - try to open the app, then go to **System Settings > Privacy & Security**, scroll to the message about
     "Doppel for Claude" and choose **Open Anyway** (on macOS 15 and later, right-click > Open and Control-click >
     Open no longer bypass Gatekeeper); or
   - remove the quarantine attribute from this one app in Terminal:

     ```bash
     xattr -dr com.apple.quarantine "/Applications/Doppel for Claude.app"
     ```

   After that it opens normally. Do not turn off Gatekeeper for your whole Mac to run this app.

   If you prefer not to trust a binary you did not build, build from source (next section) and read the code first.

### 3. Build from source

You need [rustup](https://rustup.rs) (stable Rust), Node.js (LTS) and [pnpm](https://pnpm.io).

```bash
git clone https://github.com/caianmeirelescm/claude-doppel.git
cd claude-doppel
pnpm -C app install --frozen-lockfile
pnpm -C app sidecars                              # builds the doppel CLI and the launcher (release)
pnpm -C app tauri build --bundles app,dmg         # builds the app and the .dmg
```

The result is in `target/release/bundle/macos/Doppel for Claude.app` and
`target/release/bundle/dmg/`. Copy the app to `/Applications`. A build you made yourself is not quarantined, so
macOS opens it without a warning. If the `.dmg` step stops with a Finder "AppleEvent timed out" error
(the bundler asks Finder to lay out the disk image window), run the same command with `CI=true` in front of it, which
skips that cosmetic step.

### 4. Install the `doppel` command in the terminal

Open the app, go to **Settings > Terminal command** and press **Install `doppel` command**. This creates a
symbolic link `~/.local/bin/doppel` that points at the command line tool inside the app
(`Doppel for Claude.app/Contents/MacOS/doppel`).

- The folder `~/.local/bin` is created if it does not exist.
- A regular file named `doppel` there is never overwritten. A link that points somewhere else is only replaced when
  you choose **Replace the link**.
- If `~/.local/bin` is not on your `PATH`, the page shows the line to add to `~/.zshrc`:

  ```bash
  export PATH="$HOME/.local/bin:$PATH"
  ```

- The link follows the app. If you move or delete the app, install the command again.
- Press **Remove** to take the link away. Doppel only removes a link that points at the app (or at nothing).

The command line tool exists only inside the app, so this button is the only way to install it. Run `doppel --help`
to check it works.

## First run

1. **Claude Desktop must be installed.** If it is not, Doppel shows a welcome screen with a download button and
   continues on its own when Claude appears in Applications. If it is installed somewhere unusual, choose
   **I installed it somewhere else...** and pick it.
2. **Set up signing.** Press **Set up signing** (first-run step, also in Settings). This is what happens:
   - Doppel generates a self-signed certificate named **Doppel Local Signing** on your Mac and puts it, with its
     private key, in your login keychain. The key is not exportable and never leaves the Mac. Nothing is created
     until you press the button.
   - macOS asks for your login password **once**, to trust the certificate for code signing.
   - Every instance is then signed with it.
3. **Why:** macOS remembers each privacy permission together with the app's *code requirement*. With a stable
   certificate the requirement is the same after every rebuild, so permissions stay granted. An ad-hoc signature
   changes with every build, so macOS would ask again each time. Details are in [docs/signing.md](docs/signing.md).
4. **Optional:** use an Apple Development certificate you already have (Settings > Signing > Use another
   certificate) or `doppel signing use identity:<name-or-sha1>`. Ad-hoc signing exists as a last resort and warns
   that permissions will not persist.

If macOS shows a prompt about `codesign` using the key the first time an instance is built, choose **Always Allow**.

## Usage: GUI

### Create an instance

Press **New instance**. Give it a name (up to 40 characters; it becomes the app's name in Applications and the
Dock), choose an icon, and press **Create instance**. A progress bar follows the build: copy, launcher, Info.plist,
icon, signing, verification, swap, registration.

- **Icon:** pick a color preset, set your own background and star colors, or use your own PNG or JPEG image. The
  preview is rendered live. Add an optional badge (one or two letters or digits) to tell similar icons apart.
- **Check for Claude updates when opening:** on by default (set the default in Settings).
- **Advanced:** a separate Claude Code settings folder for this instance (`CLAUDE_CONFIG_DIR`). By default every
  instance shares `~/.claude`; this gives the instance its own Claude Code and Cowork settings.

### Sign in to an instance

Press **Sign in** on a card. Claude finishes a login by opening a `claude://` link, and macOS delivers that link to
**one** Claude app only: whichever is open. So Doppel first lists the Claude apps that are running, asks you to
confirm, quits them, and then opens only the instance you chose. Sign in with that account in the browser and
return to the app. After that, you can open all your instances together. (`doppel login <instance>` does the same
from a terminal.)

Quitting your main Claude app also stops the sessions running in it, including Claude Code. Save your work first.

### Privacy permissions

The first time an instance needs Screen Recording, Accessibility, Files and Folders and so on, macOS asks, as it
does for any app, and lists the instance by its name. Because the signature is stable, the permission survives
rebuilds, renames and Claude updates. A Keychain prompt for "Claude Safe Storage" can appear after a rebuild;
choose **Always Allow**.

### Updates

When an instance with the update check on is opened and the installed Claude app is newer than the one the instance
was built from, a dialog offers **Update**, **Not now** or **Skip this version**. Update closes the instance,
rebuilds it from the installed Claude and opens it again. The main window shows *Update available* on outdated
instances and has **Update all outdated**. The setting that controls the check lives outside the app bundle, so
turning it off does not break the signature.

### Rename, edit, delete

- **Edit** changes the name, icon, badge, update check and Claude Code folder. Renaming changes only the displayed
  name and the app's file name. The data folder, bundle id and signature identity stay the same, so your login and
  permissions are kept. Changing the name, the icon or the Claude Code folder rebuilds the instance (the folder is
  also written into the app), which requires it to be closed. The update check is the only setting that changes
  without a rebuild.
- **Delete** moves the app to the Trash. Choose whether the login and data folder go to the Trash too. When you keep
  the data, Doppel remembers the instance: open **New instance ▾ → Restore a deleted instance…** to bring it back
  with the same bundle id and data folder, so you are still signed in and macOS keeps its privacy permissions.
  (Creating a new instance with the same name does not reuse that data: it gets a fresh folder, such as
  `Claude-work-2`.) **Forget** removes an entry from that list without touching its data folder, which stays on
  disk. If the data folder is gone or not available (an unmounted volume), the entry can only be forgotten. If two
  entries could be mistaken for each other, `doppel restore` and `doppel forget` ask for the id shown by
  `doppel list --kept`. Delete only moves an app to the Trash when it is that instance's own: an app that was moved
  and replaced by another one is left alone, with a warning.
- **Import an existing copy** (Settings or the menu next to **New instance**) takes over a hand-made copy of Claude
  (a `Claude.app` with a wrapper script and its own data folder), keeps its login and data, and rebuilds it with the
  Doppel launcher. The same as `doppel adopt`.

## Usage: CLI

Everything the GUI does is also available as `doppel` (see [Install](#4-install-the-doppel-command-in-the-terminal)).
An *instance* argument is an id, a slug or a name.

```text
Usage: doppel [OPTIONS] <COMMAND>

Commands:
  list      List the instances with their version and status
  create    Create a new instance and build it
  edit      Change an instance (name, icon, update check, Claude config directory)
  rebuild   Rebuild instances from the installed Claude app (after Claude updates)
  delete    Delete an instance: its app and, unless kept, its data
  restore   Bring back an instance that was deleted with its login and data kept (see `list --kept`)
  forget    Drop the record of a deleted instance whose data was kept (the data stays on disk)
  adopt     Import a hand-made copy of Claude as an instance and rebuild it with the launcher
  open      Open an instance
  quit      Quit an instance
  login     Sign in to an instance: quit the other Claude apps, then open only this one
  doctor    Check instances, signatures, the signing identity and the Chrome native messaging host
  signing   Set up and choose the code-signing identity of instances
  settings  Show or change the settings
```

| Command                                                | What it does                                                                                         |
| ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| `doppel list [--json]`                                 | Lists instances with version and status. `--json` is a stable format for scripts.                    |
| `doppel list --kept [--json]`                          | Lists deleted instances whose login and data were kept and that `doppel restore` can bring back.     |
| `doppel create --name <NAME> [icon] [options]`         | Creates and builds an instance.                                                                      |
| `doppel edit <INSTANCE> [options]`                     | Renames or re-icons an instance, toggles its update check, sets its Claude Code folder.              |
| `doppel rebuild <INSTANCE> \| --all \| --outdated`     | Rebuilds from the installed Claude. `--launch` waits for it to quit, rebuilds and reopens it.        |
| `doppel delete <INSTANCE> [--keep-data] [-y]`          | Moves the app (and unless `--keep-data`, the data) to the Trash. Asks first unless `-y`.             |
| `doppel restore <DELETED> [--name <NAME>]`             | Brings back a deleted instance (id, slug or name; use the id when the name is ambiguous) with the same bundle id and data folder, and builds it. `--name` picks another name if the old one is taken. |
| `doppel forget <DELETED>`                              | Drops the record of a deleted instance. The data folder is not touched and stays on disk.            |
| `doppel adopt <APP> [--name <NAME>]`                   | Imports a hand-made copy of Claude and rebuilds it with the launcher.                                |
| `doppel open <INSTANCE>` / `doppel quit <INSTANCE>`    | Opens or quits an instance.                                                                          |
| `doppel login <INSTANCE> [-y]`                         | Quits the other Claude apps and opens only this instance, for the `claude://` sign-in.               |
| `doppel doctor [--json]`                               | Checks instances, signatures, the signing identity and the Chrome native messaging host.             |
| `doppel signing status [--json]`                       | Shows the state of the signing certificate.                                                          |
| `doppel signing setup [-y] [--renew]`                  | Creates "Doppel Local Signing" (or repairs its trust). `--renew` replaces an expiring certificate.   |
| `doppel signing use <doppel-local\|adhoc\|identity:X>` | Chooses the identity. Same as `doppel settings set signing`.                                         |
| `doppel settings get [--json]`                         | Shows the settings.                                                                                  |
| `doppel settings set <KEY> <VALUE>`                    | Keys: `base-app-path` (a path or `auto`), `signing`, `max-instances` (1 to 10), `default-update-check` (`on`/`off`). |

`-y` is short for `--yes` (skip the confirmation).

Icon options of `create` and `edit` (they cannot be mixed): `--preset <ID>` (`white-orange`, `dark-orange`,
`blue-white`, `green-white`, `purple-white`, `red-white`, `teal-white`, `amber-dark`), or `--bg '#RRGGBB' --star
'#RRGGBB'`, or `--custom-icon <PNG>`. `--badge <XY>` adds a badge (`edit` also has `--no-badge`). Other options:
`--no-update-check` (`create`) or `--update-check on|off` (`edit`), `--claude-config-dir <DIR>` (and
`--no-claude-config-dir` on `edit`), and `--launch` on `create`.

Global options, accepted by every command: `--apps-dir <DIR>` (where instance apps go; default `/Applications`, or `~/Applications` when you cannot write
to `/Applications`, the same rule as the installer, so the app and the CLI agree),
`--data-root <DIR>`, `--launcher <FILE>`, `--no-register` and `--no-amfi-smoke`. They exist for tests and power
users. `doppel <command> --help` documents each command.

Examples:

```bash
doppel signing setup                                  # once: create the local certificate
doppel create --name Work --preset blue-white --badge W
doppel create --name Personal --bg '#2d6a4f' --star '#ffffff' --no-update-check
doppel list
doppel login Personal                                 # quits other Claude apps, opens Personal to sign in
doppel edit Work --name "Work (Acme)"                 # keeps login and permissions
doppel rebuild --outdated                             # after Claude updated
doppel delete Personal --keep-data -y
doppel list --kept                                    # deleted instances that can come back
doppel restore Personal                               # same login, same permissions
doppel doctor --json
```

Exit codes: `0` success, `1` failure (including `doctor` finding failed checks, a refused confirmation and
`rebuild --all` with failures), `2` invalid command line, `3` the official Claude app is not installed (`create`,
`rebuild`, `adopt`). `DOPPEL_HOME` moves the Doppel store folder.

## Windows

On Windows an instance is a **shortcut** that starts the installed Claude with a data folder of its own. Nothing is
copied, signed or rebuilt, so every instance always runs the Claude version you have installed.

You need **Windows 11** (x64 or ARM64) and Claude Desktop installed from
[claude.ai/download](https://claude.ai/download) or the Microsoft Store. The older installation of Claude that is not a
Windows package is detected but not supported. In a PowerShell window you opened yourself (not inside Claude):

```powershell
irm https://raw.githubusercontent.com/caianmeirelescm/claude-doppel/main/install.ps1 | iex
```

[install.ps1](install.ps1) downloads the installer of the latest stable release, checks its SHA-256 checksum and runs it
for your user, without administrator rights. It refuses to run while Doppel is open. `DOPPEL_VERSION` and
`DOPPEL_INSTALL_DIR` work as on macOS. **Read the script first.** You can also download the `-setup.exe` from the
[Releases](https://github.com/caianmeirelescm/claude-doppel/releases) page. The installer is **not signed yet**, so
SmartScreen may ask you to confirm (**More info > Run anyway**). To build from source, use
`pnpm -C app sidecars` and `pnpm -C app tauri build --bundles nsis`.

What differs from macOS:

- **Where things are.** Shortcuts: Start menu, folder *Claude Instances*. Data:
  `%LOCALAPPDATA%\Claude-Data\Doppel-<slug>`. Uninstalling Doppel leaves the instances and their data; delete the
  instances first if you do not want them.
- **Sign in.** Press **Sign in**, which opens the instance, and sign in with the **code sent by e-mail**. A sign-in that
  ends in the browser (Google, for example) returns a `claude://` link, and Windows gives it to your main Claude: copy
  that link instead of opening it, and use **Paste link** (or `doppel login <instance> --paste`, which reads it from the
  input). Doppel changes no registered link handler.
- **Taskbar.** Each instance has its own button. The small `doppel-launcher.exe` stays running with it for that.
- **Terminal.** **Settings > Terminal command > Add to PATH** adds the install folder to your user `PATH`. Remove it
  there before you uninstall, or the (harmless) entry stays.
- There is no signing, update check, **Rebuild** (it is **Repair**, which makes the shortcut again) or import. Delete
  uses the Recycle Bin.

Known limitations on Windows: an update of Claude may close the open instances; Doppel does not reopen them.
Commands that change something refuse to run in a terminal inside Claude, because Windows redirects its AppData.
**Not verified:** Cowork in an instance (it may not run in several at the same time), Claude in Chrome with several
instances, and physical x64 PCs (developed on ARM64; x64 is covered by the CI). What was checked is recorded in
[docs/spikes/m7-windows.md](docs/spikes/m7-windows.md).

## How it works

This section describes macOS; for Windows see [Windows](#windows) and [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

- **A copy per account.** An instance is a copy of the installed `Claude.app` with its own bundle identifier
  (`com.anthropic.claudefordesktop.doppel.<slug>`), display name and icon, placed in `/Applications` (or `~/Applications` if you cannot write to `/Applications`).
- **`--user-data-dir`.** Electron keeps all its data in one folder. The instance starts Claude with
  `--user-data-dir=~/Library/Application Support/Claude-<slug>`, so each account has its own login, chats and
  settings. The folder name and bundle id never change after creation, even if you rename the instance.
- **Clone copy.** The copy uses `clonefile` (APFS copy-on-write), so it is nearly instant and shares disk blocks with
  the original.
- **Launcher.** Doppel renames the real executable `Contents/MacOS/Claude` to `Claude-bin` and installs a small
  compiled launcher (not a script) in its place. On open, the launcher reads which instance it is, optionally
  compares the installed Claude version with the one the instance was built from, and then `exec`s `Claude-bin`
  with the data folder. If anything is missing, it just opens the instance: it never blocks you.
- **Signing and permissions (TCC).** macOS ties a privacy permission to the code requirement of the signed process.
  The bundle and the real process (`Claude-bin`) must carry the same identity and identifier, and the identity must
  be stable. Doppel signs in this order: the whole bundle, then `Claude-bin` with the bundle identifier, then the
  bundle again, and verifies that `Claude-bin` satisfies the bundle's designated requirement before it replaces the
  old app. The hardened runtime is not enabled, so JIT and the microphone work without extra entitlements.
- **Never touch `CFBundleName`.** Electron uses it to find its helper apps; changing it breaks the app with
  "Unable to find helper app". Doppel changes only `CFBundleIdentifier` and `CFBundleDisplayName`, adds a
  `DoppelInstanceId` key, and removes `CFBundleIconName` so that the custom `.icns` shows instead of the one in
  `Assets.car`.
- **Entitlements and Cowork.** Cowork needs the `com.apple.security.virtualization` entitlement. Doppel reads the
  entitlements of the installed Claude and re-applies them, minus the keys that are bound to Anthropic's developer
  team (those make macOS kill a re-signed app). See [docs/spikes/cowork.md](docs/spikes/cowork.md) for the method
  and what was and was not verified.
- **Configuration lives outside the bundle.** Names, icons and the update-check toggle are in
  `~/Library/Application Support/Doppel/instances.json`, so changing a toggle never invalidates a signature.

More detail, with diagrams: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). The interface rules and tokens are in
[docs/DESIGN.md](docs/DESIGN.md).

## Known limitations

- **Instances cannot link this computer to a Claude session**, so **local folders cannot be attached** to Cowork
  and new-experience sessions in an instance (Claude shows *"This session couldn't be linked to a computer"*). To
  identify the Mac, Claude keeps a hardware-bound key in a Keychain access group that only Anthropic's team can sign
  for (`keychain-access-groups`). macOS refuses to launch a re-signed copy that claims it, so Doppel drops it, and the
  key read fails with `errSecMissingEntitlement` (-34018). Everything else in Cowork that does not need the link
  works: the VM support check passes (`virtSupport: supported`), and chat, projects, artifacts and file uploads work.
  Workaround: attach the files to the chat, or use local folders from the official Claude app. Verified on Claude
  18.19841.0; see [docs/spikes/cowork.md](docs/spikes/cowork.md).
- **Cowork downloads its VM image once per instance** (about 1.4 GB each), because the image lives in the
  instance's data folder. By reading the code, two instances should be able to run two VMs at once, but that has not
  been tested.
- **Logs are shared.** Every instance writes to `~/Library/Logs/Claude`, because Claude only moves its data folder.
  Keep that in mind when you read or send logs.
- **Claude in Chrome** registers one native messaging host, and it points at the last Claude app that was opened.
  `doppel doctor` shows which instance it points to.
- **A Keychain prompt may appear** ("Claude Safe Storage" is shared). Choose **Always Allow**.
- **Copies do not update by themselves.** The built-in updater of Claude cannot replace a re-signed copy, so after
  Claude updates, rebuild your instances (the update dialog or **Update all outdated**).
- **Claude Code and Cowork share `~/.claude` by default.** Only the login is isolated unless you set a separate
  folder per instance.
- **The `claude://` sign-in** goes to one app at a time (see [Sign in](#sign-in-to-an-instance)).
- **Instances are limited to 10.** The limit is adjustable from 1 to 10.
- The real trust prompt of the local certificate (the step that asks for your password)
  has been exercised on temporary keychains but not yet on many machines. Please report what you see.

## Troubleshooting

| Symptom                                               | What to do                                                                                                                                                                                  |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Privacy permissions are asked for again after a rebuild | The instance was signed ad-hoc or with a different identity. Check Settings > Signing or `doppel signing status`. Use Doppel Local Signing, then rebuild and grant the permission once more. |
| The icon did not change                               | Rebuild the instance. If the Dock still shows the old one, remove the Dock item and open the instance again (macOS caches icons). Doppel removes `CFBundleIconName` for you; do not add it back. |
| "Unable to find helper app"                           | The `CFBundleName` of a copy was changed (by hand or by another tool). Rebuild the instance with Doppel.                                                                                     |
| The sign-in went to the wrong app                     | `claude://` links go to whichever Claude is open. Quit every Claude app and use **Sign in** (or `doppel login <instance>`), which closes the others for you.                                |
| An instance will not open after Claude updated        | Run `doppel doctor`. Then `doppel rebuild <instance>` (or **Update** in the app).                                                                                                           |
| "Doppel Local Signing" is untrusted or missing        | Settings > Signing > **Set up signing**, or `doppel signing setup`. macOS asks for your password once.                                                                                      |
| The certificate is expiring                           | `doppel signing setup --renew`. A new certificate has a new identity, so macOS asks again for the privacy permissions of your instances.                                                   |
| macOS says the Doppel app is from an unidentified developer | The release is not notarized yet. Use the one-line installer, or go to **System Settings > Privacy & Security > Open Anyway**, or run `xattr -dr com.apple.quarantine "/Applications/Doppel for Claude.app"`.                                                    |
| `doppel: command not found`                           | Install the command from Settings > Terminal command and add `~/.local/bin` to your `PATH` (see [Install](#4-install-the-doppel-command-in-the-terminal)).                                   |
| `Claude Desktop is not installed` (exit code 3)       | Install it from [claude.ai/download](https://claude.ai/download), or set its location: `doppel settings set base-app-path /path/to/Claude.app`.                                            |
| A Keychain prompt appears                             | Choose **Always Allow** so it is not repeated.                                                                                                                                              |

## Roadmap

- **Linux:** support for the official [Claude Desktop for Linux (beta)](https://code.claude.com/docs/en/desktop-linux)
  (`.deb`, Ubuntu/Debian), with one `.desktop` launcher per instance. Needs a spike first; see
  [docs/PORTING.md](docs/PORTING.md#linux).
- **Signed releases:** a Developer ID and notarization on macOS and a signed installer on Windows, so the first-launch
  warnings go away.
- Per-instance isolation of Claude Code and Cowork settings as a more visible option.

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for the development setup, the checks
that must pass and the safety rules for tests. Report security problems privately, as described in
[SECURITY.md](SECURITY.md). Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## License

[MIT](LICENSE)

## Credits

- The macOS approach is based on Rafael Pazini's article
  [Claude Desktop com duas contas no macOS: como rodar pessoal e empresa lado a lado](https://dev.to/rflpazini/claude-desktop-com-duas-contas-no-macos-como-rodar-pessoal-e-empresa-lado-a-lado-5aik).
- Built with [Tauri](https://tauri.app), [Svelte](https://svelte.dev) and Rust.
