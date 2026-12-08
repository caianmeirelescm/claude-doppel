# Contributing to Doppel for Claude

Thanks for helping. This project is small and the rules are short. The architecture is described in
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md); the original plan (in Portuguese) is in [docs/PLAN.md](docs/PLAN.md).

By taking part you agree to be respectful and constructive. Doppel for Claude is an unofficial tool: contributions
must not add code that redistributes Anthropic's software or assets, or that weakens Claude's own security.

## Development setup

You need macOS 13 or later, or Windows 11 with the Visual Studio C++ build tools, to build and run the whole app. The
checks also run on Linux (CI does that).

1. Install [rustup](https://rustup.rs) (`rustup` from Homebrew works). `rust-toolchain.toml` selects stable with
   `clippy` and `rustfmt`. If `cargo` is not on your `PATH` with the Homebrew rustup:
   `export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"`.
2. Install Node.js (LTS) and [pnpm](https://pnpm.io). The pnpm version is pinned in `app/package.json`.
3. Install the frontend dependencies:

   ```bash
   pnpm -C app install --frozen-lockfile
   ```

   Do this in every fresh checkout or worktree before the checks.

Useful commands:

```bash
pnpm -C app dev                       # the UI in a browser at http://localhost:1420 with the mock backend
pnpm -C app tauri dev                 # the real app (no sidecars: it looks for the launcher in the default places)
pnpm -C app sidecars                  # release build of `doppel` and `doppel-launcher`, copied to app/src-tauri/binaries/
pnpm -C app tauri build --bundles app,dmg    # on Windows: --bundles nsis
cargo run -p doppel-cli -- --help     # the CLI without bundling it
```

`app/src-tauri/tauri.conf.json` does not list the sidecars (`cargo` would then require them to exist at compile
time, and the checks run on a clean checkout). `app/src-tauri/tauri.bundle.conf.json` does, and
`pnpm -C app tauri build` merges it; it also ad-hoc signs the app (`signingIdentity: "-"`, no hardened runtime, because
the app sends Apple Events through `osascript` and a hardened runtime would need an entitlement for that).
If the `.dmg` step fails with a Finder "AppleEvent timed out" error, run `CI=true pnpm -C app tauri build ...`: the
bundler then skips the Finder window layout. Running `tauri build` without `pnpm -C app sidecars` first stops with a clear
message. `app/dist` is embedded at compile time; the folder is kept in git with a `.gitkeep`.

## Checks that must pass

Run all of these before every commit and pull request. CI runs the same on macOS, Windows and Ubuntu.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
pnpm -C app lint
pnpm -C app check
pnpm -C app test
node scripts/check-versions.mjs     # the three versions must match (also run by `pnpm -C app test`)
node scripts/check-links.mjs        # relative links in the Markdown files must resolve
node --test scripts/release.test.mjs  # the release helper scripts (tag needed, notes, prerelease/latest flags)
bash scripts/test-release.sh        # release-plan.sh and release-publish.sh against a stubbed `gh`
bash scripts/test-install.sh        # install.sh against fake releases, in temp folders (macOS only)
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\test-install.ps1   # install.ps1 (Windows only)
```

Tests never put a real notification or dialog on your screen: `doppel-cli` skips notifications under `cfg!(test)`,
the tests of `doppel-app` open their contexts with `Context::quiet()`, and every test that starts the `doppel`
binary or a launcher sets `DOPPEL_TEST_NO_UI=1` on it (CI sets it for the whole job as well). Nothing sets it for
`cargo run`, so a development run behaves like the real thing.

The frontend tests (Vitest and Testing Library on jsdom) run against the in-memory backend `app/src/lib/mock.ts`.
That backend is used only outside Tauri.

### Mock mode for UI work

Run `pnpm -C app dev` and open the page in a browser. Without Tauri the UI talks to the mock backend, so you can work
on screens without Claude installed and without touching your Mac. The URL query `?mock=<scenario>` picks a state:
`claude-missing`, `empty`, `limit`, `no-signing`, `untrusted`, `expiring`, `update` or `update-manual`; `?platform=windows` shows the Windows interface. In the console, `__doppelMock` lets you
simulate installing or removing Claude.

The README screenshots in `docs/images/` come from this mock UI. `scripts/screenshots.mjs` regenerates them with a
headless Chrome (it needs `puppeteer-core`, which is not a dependency of the repository; the script header says how
to run it). Keep each PNG under 300 KB and use only the mock data.

### Integration tests (`--ignored`)

Some tests build real instances from the official app. They are skipped by default.

```bash
cargo test --workspace -- --ignored
cargo test -p doppel-platform --test local_signing -- --ignored --test-threads=1
```

Requirements: macOS, the **official Claude.app** installed, and a code-signing identity available to the test (the
local-signing tests create a throwaway identity in a temporary keychain; others use your signing setup). They build
instances **only in temporary directories**.

### Safety rules for tests and code

These protect your own machine. They are not optional.

- Never write to `/Applications` or to `~/Library/Application Support/Claude*` from a test or a development build.
  Use temporary folders (`--apps-dir`, `--data-root`, `DOPPEL_HOME`, or the `tempfile` crate).
- Never run binaries from `/Applications` in tests. Integration tests copy the official app into a temporary
  folder first.
- On Windows, a test never touches `%APPDATA%\Claude*`, `%LOCALAPPDATA%\Claude-Data`, the Start menu, the registry or
  the installed Claude: use `WindowsConfig::for_tests`, or `DOPPEL_TEST_ROOT` for a child process. Nothing ever writes
  `WindowsApps`, `UserChoice`, the `claude` protocol or the native messaging hosts.
- Never write to the real `~/.local/bin` from a test. The code that installs the `doppel` link takes the target
  folder as a parameter.
- Never read, print or copy Keychain items, certificates or keys. Tests that need signing use a temporary keychain
  and delete it.
- Keep personal data out of the repository: no certificate names, e-mail addresses, team ids, absolute paths that contain your user name
  or account data in code, docs, tests or screenshots. Use placeholders like `~/` and `<identity>`.
- Do not change `CFBundleName` of a copy (it breaks Electron's helper lookup).

## Code and commit style

- Code, comments, docs and commit messages are in **English**. `docs/PLAN.md` stays in Portuguese.
- Commits follow [Conventional Commits](https://www.conventionalcommits.org): `feat(core): ...`,
  `fix(launcher): ...`, `docs: ...`, `chore(ci): ...`.
- Rust: `cargo fmt`, no clippy warnings (`-D warnings`), documented public items. Frontend: `pnpm -C app format`
  fixes Prettier issues; every user-facing string lives in `app/src/lib/strings.ts`
  (and `strings.windows.ts`).
- Add tests with the change. A bug fix comes with a test that fails without it.
- Update [CHANGELOG.md](CHANGELOG.md) under "Unreleased" for anything a user would notice.
- When you change `README.md`, update `README.pt-BR.md` (the Brazilian Portuguese version) in the same PR.

## Pull requests

1. Fork, create a branch (for example `feature/<short-name>`), make focused commits.
2. Make sure the checks above pass.
3. Open a pull request and fill in the template. Say how you tested it, and on which system.

## Releasing

Only a maintainer does this, and merging the release pull request publishes the release, so it needs the
maintainer's explicit OK.

`main` is protected by a repository ruleset: changes reach it only through a pull request whose three `Gates` checks
(macOS, Windows and Ubuntu) pass, and force pushes and deletion are blocked. Release tags (`v*`) cannot be moved or
deleted once they exist.

1. Bump the version in the three places and keep them equal. `node scripts/check-versions.mjs` fails otherwise:
   - `version` under `[workspace.package]` in `Cargo.toml` (then `cargo check` updates `Cargo.lock`);
   - `version` in `app/package.json`;
   - `version` in `app/src-tauri/tauri.conf.json`.
2. In `CHANGELOG.md`, rename "Unreleased" to `[X.Y.Z] — YYYY-MM-DD` and start a new empty "Unreleased" above it. The
   section of the new version becomes the release notes (without one, GitHub's generated notes are used).
3. Run all the checks, commit (`chore(release): vX.Y.Z`) and merge to `main` through a pull request.
4. That is all. The **Release** workflow (`.github/workflows/release.yml`) runs on every push to `main`. When the
   version in the three files has no `vX.Y.Z` tag yet, it checks the version, runs the checks, builds the sidecars
   and the app on a macOS runner, collects `Doppel-for-Claude_<version>_aarch64.dmg`,
   `Doppel-for-Claude_<version>_aarch64.app.zip`, does the same on Windows runners for
   `Doppel-for-Claude_<version>_x64-setup.exe` and `..._arm64-setup.exe`, tests `install.sh` and `install.ps1` against
   those files, writes one `SHA256SUMS.txt`, and publishes the GitHub Release (the tag `vX.Y.Z` is created on the merge commit). A version that already has a tag
   is skipped, so ordinary merges release nothing.
5. Check the published release: update the previous version from inside the app (Settings > Doppel for Claude, or
   **Check for Updates…** in the macOS menu bar), then `install.sh`, `install.ps1` (which install the latest release)
   and the `.dmg`, on a clean user account if you can.

You can also start the workflow by hand from the Actions tab (`workflow_dispatch`): on `main` it behaves like a push;
on another branch it only builds and uploads the files as a workflow artifact (a dry run). A `vX.Y.Z` tag pushed by
hand still works (it must match the version, and a release that is already published is left alone).
If a run fails after the draft release was created, fix the cause and re-run it: it reuses the draft and publishes
only when every file is attached. Publishing is a separate job that looks the exact tag up again before every change
and does nothing when the release is already published, so re-running an old run can never overwrite a release.
Publishing is serialized per version, and dry runs are not serialized at all.
A version with a suffix (`0.2.0-rc.1`) is published as a prerelease and never as "latest" (the installer, which asks
for `/releases/latest`, never picks it; `DOPPEL_VERSION=v0.2.0-rc.1` installs it on purpose). A stable version is marked
"latest" only when it is greater than every published stable release, so a backported `0.1.1` after `0.2.0` is not.

Releases are only ad-hoc signed and not notarized, and the workflow needs no secrets. When a Developer ID and
notarization are set up, the commented `APPLE_*` placeholders in the workflow show where the repository secrets
go (never commit real values).
