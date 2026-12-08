# Architecture

Doppel for Claude is a Cargo workspace plus a Svelte frontend. Everything that is specific to an operating system
sits behind one trait, so the core, the command line tool and the interface are shared. macOS and Windows
are implemented. See [PORTING.md](PORTING.md) for the others and [signing.md](signing.md) for the certificate.

## Layout

```text
claude-doppel/
├── Cargo.toml                  workspace (one version for every crate)
├── crates/
│   ├── doppel-core/            model, store, versions, the Platform trait. No operating-system code.
│   ├── doppel-icons/           renders instance icons (recolored star, custom image, badge) and .icns/.png
│   ├── doppel-platform/        backends: macos/, windows/ and linux/ (a stub)
│   ├── doppel-launcher/        the tiny binary that becomes the main executable of every instance
│   └── doppel-cli/             the `doppel` tool and the operations layer that the app also calls
├── app/
│   ├── src-tauri/              Tauri 2 backend: commands that call doppel-cli's operations, events, CLI install
│   ├── src/                    Svelte 5 + TypeScript UI (with an in-memory mock backend for tests and UI work)
│   └── scripts/                sidecar build and Tauri wrapper
├── assets/                     the Doppel app icon (an original design) and its README
├── scripts/                    repository checks (versions, links) and spike scripts
└── docs/
```

| Crate              | Responsibility                                                                                          |
| ------------------ | ------------------------------------------------------------------------------------------------------- |
| `doppel-core`      | `Instance`, `Settings`, `IconSpec`, the JSON `Store` with a file lock, version comparison, slugs and bundle ids, the `Platform` trait and its `BuildStep`s |
| `doppel-icons`     | Pure image code: recolors the base app's icon, crops a user image into a squircle, draws the badge, writes `.icns` |
| `doppel-platform`  | `MacPlatform`: discovery, clone copy, plist editing, signing, verification, atomic swap, Launch Services, processes, the local certificate. `WindowsPlatform`: package discovery, shortcuts, launch, processes, Recycle Bin, taskbar identity |
| `doppel-launcher`  | Runs when an instance is opened: update check, dialog, `exec` of the real binary                         |
| `doppel-cli`       | `clap` definition, the operations (`list`, `create`, ..., `doctor`), rendering, `--json`, exit codes     |
| `app/src-tauri`    | Tauri commands (async wrappers with a build lock), progress events, a watcher for Claude being installed, the "install `doppel` command" link, updates of the app itself |

The app and the CLI call the **same operations** (`doppel_cli::ops`), so they cannot drift apart. The frontend
only knows the commands and events of the Tauri backend (`app/src/lib/api.ts`); outside Tauri, `api.ts` falls back
to `mock.ts`.

## The `Platform` trait

`doppel-core::Platform` is the contract of a backend. See [PORTING.md](PORTING.md) for what each method must do.

```text
strategy()               BundleCopy (macOS) or Shortcut (Windows, Linux)
discover_base()          where the official app is, and its version
base_version()           the version of the official app
build(instance, ...)     create or rebuild, reporting each BuildStep
delete(instance, keep)   remove the app and, unless kept, the data
is_running / quit / launch
signing_identities()     usable code-signing identities
local_signing_status() / setup_local_signing()   the "Doppel Local Signing" certificate (macOS)
```

## Launcher flow

Every instance has `Contents/MacOS/Claude` (the launcher) and `Contents/MacOS/Claude-bin` (the real Electron
executable). The launcher is compiled Rust, not a script, so the bundle signature stays clean and it starts in
milliseconds.

```mermaid
flowchart TD
    A[User opens the instance] --> B[Launcher reads DoppelInstanceId from its own Info.plist]
    B --> C[Load the store and the instance configuration]
    C --> D{data dir known?}
    D -- no --> X[Show an error and exit: never start Claude-bin without a data dir]
    D -- yes --> E{already running?}
    E -- yes --> L
    E -- no --> F{update check on, and the installed Claude newer than built_from_version, and not skipped?}
    F -- no --> L
    F -- yes --> G[Native dialog: Update / Not now / Skip this version]
    G -- Not now --> L
    G -- Skip --> S[Remember skipped_version in the store] --> L
    G -- Update --> U[Start detached: doppel rebuild ID --launch, then exit]
    L[exec Claude-bin --user-data-dir=DATA_DIR with the original arguments] --> M[Claude runs as the instance]
    U --> R[doppel waits for the instance to quit, rebuilds it and opens it again]
```

Rules the launcher keeps: a missing store, base app or CLI never blocks the instance (it just opens); the
configuration lives in the store, outside the bundle, so changing a toggle does not break the signature; if the
instance has a `claude_config_dir`, the launcher exports it as `CLAUDE_CONFIG_DIR`. Test hooks: `DOPPEL_DRY_RUN=1`
prints the decision and the command instead of running it, `DOPPEL_DIALOG_ANSWER=update|later|skip` answers the
dialog.

## Build pipeline (macOS)

`MacPlatform::build` runs these steps in order and reports each one as a `BuildStep` (the GUI progress bar).
Any failure aborts and keeps the previous version of the instance.

1. **Validate.** The base app exists, the instance is closed (or quit on request), the instance limit is respected,
   the signing identity can be used (so a missing certificate fails before anything is copied).
2. **Copy.** `cp -c` (APFS `clonefile`) of the official app to a hidden temporary bundle next to the destination.
3. **Wrap.** `Contents/MacOS/Claude` becomes `Claude-bin`; the launcher is installed as `Claude`.
4. **Plist.** `CFBundleIdentifier` and `CFBundleDisplayName` are set, `DoppelInstanceId` is added and
   `CFBundleIconName` is removed. `CFBundleName` is **never** changed (Electron finds its helpers with it).
5. **Icon.** The icon is rendered from the `IconSpec` and written as `.icns`.
6. **Sign.** Quarantine attributes are cleared, then the recipe below.
7. **Verify.** `codesign --verify --deep --strict`, `Claude-bin` must satisfy the bundle's designated requirement
   (`codesign -v -R=<DR>`), and an optional smoke test starts each binary as a bare subprocess to make sure macOS
   does not kill it.
8. **Swap.** The new app takes the old one's place in one step (`renamex_np` with `RENAME_SWAP`), and the old app goes
   to the Trash as an APFS clone, after which the old folder itself is removed. A pinned Dock item follows its app by
   file identity: trashing the old folder itself made the Dock point at the copy in the Trash and show the rebuilt
   app as a second icon.
9. **Register.** `lsregister` and a Dock refresh (only for `/Applications` and `~/Applications`).
10. **Done.** `built_from_version` is saved in the store.

## Signing and TCC

macOS saves every privacy permission (TCC) together with the *code requirement* of the app that was granted. The
requirement of a certificate-signed app is `identifier "<bundle id>" and certificate leaf = H"<hash>"`, which does
not change across rebuilds. An ad-hoc signature has a `cdhash` requirement that changes with every build, so
permissions would be lost each time. So:

- the bundle and the process that really runs (`Claude-bin`) are signed with the **same stable identity**, and
  `Claude-bin` gets the bundle identifier as its signing identifier;
- the bundle id and the data folder never change after creation;
- the sequence is: sign the whole bundle (`--deep`, no entitlements); re-sign each Electron helper with its own
  entitlements; sign `Claude-bin` with `-i <bundle id>` and the main entitlements; sign the bundle again (no
  `--deep`); verify;
- **entitlements** are read from the installed Claude at build time and filtered to `com.apple.security.*` keys minus
  the ones bound to Anthropic's team, which make macOS kill a re-signed app because there is no matching
  provisioning profile. That keeps `com.apple.security.virtualization`, which Cowork needs. The hardened runtime
  stays off. Evidence: [spikes/cowork.md](spikes/cowork.md);
- the default identity is the self-signed **Doppel Local Signing** certificate made on the user's Mac, described in
  [signing.md](signing.md). An Apple Development identity or, as a last resort, an ad-hoc signature can be chosen.

## Store schema

The store is one JSON file, `instances.json`, in `~/Library/Application Support/Doppel/` (or `$DOPPEL_HOME`). Writes
are atomic (temporary file and rename) and read-modify-write operations hold a file lock; reads take no lock. Files
carry a `schema_version`, and older files are migrated in memory when read (current version: `1`).

```json
{
  "schema_version": 1,
  "settings": {
    "base_app_path": null,
    "signing": { "kind": "doppel_local" },
    "max_instances": 10,
    "default_update_check": true,
    "check_app_updates": true
  },
  "instances": [
    {
      "id": "00000000-0000-4000-8000-000000000000",
      "slug": "work",
      "name": "Work",
      "bundle_id": "com.anthropic.claudefordesktop.doppel.work",
      "app_path": "/Applications/Work.app",
      "data_dir": "<home>/Library/Application Support/Claude-work",
      "icon": { "type": "preset", "bg": "#1D4ED8", "star": "#FFFFFF", "badge": "W" },
      "update_check": true,
      "skipped_version": null,
      "built_from_version": "1.0.0",
      "claude_config_dir": null,
      "created_at": "2026-01-01T00:00:00Z"
    }
  ]
}
```

(The values are illustrative; paths are stored as absolute paths. `skipped_version`, `built_from_version` and
`claude_config_dir` are left out when empty, and `signing` is `{ "kind": "identity", "identity": "<name-or-sha1>" }`
or `{ "kind": "ad_hoc" }` for the other choices.)

`id`, `slug`, `bundle_id`, `data_dir` and `created_at` never change; renaming changes `name` and the app's file name.
Names are validated (no `/`, `:` or `\`, no leading dot, at most 40 characters, not just "Claude").

Deleting an instance while keeping its data folder adds a **kept profile** to an optional `kept_profiles` list (left
out when empty, so older files are unchanged): `id`, `name`, `slug`, `bundle_id`, `data_dir`, `icon`,
`claude_config_dir`, `update_check` and `deleted_at`. `doppel restore` (or "Restore a deleted instance" in the app)
registers the instance again with the same slug, bundle id and data folder, builds it and removes the record;
`doppel forget` only removes the record. New instances never take the slug of a kept profile, and a folder that no
record names is never adopted. A change of `claude_config_dir` rebuilds the app, because the launcher keeps the folder
in the app's `Info.plist` as a fallback for when the store cannot be read.

## The app (Tauri 2)

- `commands.rs` holds async commands that run blocking work on a worker thread. Operations that build or delete take a
  **build lock**, so only one runs at a time (`busy` otherwise).
- Errors cross the boundary as `{ code, message }` with stable codes (`claude_missing`, `busy`, `invalid`,
  `signing_untrusted`, ...). Build progress is emitted as `build-progress`, `build-finished` and `build-failed`
  events. A folder watcher emits `base-app-changed` when Claude appears or disappears.
- **Sidecars.** `doppel` (the CLI) and `doppel-launcher` ship inside the app in `Contents/MacOS/`. They are declared
  in `tauri.bundle.conf.json` (merged by `app/scripts/tauri.mjs`), not in `tauri.conf.json`, so `cargo` works on a
  checkout where they were never built. The app hands its launcher to the operations layer so new instances get the
  bundled version.
- **The `doppel` command.** `cli_install.rs` creates `~/.local/bin/doppel`, a symlink to the CLI inside the app. It
  never overwrites a regular file, replaces a link to elsewhere only on request, and takes its folders as parameters
  so tests use temporary directories. The CLI resolves its own symlink to find the launcher next to the real file.
- **Updates of the app** (`updater.rs`). `check_for_update` downloads only the `SHA256SUMS.txt` of the latest release
  (`releases/latest/download/`, a plain download with no API rate limit) and reads the version from the file names
  `Doppel-for-Claude_<version>_<platform>`. What an update would install (file, checksum, location) stays in the
  backend state, so the frontend never passes a URL or a path. `install_update` takes the build lock, downloads the
  file with the system `curl` (HTTPS only, also on redirects), checks its SHA-256 and installs it, emitting
  `update-progress`: on macOS it unpacks the `.app.zip` next to the app, checks the bundle id, version and signature,
  swaps the bundles with two renames and reopens the app once this process ends; on Windows it renames the sidecars
  that open instances may be running and starts the NSIS installer with `/S /UPDATE /R`. The app then quits.
  `clean_leftovers` removes, at start, the renamed sidecars and the download folders that no update holds: each
  download keeps a lock file in its folder while it runs, so a second Doppel never removes it, and a folder without
  that file is never removed at all (the temporary folder is shared). On macOS, if neither the new app nor the old one
  can be put in place, the staging folder with the old app is kept and the error names it. Nothing installs under
  `cfg(test)` or with `DOPPEL_TEST_NO_UI`. The `check_app_updates` setting turns the check at start off. The page
  shows it at the top of Settings; on macOS, `app_menu.rs` adds **Check for Updates…** to Tauri's default menu, which
  emits `menu-check-for-updates` so the page opens Settings and checks.
- **The app itself** is signed ad-hoc by Tauri in releases for now. Developer ID signing and notarization are planned.
- On Windows the sidecars sit next to the app, the interface uses `theme-windows.css` and `strings.windows.ts`, and
  `user_path.rs` adds the install folder to the user `PATH` on request.
- The Linux build compiles in CI but cannot manage instances (`supported: false` shows a message).

## Windows

`InstanceStrategy::Shortcut`: no copy, no signing, never outdated (`BuildOutcome.built_from_version` is `None`).

- **Base.** Found by a fixed list of package families, through the package API.
- **Build.** Validate, Wrap, Icon, Swap, Register. `%LOCALAPPDATA%\Doppel\bin` holds one copy of the launcher, replaced
  by renaming because it may be running. The icon file has a hash in its name, because Explorer caches by path. The
  `.lnk` runs the launcher with `--instance <uuid>` and has the AppUserModelID `Doppel.Instance.<uuid>`; its target and
  its id prove that it is ours, and any other shortcut is never replaced or removed.
- **Start.** The app execution alias of the family (stable across updates, keeps the package identity), then the
  executable, then the activation manager (which takes no environment, so it is an error with `claude_config_dir`).
  Always with `--user-data-dir`; the variables that could redirect Claude are removed.
- **Data.** `%LOCALAPPDATA%\Claude-Data\Doppel-<slug>`, the only kind of folder that package virtualization leaves in
  place and that the Cowork service can address. `guard.rs` refuses Claude's own folders.
- **Running** means that Chromium's `lockfile` is held. **Quit** uses the Restart Manager by process, verified.
  **Delete** refuses a running instance and only uses the Recycle Bin.
- **Taskbar.** Claude sets one AppUserModelID for its process, so the launcher stays (one per instance) and sets the one
  of the instance on each window, with what a pinned button starts. It leaves with Claude.
- **Sign-in.** `LoginLink` validates a pasted `claude://` link and hands it to the instance. The link is never logged or
  stored. No protocol handler is written.
- **Context.** Operations that change something refuse to run where AppData is virtualized (a child of Claude).

## Build and release pipeline

```text
pnpm -C app install --frozen-lockfile     frontend dependencies
pnpm -C app sidecars                      cargo build --release -p doppel-cli -p doppel-launcher, copied to
                                          app/src-tauri/binaries/<name>-<target triple>
pnpm -C app tauri build --bundles app,dmg frontend build, release build of the app, bundle with the sidecars,
                                          .app and .dmg in target/release/bundle/
```

`.github/workflows/ci.yml` runs the gates on macOS, Windows and Ubuntu. `.github/workflows/release.yml` runs on every
push to `main` (and by hand); when the version has no `v<version>` tag yet, it repeats the gates on macOS, builds the
bundle, and uploads the `.dmg` and a zipped `.app` to a draft GitHub Release. The same workflow builds an NSIS installer (per user) on Windows x64 and
ARM64 runners, and one `SHA256SUMS.txt` is written for all the files before they are published. The file names and that one
checksum file are a contract: `install.sh`, `install.ps1` and the app's updater all read them. How to cut one is in [../CONTRIBUTING.md](../CONTRIBUTING.md#releasing).
