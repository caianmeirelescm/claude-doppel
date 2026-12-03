# Porting Doppel for Claude

macOS and Windows are implemented; the Linux backend is a stub (`crates/doppel-platform/src/linux`). This page records
what a backend must do and what is known, so a port does not have to rediscover it. The Linux part is a plan.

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

Implemented, with the `Shortcut` strategy: see [ARCHITECTURE.md](ARCHITECTURE.md#windows). What was measured and
decided, and what is still unverified, is in [the Windows spike](spikes/m7-windows.md). The idea was first proven by
[vodongha/claude-desktop-clone](https://github.com/vodongha/claude-desktop-clone) (MIT, PowerShell).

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
  (it does on macOS);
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

## How to add a backend

1. Implement `Platform` in `crates/doppel-platform/src/<os>/` and return it from `crates/doppel-cli/src/backend.rs`,
   which has a branch for macOS, one for Windows and a fallback.
2. Keep everything operating-system specific in that module. Add `cfg` gates, not runtime checks.
3. Make the app report `supported: true` for the platform (`app/src-tauri/src/service.rs` and `state.rs`) and hide
   the settings that do not apply, using `InstanceStrategy`.
4. Port the launcher (`crates/doppel-launcher`), which already has the cross-platform parts (store lookup, dry-run
   test hooks).
5. Add tests that build instances only in temporary folders, as the macOS integration tests do, and keep
   `cargo test --workspace` passing on all three CI systems.
6. Update the README (requirements, install, known limitations) and the CHANGELOG.
