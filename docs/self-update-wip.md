# Self-update of Doppel for Claude: hand-over

Branch `feature/self-update`, from origin/main (aa9cc74). This file only exists to hand the work over between machines: **delete it before the PR is merged.**
Gates NOT run yet: the Windows VM was too slow (the first cargo build and vitest never finished). `updater.rs` has
never been compiled, and `pnpm format` may have been cut short (run `pnpm -C app format`).

## Decision (recommended, implemented)
Light updater, not the Tauri updater plugin:
- no secret / signing key needed (the Tauri plugin requires TAURI_SIGNING_PRIVATE_KEY in GitHub secrets, a
  `latest.json`, `.sig` files and `createUpdaterArtifacts`, which also breaks local/dry-run builds without the key);
- same trust model as install.sh / install.ps1 (HTTPS from GitHub + SHA256SUMS.txt of the same release);
- check = download `releases/latest/download/SHA256SUMS.txt` (no API call, no rate limit); version comes from the
  asset names `Doppel-for-Claude_<ver>_<platform>`; the release workflow already produces everything needed.

## Done (uncommitted)
- core `Settings.check_app_updates` (default true), CLI key `check-app-updates` (settings.rs, render.rs, args.rs,
  cli_integration.rs).
- `app/src-tauri/src/updater.rs`: Release::parse, check, download+sha256, install:
  - macOS: ditto into `.doppel-update.*` next to the bundle, bundle id + version + `codesign --verify`, swap by two
    renames, `/bin/sh` waits for the pid then `open`s the bundle;
  - Windows: rename+copy back `doppel-launcher.exe` / `doppel.exe` (running launchers lock them), then
    `setup.exe /S /UPDATE /R /D=<dir>` detached (verified in Tauri 2.13 NSIS template: silent kills the app via
    Restart Manager, `/R` relaunches, `/UPDATE` creates no shortcuts);
  - `self_update_allowed()` false under cfg(test) and DOPPEL_TEST_NO_UI; `clean_leftovers()` at startup.
  - curl of the system (`/usr/bin/curl`, `System32\curl.exe`, CREATE_NO_WINDOW), https-only incl. redirects.
- service.rs `check_for_update` / `install_update` + tests; commands.rs commands; events `update-progress`;
  state.rs keeps the PendingUpdate; testing.rs FakeFetch. Deps: semver, sha2, tempfile (moved from dev), plist (macOS).
- Frontend: types/api/store (startup check, toast, install), `UpdateSection.svelte` on About, sidebar badge on About
  (app.css + both themes + forced-colors), strings `update`, mock scenarios `update` and `update-manual` + controls,
  `tests/update.test.ts` (8 tests). `pnpm check` passes.

## Left
- run every gate (cargo fmt/clippy/test, pnpm lint/check/test) and fix what fails (updater.rs never compiled yet);
- release workflow: optional check that SHA256SUMS lists the three updater assets;
- README.md + README.pt-BR.md, CHANGELOG, docs (ARCHITECTURE, PLAN decisions), CLAUDE.md mock list;
- commit (Conventional Commits, noreply identity via env vars: git identity is not set in this clone).
- Follow-up idea: macOS instances keep their embedded launcher until rebuilt.
