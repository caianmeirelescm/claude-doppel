# Hand-over: official Claude app as a read-only card

Work in progress on `feature/official-app-card` (from `origin/main` at `aa9cc74`). **Delete this file before opening
the PR** (it lives in its own commit, so `git revert` or dropping that commit is enough).

## Goal

Show the installed official Claude Desktop app as the first card of the instance grid, on macOS and Windows: name,
icon, version, running state, an "Official app" tag, and **Open** as its only action. No edit, rebuild/repair, delete,
sign-in or icon change; it does not count toward the instance limit. The welcome screen still shows when Claude is
missing.

## What is done

Backend (Rust):

- `Platform::launch_official(&BaseApp)` in `crates/doppel-core/src/platform.rs`. The default is `Unsupported`: it never
  falls back to an instance launch.
  - macOS (`crates/doppel-platform/src/macos/mod.rs`): `open -a <Claude.app>` with no `--args` and no `--env`.
  - Windows (`crates/doppel-platform/src/windows/launch.rs`, `launch::official`): the package's app execution alias
    with no arguments, then `IApplicationActivationManager` with empty arguments. **Never** `Claude.exe` directly:
    outside its package it would lose the package identity (redirected folders, its own profile). `Start::official()`
    has no args and no `CLAUDE_CONFIG_DIR`; `DOPPEL_*`, `CLAUDE_USER_DATA_DIR` etc. are removed as for instances.
  - With `DOPPEL_TEST_ROOT` the Windows backend only tries the fake package's `Claude.exe` under the test folder.
- `Context::launch_official` in `crates/doppel-cli/src/context.rs` (prints in dry-run mode).
- `doppel list` is **unchanged** (decision): the official app is not an instance, `--json` stays stable, and its version
  is already in the `BASE` column. Documented in both READMEs.
- `ops::list::list_against(ctx, base_version)` so the app looks for Claude once per refresh (`mdfind` on macOS).
- Tauri (`app/src-tauri`):
  - `InstanceList.official: Option<OfficialApp>` (`name`, `path`, `version`, `running`) in `types.rs`; filled by
    `service::list_instances` with `Platform::is_official_running`.
  - New commands `open_official_app` (`service::open_official`) and `official_icon` (`service::official_icon`, the
    installed icon unchanged as a 256 px PNG, through the existing `BaseIconCache`). Registered in `lib.rs`.
  - Fake backend (`testing.rs`) records `launch official <path>`.
- Rust tests added: core default refuses; Windows `Start::official` has no arguments; Windows test backend only touches
  the fake package; service: listed apart and not counted, running state is its own, no official app without Claude,
  open goes to the backend only, icon is the installed one unchanged.

Frontend (`app/src`):

- `components/OfficialCard.svelte`: opaque card, outlined "Official app" tag (`--text-2` text, `--text-3` rim) so it
  never reads as a status chip, "Running" chip, one note, one **Open** button (tooltip changes when running).
- `InstanceGrid.svelte`: the card comes first; with no instances it shows above the empty state.
- `lib/store.svelte.ts`: `official`, `officialIcon`, `ensureOfficialIcon()` (once per path + version),
  `openOfficial()`. `lib/api.ts`: `openOfficialApp`, `officialIcon`. `lib/types.ts`: `OfficialApp`.
- `lib/strings.ts`: `official` section (same words on both systems).
- `lib/mock.ts`: `official` in `list_instances`, `open_official_app`, `official_icon`, `setOfficialRunning()`, new
  scenario `?mock=official-running` (also added to `CLAUDE.md`).
- `tests/official.test.ts`: 10 tests (first and read-only, icon, open sends only `open_official_app` with no args,
  running state, external change, limit, empty state, welcome screen when missing, uninstall, Windows).

Docs: `README.md` and `README.pt-BR.md` ("The official Claude app" section, feature bullet, `doppel list` row),
`CHANGELOG.md` (Unreleased > Added), `docs/DESIGN.md` (accessibility bullet).

## Verification so far (on the Windows 11 ARM64 VM)

- `cargo fmt --all -- --check`: ok. `cargo clippy --workspace --all-targets -- -D warnings`: ok (before the last small
  refactor to `list_against`, which was only formatted, not re-linted).
- `pnpm -C app lint` and `pnpm -C app check`: ok on the final code.
- `pnpm -C app test`: 113/113 passed on the first run. The last run (after only a CSS token change) had 12 timeouts
  and two workers that never started, because the VM was freezing; it needs a clean re-run.
- `cargo test --workspace`: **not finished** (the VM kept compiling).
- Contrast, measured in the browser with the mock (text over the real card colour), worst values:
  Liquid Glass light: text 7.74, Running 6.63, tag rim 5.37; dark: 8.2 / 7.01 / 5.39.
  Fluent light: 6.58 / 8.57 / 5.74; dark: 8.23 / 8.94 / 5.39.
- Forced colors (Windows contrast themes) and Increase Contrast: checked in the CSS only (the tag keeps its outline;
  the "Running" chip gets a `CanvasText` border), not rendered.

## What is left

1. Run every gate of `CLAUDE.md` on a machine that does not freeze, including `cargo test --workspace` (and on macOS
   `cargo clippy` compiles the macOS backend, which the Windows VM never did).
2. Optional: render forced-colors / Increase Contrast, and refresh `docs/images` with `scripts/screenshots.mjs` if the
   instances screenshot should show the new card.
3. Never open the real official Claude in tests or smoke tests (no UI in tests; mock backend only). Trying **Open** in a
   real build is a user step.
4. Delete this file, then ask the user before opening the PR.
