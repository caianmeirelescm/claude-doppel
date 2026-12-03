# Porting Doppel for Claude to Windows and Linux

Only macOS is implemented. The Windows and Linux backends are stubs (`crates/doppel-platform/src/windows` and
`.../linux`). This page records what is known, so a port does not have to rediscover it. Nothing here has been
implemented or tested by this project yet; the Windows facts come from the reference project below and the Linux
part is a plan.

## What the shared code expects

Everything operating-system specific sits behind the `Platform` trait in `crates/doppel-core/src/platform.rs`. The
core, the CLI, the Tauri app and the UI are shared, and the UI hides what does not apply (for example the update
toggle when instances follow the official app automatically).

| Method                                  | What a backend must do                                                                                     |
| --------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `strategy()`                            | Return `BundleCopy` (macOS) or `Shortcut` (Windows, Linux). `Shortcut` means no copy, no signing and no rebuild on update: the UI hides the update toggle and the signing settings. |
| `discover_base()`                       | Find the official app and its version. Ignore anything that is itself a Doppel instance.                    |
| `base_version()`                        | The version of the installed official app, for the update check and for `Instance::is_outdated`.            |
| `build(instance, options, progress)`    | Create or recreate the instance and call `progress` for each `BuildStep` it performs. Fail without breaking the previous version. Steps that do not apply are skipped. |
| `delete(instance, keep_data)`           | Remove the instance's launcher and, unless `keep_data`, its data folder (to the trash where the OS has one). |
| `is_running(instance)` / `quit` / `launch` | Detect, close and start the instance.                                                                    |
| `signing_identities()`                  | The usable code-signing identities. Return an empty list where signing does not apply.                      |
| `local_signing_status()` / `setup_local_signing()` | The trait's defaults return an `Unsupported` error ("only used on macOS"); keep them unless the platform has an equivalent of the macOS local certificate. |

The `Instance` model already carries what a port needs: a stable `slug`, `name`, `bundle_id` (use it as an
identifier on every OS), `data_dir`, `icon`, `claude_config_dir`. `built_from_version` and `skipped_version` only
matter for `BundleCopy`.

## Windows

> **Being revised by the M7 spike:** Claude 18.19841 no longer matches several facts below (the `%APPDATA%` rule, one
> Cowork VM per machine, the `AppUserModelID` of the shortcut, `claude://`). See
> [the Windows spike](spikes/m7-windows.md), which takes precedence.

Strategy: `Shortcut`. A shortcut (`.lnk`) starts the **installed** Claude with another data folder, so there is no
copy to keep up to date. The approach was proven by
[vodongha/claude-desktop-clone](https://github.com/vodongha/claude-desktop-clone) (MIT, PowerShell only, no GUI).
What it found, and what it means for a Doppel backend:

- **MSIX path resolution.** Claude is installed as an MSIX package under `C:\Program Files\WindowsApps\Claude_<version>...\app\Claude.exe`.
  The path changes with every version, so a shortcut to a fixed path breaks on update. The launcher must resolve
  the executable at launch time (`Get-AppxPackage`, or the `PackageManager` WinRT API from Rust). That also makes
  updates automatic: instances always start the current version.
- **Data folder under `%APPDATA%`.** The data folder **must** be `%APPDATA%\<name>`. The service that runs the
  Cowork VM looks for `vm_bundles` there and ignores `--user-data-dir`. Do not put it anywhere else, and do not
  reuse the macOS `Claude-<slug>` naming blindly.
- **One Cowork VM per machine.** Only one Cowork VM runs at a time on the computer, even with several chat windows
  open. The UI should say so.
- **Stable icon path.** The `.ico` that ships inside `WindowsApps` disappears when the app updates. Copy the icon
  to a stable folder (for example under the Doppel data folder) and point the shortcut at that copy. Generate the
  `.ico` with the `ico` crate (the macOS backend already renders the image in `doppel-icons`).
- **`.lnk` and `AppUserModelID`.** Create the shortcut with its own icon and give each instance a distinct
  `AppUserModelID`, so the taskbar groups windows per instance and does not merge them with the official app.
- **Launcher.** A small `doppel-launcher` compiled for Windows can replace the `.vbs` trick used by the PowerShell
  project: the shortcut runs the launcher, which resolves the MSIX path and starts `Claude.exe` with
  `--user-data-dir`.
- No copying and no signing, so `signing_identities()` is empty and there is no rebuild. The toggle for update checks
  is hidden.

Open questions for a spike: whether `--user-data-dir` alone is enough for everything except the Cowork VM, how the
`claude://` callback is routed with several instances (same problem as on macOS), and where Claude in Chrome
registers its native messaging host on Windows.

## Linux

Anthropic now ships an official **Claude Desktop for Linux (beta)**: see
[Claude Desktop on Linux](https://code.claude.com/docs/en/desktop-linux). What that page states (checked 2026-12-02):

- Debian-based distributions only: Ubuntu 22.04+ or Debian 12+, `amd64` or `arm64`, `libc6 >= 2.34`. Fedora/RHEL,
  Arch and others are not supported (the page points them to the CLI).
- A single `.deb` package, `claude-desktop`, installed from Anthropic's apt repository (the package adds the repository
  itself unless `/etc/default/claude-desktop` sets `CLAUDE_DESKTOP_ADD_REPO="false"`). It starts with
  `claude-desktop` or the "Claude" launcher entry.
- **The app does not update itself:** updates come from apt. A `Shortcut` instance that starts the installed binary is
  therefore always current, with no rebuild and no update check.
- Sign-in is stored in the desktop keyring (GNOME Keyring or KDE Wallet); without an unlocked keyring the sign-in is
  not saved.
- Chat, Cowork and Claude Code are included. Cowork runs a QEMU/KVM VM and needs hardware virtualization, the `kvm`
  group, `vhost_vsock` and the recommended QEMU/OVMF/virtiofsd packages. Computer use and dictation are not in the
  beta.

What the page does **not** say, and the spike must confirm on a real install:

- that the app is Electron and honours `--user-data-dir` (the root-sandbox error it lists suggests Chromium);
- where the user data lives (probably `~/.config/Claude`) and whether the Cowork VM image follows `--user-data-dir`
  (it does on macOS, it does not on Windows);
- the installed executable path, the `.desktop` file name and the window class (`WM_CLASS`), so each instance can get
  its own `StartupWMClass`;
- whether several instances share the keyring entry the way they share "Claude Safe Storage" on macOS;
- whether linking the computer to a session works in a second profile. There is no code-signing team restriction on
  Linux, so the macOS limitation (no hardware key for re-signed copies) may not apply.

Planned design:

- Strategy: `Shortcut`. Each instance is a `.desktop` file in `~/.local/share/applications/` whose `Exec` line starts
  `claude-desktop --user-data-dir=<data folder>`, with a distinct `StartupWMClass` (if the window class can be set
  per instance, for example with Chromium's `--class`) and a PNG icon in `~/.local/share/icons/`, rendered by
  `doppel-icons`.
- Discover the base by the `claude-desktop` package (`dpkg -L claude-desktop` / `PATH`), and let the user point to
  another install with the `base_app_path` setting.
- The welcome screen links to the Linux install page instead of `claude.ai/download`, and lists the Cowork
  requirements when the app reports them missing.
- No signing, no rebuild on update (apt updates the shared binary).
- Community builds for other distributions can stay a best-effort fallback through `base_app_path`.

## Tests on Windows today

The Windows CI job compiles the whole workspace (clippy) but runs only the OS-neutral test suites (`doppel-core`,
`doppel-icons`, `doppel-platform`, `doppel-app`). The `doppel-cli` and `doppel-launcher` tests exercise the macOS
backend with Unix paths and app bundles. When the Windows backend lands, make those suites platform-aware (temp-dir
paths, `cfg`-gated macOS cases) and run `cargo test --workspace` on Windows too.

## How to add a backend

1. Implement `Platform` in `crates/doppel-platform/src/<os>/` and return it from `crates/doppel-cli/src/backend.rs`,
   which today has a `cfg(target_os = "macos")` branch and a fallback for everything else.
2. Keep everything operating-system specific in that module. Add `cfg` gates, not runtime checks.
3. Make the app report `supported: true` for the platform (`app/src-tauri/src/service.rs` and `state.rs`) and hide
   the settings that do not apply, using `InstanceStrategy`.
4. Port the launcher (`crates/doppel-launcher`), which already has the cross-platform parts (store lookup, dry-run
   test hooks).
5. Add tests that build instances only in temporary folders, as the macOS integration tests do, and keep
   `cargo test --workspace` passing on all three CI systems.
6. Update the README (requirements, install, known limitations) and the CHANGELOG.
