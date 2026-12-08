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

- Create, rename, re-icon and delete up to 10 instances from a GUI, or from the `doppel` command line.
- Each instance has its own data folder, so its login, chats and settings never mix with another account.
- Icons: color presets that recolor the Claude star, your own image, and an optional one or two character badge.
- Delete with or without the login and data, and restore an instance whose data you kept.
- A guided sign-in for each instance (see [Sign in to an instance](#sign-in-to-an-instance)).
- Your main Claude app comes first in the grid as a read-only card marked **Official app** (see
  [The official Claude app](#the-official-claude-app)).
- `doppel doctor` checks your instances and a few known conflicts.
- Doppel updates itself from the GitHub releases (see [Updating Doppel](#updating-doppel)).
- Runs on macOS and Windows 11. Linux is on the [roadmap](#roadmap).

### macOS and Windows

Doppel works differently on each system, because the systems start Claude differently:

|                           | macOS                                                                 | Windows 11                                                        |
| ------------------------- | --------------------------------------------------------------------- | ----------------------------------------------------------------- |
| An instance is            | a copy of `Claude.app` (an APFS clone, so it takes little disk space) | a Start menu shortcut that starts the installed Claude            |
| It appears in             | Applications and the Dock, with its name and icon                     | the Start menu and the taskbar, with its name, icon and own button |
| Its data folder           | `~/Library/Application Support/Claude-<slug>`                         | `%LOCALAPPDATA%\Claude-Data\Doppel-<slug>`                        |
| After Claude updates      | the instance offers to rebuild itself (update check, can be off)      | nothing to do: it always runs the installed Claude                |
| Signing                   | stable signature, so privacy permissions are kept between rebuilds    | not needed                                                        |
| Sign in                   | Doppel closes the other Claude apps first                             | with a code sent by e-mail (not with Google)                      |
| Delete goes to            | the Trash                                                             | the Recycle Bin                                                   |
| `doppel` in the terminal  | a link in `~/.local/bin`                                              | the install folder added to your user `PATH`                      |
| Import a hand-made copy   | yes (`doppel adopt`)                                                  | no                                                                |

## Requirements

### macOS

- macOS 13 or later, on Apple Silicon or Intel. The prebuilt releases (the installer and the `.dmg`) are built for
  Apple Silicon; on an Intel Mac, [build from source](#build-from-source).
- The official Claude Desktop app installed (from [claude.ai/download](https://claude.ai/download)).
- Free disk space for each instance. APFS clones share most of the data with the original until it changes.
- No Apple Developer account. Doppel creates its own local signing certificate; an Apple Development certificate
  is optional.

### Windows

- Windows 11 (build 22000 or later), x64 or ARM64. Windows 10 is not supported.
- Claude Desktop installed from [claude.ai/download](https://claude.ai/download) or the Microsoft Store. The older
  installation of Claude that is not a Windows package is detected but not supported.
- No administrator rights: Doppel installs for your user.

## Install

### macOS: one-line installer (recommended)

```bash
curl -fsSL https://raw.githubusercontent.com/caianmeirelescm/claude-doppel/main/install.sh | bash
```

The script downloads the latest release from GitHub, checks its SHA-256 checksum, and installs
**Doppel for Claude** in `/Applications` (or `~/Applications` if you cannot write to `/Applications`). It needs no
administrator rights, refuses to run while Doppel is open or while another installer is working in the same folder,
and only ever replaces an older Doppel for Claude. "Latest" means the latest stable release: a prerelease
(for example `v0.3.0-rc.1`) is never picked. Set `DOPPEL_VERSION=v0.2.0` to install a specific version (a prerelease
too) or `DOPPEL_INSTALL_DIR=<folder>` to choose the folder.

Why this does not trigger the macOS "unidentified developer" warning: macOS marks files that a *browser*
downloads with a quarantine attribute (`com.apple.quarantine`), and Gatekeeper blocks a quarantined app that is not
notarized. `curl` does not set that attribute, so the app opens normally. The app is still ad-hoc signed and not
notarized (see the [roadmap](#roadmap)), and the checksum comes from the same release as the file, so it protects
against a corrupt download, not against a compromised release. As with any `curl | bash`, **read the script first**:
[install.sh](install.sh) is short, and you can download it, read it and run it with `bash install.sh`.

### macOS: download the `.dmg`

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

   If you prefer not to trust a binary you did not build, [build from source](#build-from-source) and read the code
   first.

### Windows: one-line installer (recommended)

In a PowerShell window you opened yourself (not a terminal inside Claude):

```powershell
irm https://raw.githubusercontent.com/caianmeirelescm/claude-doppel/main/install.ps1 | iex
```

[install.ps1](install.ps1) downloads the installer of the latest stable release for your PC (x64 or ARM64), checks its
SHA-256 checksum and runs it for your user, without administrator rights. It refuses to run while Doppel is open or
while another run of it is working. `DOPPEL_VERSION` and `DOPPEL_INSTALL_DIR` work as on macOS. As with any
`irm | iex`, **read the script first**.

### Windows: download the installer

Download `Doppel-for-Claude_<version>_x64-setup.exe` (or `_arm64-setup.exe`) from the
[Releases](https://github.com/caianmeirelescm/claude-doppel/releases) page and run it. A `SHA256SUMS.txt` file is
next to it. The installer is **not signed yet**, so SmartScreen may ask you to confirm (**More info > Run anyway**).

Uninstall Doppel from **Settings > Apps**. That leaves your instances and their data; delete the instances first if you
do not want them.

### Build from source

You need [rustup](https://rustup.rs) (stable Rust), Node.js (LTS) and [pnpm](https://pnpm.io). On Windows you also need
the Visual Studio Build Tools with the C++ workload.

```bash
git clone https://github.com/caianmeirelescm/claude-doppel.git
cd claude-doppel
pnpm -C app install --frozen-lockfile
pnpm -C app sidecars                              # builds the doppel CLI and the launcher (release)
pnpm -C app tauri build --bundles app,dmg         # macOS: the app and the .dmg
pnpm -C app tauri build --bundles nsis            # Windows: the installer
```

On macOS the result is in `target/release/bundle/macos/Doppel for Claude.app` and `target/release/bundle/dmg/`. Copy the
app to `/Applications`. A build you made yourself is not quarantined, so macOS opens it without a warning. If the `.dmg`
step stops with a Finder "AppleEvent timed out" error (the bundler asks Finder to lay out the disk image window), run
the same command with `CI=true` in front of it, which skips that cosmetic step. On Windows the installer is in
`target/release/bundle/nsis/`.

### The `doppel` command in the terminal

The command line tool is installed with the app. To use it from any terminal, open the app and go to
**Settings > Terminal command**. Run `doppel --help` to check it works.

**macOS.** Press **Install `doppel` command**. This creates a symbolic link `~/.local/bin/doppel` that points at the tool
inside the app (`Doppel for Claude.app/Contents/MacOS/doppel`).

- The folder `~/.local/bin` is created if it does not exist.
- A regular file named `doppel` there is never overwritten. A link that points somewhere else is only replaced when
  you choose **Replace the link**.
- If `~/.local/bin` is not on your `PATH`, the page shows the line to add to `~/.zshrc`:

  ```bash
  export PATH="$HOME/.local/bin:$PATH"
  ```

- The link follows the app. If you move or delete the app, install the command again.
- Press **Remove** to take the link away. Doppel only removes a link that points at the app (or at nothing).

**Windows.** Press **Add to PATH**, which adds the install folder to your user `PATH`. Open a new terminal afterwards.
Remove it on the same page before you uninstall Doppel, or the (harmless) entry stays.

### Updating Doppel

Doppel for Claude updates itself from the GitHub releases. The **Doppel for Claude** section at the top of
**Settings** shows whether a newer version is out (the Settings item in the sidebar gets a dot, and About mentions it;
while Claude Desktop is not installed, the welcome screen shows it instead and has **Check for Doppel updates**), and
**Update to …** downloads the file for your system from that release, checks its SHA-256 against the release's
`SHA256SUMS.txt`, installs it and opens Doppel again. Your instances and their data are not touched, and they can stay
open.

- **macOS:** the new app is unpacked next to the current one. Its bundle identifier, version and signature are checked
  before the two are swapped, and if anything fails the current app stays as it was. This works when Doppel is in a
  folder you can write to, such as the one the installer chose. A copy that macOS runs from a temporary read-only place
  (App Translocation) cannot update itself: move it to Applications and open it from there. Each instance keeps the
  launcher it was built with until it is rebuilt.
- **Windows:** the installer of the new version runs silently in the same folder and opens Doppel when it is done.
  Only an installed copy (with `uninstall.exe` next to it) updates itself.
- **When it looks:** when Doppel opens, if **Check for updates when Doppel opens** is on (the default), and when you
  press **Check for updates** in Settings or choose **Doppel for Claude > Check for Updates…** in the macOS menu bar. A check is one request to GitHub that downloads the small `SHA256SUMS.txt` of the latest
  release (GitHub sees your IP address and Doppel's version in the user agent). Nothing is downloaded or installed until
  you press the button. Turn the check off in Settings or with `doppel settings set check-app-updates off`.
- **Trust:** the same as the installers: HTTPS from GitHub plus the checksum from the same release, which protects
  against a corrupt download, not against a compromised release. A prerelease is never offered.
- When Doppel cannot update itself (a development build, an Intel Mac, a folder it cannot write to), Settings says why and
  links to the release page. Running the one-line installer again also updates Doppel.

## First run

1. **Claude Desktop must be installed.** If it is not, Doppel shows a welcome screen with a download button and
   continues on its own when Claude is installed. On macOS, if Claude is somewhere unusual, choose
   **I installed it somewhere else...** and pick it.
2. **macOS only: set up signing.** Press **Set up signing** (first-run step, also in Settings). This is what happens:
   - Doppel generates a self-signed certificate named **Doppel Local Signing** on your Mac and puts it, with its
     private key, in your login keychain. The key is not exportable and never leaves the Mac. Nothing is created
     until you press the button.
   - macOS asks for your login password **once**, to trust the certificate for code signing.
   - Every instance is then signed with it.

   **Why:** macOS remembers each privacy permission together with the app's *code requirement*. With a stable
   certificate the requirement is the same after every rebuild, so permissions stay granted. An ad-hoc signature
   changes with every build, so macOS would ask again each time. Details are in [docs/signing.md](docs/signing.md).

   **Optional:** use an Apple Development certificate you already have (Settings > Signing > Use another
   certificate) or `doppel signing use identity:<name-or-sha1>`. Ad-hoc signing exists as a last resort and warns
   that permissions will not persist. If macOS shows a prompt about `codesign` using the key the first time an
   instance is built, choose **Always Allow**.

On Windows there is nothing to set up: you can create instances right away.

## Using the app

### The official Claude app

The Claude app you installed comes first in the grid, marked **Official app**, with its icon, its version and whether
it is running. It is there so you can see all your Claude apps in one place and open or quit the main one, like an
instance. **Open** opens Claude on its own account and data, as the Dock or the Start menu would (on macOS `open -a`
with no arguments; on Windows its app execution alias, or the package's activation when the alias is off). While
Claude runs, the button is **Quit** instead, which asks it to quit as its own Quit would.

Doppel never edits, rebuilds, repairs, signs, deletes or re-icons the official app, never signs it in and never gives
it a data folder. It is not an instance: it does not count toward the 10 instances, and `doppel list` does not show it
(its version is in the `BASE` column). When Claude is not installed, the welcome screen appears instead.

### Create an instance

Press **New instance**. Give it a name (up to 40 characters; it becomes the name in Applications and the Dock on macOS,
or in the Start menu on Windows), choose an icon, and press **Create instance**. A progress bar follows the steps.

- **Icon:** pick a color preset, set your own background and star colors, or use your own PNG or JPEG image. The
  preview is rendered live. Add an optional badge (one or two letters or digits) to tell similar icons apart.
- **Check for Claude updates when opening** (macOS): on by default (set the default in Settings).
- **Advanced:** a separate Claude Code settings folder for this instance (`CLAUDE_CONFIG_DIR`). By default every
  instance shares `~/.claude`; this gives the instance its own Claude Code and Cowork settings.

On macOS, Doppel copies the installed Claude, installs its launcher, sets the name and icon, signs the copy and verifies
it. On Windows it creates the shortcut in the Start menu folder *Claude Instances*, with the instance's icon.

### Sign in to an instance

Claude finishes a login that goes through the browser by opening a `claude://` link, and the system delivers that link
to **one** Claude app only. Doppel handles this differently on each system.

**macOS.** Press **Sign in** on a card. The link goes to whichever Claude app is open, so Doppel first lists the Claude
apps that are running, asks you to confirm, quits them, and then opens only the instance you chose. Sign in with that
account in the browser and return to the app. After that, you can open all your instances together.
(`doppel login <instance>` does the same from a terminal.) Quitting your main Claude app also stops the sessions running
in it, including Claude Code. Save your work first.

**Windows.** A `claude://` link always goes to your main Claude, so sign in to an instance with a **code sent by
e-mail**:

1. Press **Sign in**, which opens the instance.
2. In its window, type your e-mail address. Do not use **Continue with Google**: that sign-in goes to your main Claude.
   An account you created with Google works too, with its Gmail address.
3. Claude e-mails you a sign-in link. Open it. When the browser asks to open Claude, choose **Cancel**.
4. On that page, choose to sign in with a code instead. Type the code it shows in the instance's window.

**Paste link** on the card (or `doppel login <instance> --paste`, which reads the link from the input) hands a copied
`claude://` link to the instance. It is a fallback that has not been verified with a real sign-in. The link is never
logged or stored, and Doppel changes no registered link handler.

### Updates (macOS)

A copy does not update by itself, because Claude's built-in updater cannot replace a re-signed copy. When an instance
with the update check on is opened and the installed Claude app is newer than the one the instance was built from, a
dialog offers **Update**, **Not now** or **Skip this version**. Update closes the instance, rebuilds it from the
installed Claude and opens it again. The main window shows *Update available* on outdated instances and has
**Update all outdated**. The setting that controls the check lives outside the app bundle, so turning it off does not
break the signature.

On Windows an instance always runs the installed Claude, so there is nothing to update. An update of Claude may close
the open instances; open them again afterwards.

### Privacy permissions (macOS)

The first time an instance needs Screen Recording, Accessibility, Files and Folders and so on, macOS asks, as it
does for any app, and lists the instance by its name. Because the signature is stable, the permission survives
rebuilds, renames and Claude updates. A Keychain prompt for "Claude Safe Storage" can appear after a rebuild;
choose **Always Allow**.

### Rename, edit, delete

- **Edit** changes the name, icon, badge, update check and Claude Code folder. Renaming changes only the displayed
  name (and, on macOS, the app's file name). The data folder stays the same, so your login is kept. On macOS the
  bundle id and signature identity stay too, so permissions are kept; changing the name, the icon or the Claude Code
  folder rebuilds the instance, which requires it to be closed. The update check is the only setting that changes
  without a rebuild.
- **Repair** (Windows) makes the shortcut again, for example after it was deleted by hand. On macOS this is
  **Rebuild**.
- **Delete** moves the instance to the Trash (macOS) or the Recycle Bin (Windows). Choose whether the login and data
  folder go too. On Windows a running instance must be closed first. When you keep the data, Doppel remembers the instance:
  open **New instance ▾ → Restore a deleted instance…** to bring it back with the same data folder, so you are still
  signed in (on macOS also with the same bundle id, so macOS keeps its privacy permissions). Creating a new instance
  with the same name does not reuse that data: it gets a fresh folder, such as `Claude-work-2` on macOS. **Forget** removes an
  entry from that list without touching its data folder, which stays on disk. If the data folder is gone or not
  available (an unmounted volume), the entry can only be forgotten. If two entries could be mistaken for each other,
  `doppel restore` and `doppel forget` ask for the id shown by `doppel list --kept`. Delete only removes an instance
  that is Doppel's own: an app or shortcut that was replaced by another one is left alone, with a warning.
- **Import an existing copy** (macOS; Settings or the menu next to **New instance**) takes over a hand-made copy of
  Claude (a `Claude.app` with a wrapper script and its own data folder), keeps its login and data, and rebuilds it
  with the Doppel launcher. The same as `doppel adopt`.

## Command line

Everything the GUI does is also available as `doppel` (see
[The `doppel` command in the terminal](#the-doppel-command-in-the-terminal)). An *instance* argument is an id, a slug or
a name. On Windows, run commands that change something in a terminal you opened yourself: they refuse to run in a
terminal inside Claude, because Windows redirects its AppData.

```text
Usage: doppel [OPTIONS] <COMMAND>

Commands:
  list      List the instances with their version and status
  create    Create a new instance and build it
  edit      Change an instance (name, icon, update check, Claude config directory)
  rebuild   Rebuild instances from the installed Claude app (after Claude updates)
  delete    Delete an instance: its app and, unless kept, its data
  adopt     Import a hand-made copy of Claude as an instance and rebuild it with the launcher
  restore   Bring back an instance that was deleted with its login and data kept (see `list --kept`)
  forget    Drop the record of a deleted instance whose data was kept (the data stays on disk)
  open      Open an instance
  quit      Quit an instance
  login     Sign in to an instance: quit the other Claude apps, then open only this one
  doctor    Check instances, signatures, the signing identity and the Chrome native messaging host
  signing   Set up and choose the code-signing identity of instances
  settings  Show or change the settings
```

| Command                                                | What it does                                                                                         |
| ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| `doppel list [--json]`                                 | Lists instances with version and status. `--json` is a stable format for scripts. The official app is not an instance and is not listed. |
| `doppel list --kept [--json]`                          | Lists deleted instances whose login and data were kept and that `doppel restore` can bring back.     |
| `doppel create --name <NAME> [icon] [options]`         | Creates and builds an instance.                                                                      |
| `doppel edit <INSTANCE> [options]`                     | Renames or re-icons an instance, toggles its update check, sets its Claude Code folder.              |
| `doppel rebuild <INSTANCE> \| --all \| --outdated`     | macOS: rebuilds from the installed Claude; `--launch` waits for it to quit, rebuilds and reopens it. Windows: repairs the shortcut. |
| `doppel delete <INSTANCE> [--keep-data] [-y]`          | Moves the instance (and unless `--keep-data`, the data) to the Trash or Recycle Bin. Asks first unless `-y`. |
| `doppel restore <DELETED> [--name <NAME>]`             | Brings back a deleted instance (id, slug or name; use the id when the name is ambiguous) with the same data folder, and builds it. `--name` picks another name if the old one is taken. |
| `doppel forget <DELETED>`                              | Drops the record of a deleted instance. The data folder is not touched and stays on disk.            |
| `doppel adopt <APP> [--name <NAME>]`                   | macOS: imports a hand-made copy of Claude and rebuilds it with the launcher.                         |
| `doppel open <INSTANCE>` / `doppel quit <INSTANCE>`    | Opens or quits an instance.                                                                          |
| `doppel login <INSTANCE> [-y]`                         | macOS: quits the other Claude apps and opens only this instance, for the `claude://` sign-in. Windows: opens the instance. |
| `doppel login <INSTANCE> --paste`                      | Windows: reads a `claude://` sign-in link from the input and hands it to the instance.               |
| `doppel doctor [--json]`                               | Checks instances, the Chrome native messaging host and known conflicts (on macOS also signatures and the signing identity). |
| `doppel signing status [--json]`                       | macOS: shows the state of the signing certificate.                                                   |
| `doppel signing setup [-y] [--renew]`                  | macOS: creates "Doppel Local Signing" (or repairs its trust). `--renew` replaces an expiring certificate. |
| `doppel signing use <doppel-local\|adhoc\|identity:X>` | macOS: chooses the identity. Same as `doppel settings set signing`.                                  |
| `doppel settings get [--json]`                         | Shows the settings.                                                                                  |
| `doppel settings set <KEY> <VALUE>`                    | Keys: `base-app-path` (a path or `auto`), `signing`, `max-instances` (1 to 10), `default-update-check` and `check-app-updates` (`on`/`off`). |

`-y` is short for `--yes` (skip the confirmation).

Icon options of `create` and `edit` (they cannot be mixed): `--preset <ID>` (`white-orange`, `dark-orange`,
`blue-white`, `green-white`, `purple-white`, `red-white`, `teal-white`, `amber-dark`), or `--bg '#RRGGBB' --star
'#RRGGBB'`, or `--custom-icon <PNG>`. `--badge <XY>` adds a badge (`edit` also has `--no-badge`). Other options:
`--no-update-check` (`create`) or `--update-check on|off` (`edit`), `--claude-config-dir <DIR>` (and
`--no-claude-config-dir` on `edit`), and `--launch` on `create`.

Global options, accepted by every command: `--apps-dir <DIR>` (where instances go; on macOS `/Applications`, or
`~/Applications` when you cannot write to `/Applications`, the same rule as the installer, so the app and the CLI agree;
on Windows a Start menu folder), `--data-root <DIR>`, `--launcher <FILE>`, and on macOS `--no-register` and
`--no-amfi-smoke`. They exist for tests and power users. `doppel <command> --help` documents each command.

Examples:

```bash
doppel signing setup                                  # macOS, once: create the local certificate
doppel create --name Work --preset blue-white --badge W
doppel create --name Personal --bg '#2d6a4f' --star '#ffffff' --no-update-check
doppel list
doppel login Personal                                 # macOS: quits other Claude apps, opens Personal to sign in
doppel edit Work --name "Work (Acme)"                 # keeps the login
doppel rebuild --outdated                             # macOS: after Claude updated
doppel delete Personal --keep-data -y
doppel list --kept                                    # deleted instances that can come back
doppel restore Personal                               # same login
doppel doctor --json
```

Exit codes: `0` success, `1` failure (including `doctor` finding failed checks, a refused confirmation and
`rebuild --all` with failures), `2` invalid command line, `3` the official Claude app is not installed (`create`,
`rebuild`, `adopt`). `DOPPEL_HOME` moves the Doppel store folder.

## How it works

More detail, with diagrams: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). The interface rules and tokens are in
[docs/DESIGN.md](docs/DESIGN.md).

### On macOS

- **A copy per account.** An instance is a copy of the installed `Claude.app` with its own bundle identifier
  (`com.anthropic.claudefordesktop.doppel.<slug>`), display name and icon, placed in `/Applications` (or
  `~/Applications` if you cannot write to `/Applications`).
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

### On Windows

- **A shortcut per account.** Claude is a Windows package, which cannot be copied. An instance is a shortcut in the
  Start menu folder *Claude Instances* that runs the small `doppel-launcher.exe` with the instance's id. The launcher
  starts the installed Claude through its app execution alias, which stays the same across Claude updates.
- **`--user-data-dir`.** The launcher always passes `--user-data-dir=%LOCALAPPDATA%\Claude-Data\Doppel-<slug>`. That is
  the kind of folder Windows leaves in place for the Claude package (other AppData writes are redirected into the
  package and would be lost if Claude were uninstalled), and the one the Cowork service can address.
- **Taskbar.** Claude gives all its windows the same taskbar identity. The launcher stays running next to each
  instance and gives its windows the instance's own identity and icon, so each instance has its own taskbar button
  and can be pinned. It exits with the instance.
- **Running, quitting, deleting.** An instance is running while Claude holds the `lockfile` in its data folder. Quit
  uses the Windows Restart Manager on that instance's processes only. Delete refuses a running instance and only
  uses the Recycle Bin.
- **Nothing else changes.** Instances write nothing to the registry, Doppel never touches Claude's own folders, and it
  never changes the handler of `claude://` links.

What was checked on Windows, and how, is recorded in [docs/spikes/m7-windows.md](docs/spikes/m7-windows.md).

## Known limitations

### Both systems

- **Claude Code and Cowork share `~/.claude` by default.** Only the login is isolated unless you set a separate
  folder per instance.
- **Claude in Chrome** registers one native messaging host, and it points at the last Claude app that was opened. On
  macOS, `doppel doctor` shows which instance it points to. With several instances on Windows this is not verified.
- **Instances are limited to 10.** The limit is adjustable from 1 to 10.

### macOS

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
- **A Keychain prompt may appear** ("Claude Safe Storage" is shared). Choose **Always Allow**.
- **Copies do not update by themselves.** After Claude updates, rebuild your instances (the update dialog or
  **Update all outdated**).
- **The `claude://` sign-in** goes to one app at a time (see [Sign in](#sign-in-to-an-instance)).
- The real trust prompt of the local certificate (the step that asks for your password)
  has been exercised on temporary keychains but not yet on many machines. Please report what you see.

### Windows

- **An update of Claude may close the open instances.** Doppel does not reopen them.
- **Continue with Google does not sign in an instance.** The browser returns it to your main Claude. Use the code by
  e-mail (see [Sign in](#sign-in-to-an-instance)).
- **Commands that change something refuse to run in a terminal inside Claude**, because Windows redirects its AppData.
- **The installer is not signed yet**, so SmartScreen may ask you to confirm it.
- **Not verified:** Cowork in an instance (it may not run in several at the same time), Claude in Chrome with several
  instances, and physical x64 PCs (developed on ARM64; x64 is covered by the CI).

## Troubleshooting

### macOS

| Symptom                                               | What to do                                                                                                                                                                                  |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Privacy permissions are asked for again after a rebuild | The instance was signed ad-hoc or with a different identity. Check Settings > Signing or `doppel signing status`. Use Doppel Local Signing, then rebuild and grant the permission once more. |
| The icon did not change                               | Rebuild the instance. If the Dock still shows the old one, remove the Dock item and open the instance again (macOS caches icons). Doppel removes `CFBundleIconName` for you; do not add it back. |
| The Dock shows two icons for an instance after a rebuild | Fixed in the next release (Doppel sent the old copy to the Trash and the pinned icon followed it). Remove the pinned icon from the Dock, then right-click the running one and choose **Options > Keep in Dock**. |
| "Unable to find helper app"                           | The `CFBundleName` of a copy was changed (by hand or by another tool). Rebuild the instance with Doppel.                                                                                     |
| The sign-in went to the wrong app                     | `claude://` links go to whichever Claude is open. Quit every Claude app and use **Sign in** (or `doppel login <instance>`), which closes the others for you.                                |
| An instance will not open after Claude updated        | Run `doppel doctor`. Then `doppel rebuild <instance>` (or **Update** in the app).                                                                                                           |
| "Doppel Local Signing" is untrusted or missing        | Settings > Signing > **Set up signing**, or `doppel signing setup`. macOS asks for your password once.                                                                                      |
| The certificate is expiring                           | `doppel signing setup --renew`. A new certificate has a new identity, so macOS asks again for the privacy permissions of your instances.                                                   |
| macOS says the Doppel app is from an unidentified developer | The release is not notarized yet. Use the one-line installer, or go to **System Settings > Privacy & Security > Open Anyway**, or run `xattr -dr com.apple.quarantine "/Applications/Doppel for Claude.app"`. |
| `doppel: command not found`                           | Install the command from Settings > Terminal command and add `~/.local/bin` to your `PATH` (see [The `doppel` command](#the-doppel-command-in-the-terminal)).                              |
| `Claude Desktop is not installed` (exit code 3)       | Install it from [claude.ai/download](https://claude.ai/download), or set its location: `doppel settings set base-app-path /path/to/Claude.app`.                                            |
| A Keychain prompt appears                             | Choose **Always Allow** so it is not repeated.                                                                                                                                              |

### Windows

| Symptom                                               | What to do                                                                                                                                       |
| ----------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| SmartScreen blocks the installer                      | The installer is not signed yet. Choose **More info > Run anyway**, or use the one-line installer, which checks the checksum.                  |
| The sign-in went to your main Claude                  | Check which account your main Claude is in. Then sign in to the instance with the code by e-mail, not with Google (see [Sign in](#sign-in-to-an-instance)). |
| A `doppel` command refuses to run                     | You are in a terminal inside Claude. Open PowerShell or Windows Terminal yourself and run it there.                                              |
| The shortcut is missing or does not open the instance | **Repair** the instance (or `doppel rebuild <instance>`).                                                                                       |
| The instances closed after Claude updated             | Open them again; their data is kept.                                                                                                             |
| `doppel` is not recognized                            | Settings > Terminal command > **Add to PATH**, then open a new terminal.                                                                         |
| `Claude Desktop is not installed` (exit code 3)       | Install it from [claude.ai/download](https://claude.ai/download) or the Microsoft Store.                                                        |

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
