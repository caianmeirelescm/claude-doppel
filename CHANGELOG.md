# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com), and the
project uses [Semantic Versioning](https://semver.org).

## [Unreleased]

### Fixed

- macOS: after an instance was rebuilt (for example after Claude updated), an instance kept in the Dock showed a second
  icon while it ran, and its pinned icon pointed at the old copy in the Trash. The old copy now goes to the Trash as a
  clone, so the pinned icon stays on the rebuilt app. An icon that is already duplicated is fixed by removing the
  pinned one from the Dock and choosing **Keep in Dock** on the running one.

## [0.4.0] — 2026-12-07

### Added

- The official Claude app comes first in the grid as a read-only card marked **Official app**, with its icon, version
  and running state, on macOS and Windows. Like an instance card, it offers **Open**, which starts it on its own
  profile (no data folder, no arguments), or **Quit** while it runs. It is never changed, does not count toward the
  instance limit, and `doppel list` still lists only instances.

### Fixed

- An instance icon that failed to render (for example during the slow first start of a freshly installed Doppel on
  macOS) showed a blank placeholder until the app was reopened. It is now tried again, after 4 seconds and then after
  longer and longer waits, up to a minute.

## [0.3.0] — 2026-12-07

### Added

- Doppel for Claude updates itself: the **Doppel for Claude** section of **Settings** shows a newer release and
  **Update to …** downloads it, checks its SHA-256 against the release's `SHA256SUMS.txt`, installs it and opens Doppel
  again, on macOS and Windows. On macOS the menu bar has **Check for Updates…**. The check when Doppel opens can be
  turned off in Settings or with `doppel settings set check-app-updates off`. Versions before 0.3.0 cannot update
  themselves: install this one with the one-line installer, the `.dmg` or the setup file, and later versions arrive
  through the app.

### Changed

- On Windows, the About page and the empty instance list no longer carry the note about Cowork. It stays in the
  known limitations of the README, as not verified.

## [0.2.1] — 2026-12-07

### Changed

- README reorganized by system: a macOS and Windows comparison, and requirements, installation, sign-in,
  limitations and troubleshooting for each one.

### Fixed

- Windows sign-in instructions, in the app and the README: sign in to an instance with a code sent by e-mail.
  **Continue with Google** goes to the main Claude app, and pasting a link has not been verified with a real sign-in.

## [0.2.0] — 2026-12-07

### Added

- **Windows 11 (x64 and ARM64).** Instances are Start menu shortcuts that start the installed Claude with a data folder
  of their own, each with its icon and its own taskbar button. They are never copied, signed or rebuilt.
- Sign-in on Windows by e-mail code, or with a pasted `claude://` link (**Paste link**, `doppel login --paste`).
- Interface in the Fluent style on Windows, light and dark.
- Windows installer for the current user and `install.ps1`, with a mandatory checksum. They are not code signed yet.

## [0.1.0] — 2026-12-02

First public version (0.1.0), macOS only.

### Added

- README in Brazilian Portuguese (`README.pt-BR.md`), with a language switcher at the top of both READMEs.
- Interface redesigned in the Liquid Glass style of macOS 27: edge-to-edge sidebar over the real window material,
  toolbar with one prominent action, card grid, centered glass sheets, light and dark, with Reduce Transparency,
  Increase Contrast and Reduce Motion support (see [docs/DESIGN.md](docs/DESIGN.md)).
- Desktop app (Tauri 2, Rust, Svelte) to create, edit, rebuild and delete Claude Desktop instances: grid of
  instances with status, create and edit sheet with a live icon preview, progress while building, delete with or
  without the data folder, import of a hand-made copy, welcome screen when Claude Desktop is missing, settings,
  diagnostics and an About page.
- `doppel` command line tool: `list`, `create`, `edit`, `rebuild`, `delete`, `adopt`, `open`, `quit`, `login`,
  `doctor`, `signing` and `settings`, with `--json` output for scripts and documented exit codes.
- Instances built as APFS clones of the installed Claude app, with their own bundle identifier, display name, icon
  and `--user-data-dir`.
- Small compiled launcher that offers to rebuild an instance when the installed Claude app is newer (update,
  not now, skip this version), configurable per instance.
- Icon editor: color presets that recolor the Claude star, custom colors, your own image, and a badge.
- Code signing with a self-signed local certificate, "Doppel Local Signing", created on request on the user's Mac;
  an Apple Development certificate can be chosen instead, and ad-hoc signing is a last resort. The signing recipe
  keeps macOS privacy permissions across rebuilds.
- Entitlements derived from the installed Claude app (including virtualization for Cowork), without the keys bound
  to Anthropic's developer team.
- Guided sign-in that closes the other Claude apps so the `claude://` callback reaches the right instance.
- Restore a deleted instance: deleting with "keep login and data" now records the instance, so **New instance ▾ →
  Restore a deleted instance…** (or `doppel restore`) brings it back with the same bundle id and data folder (you
  stay signed in and macOS keeps its privacy permissions). `doppel list --kept` shows what can be restored and
  `doppel forget` drops an entry without touching the data folder. A kept profile whose data folder is gone can
  only be forgotten, and a new instance never takes the slug of a kept profile.
- Optional separate Claude Code and Cowork settings folder per instance (`CLAUDE_CONFIG_DIR`).
- "Install `doppel` command" in Settings: a symbolic link `~/.local/bin/doppel` to the command line tool inside the
  app.
- `.app` and `.dmg` packaging, and a GitHub Actions release workflow that builds them and publishes a GitHub Release
  automatically when a push to `main` carries a version that has no tag yet (the release notes come from this file).
- `install.sh`, a one-line installer for Apple Silicon Macs: it downloads the latest release with `curl` (so the app
  is not quarantined and macOS opens it without the "unidentified developer" prompt), verifies the SHA-256
  checksum, refuses to run while the app is open (or while another installer works in the same folder) and replaces
  only an older Doppel for Claude. It installs in `~/Applications` when `/Applications` is not writable, and the app
  and the `doppel` command now use the same rule for new instances (`--apps-dir` / `DOPPEL_APPS_DIR` still win), so
  a standard account can create instances right after installing.
- Documentation: README, contributing guide, security policy, architecture and porting notes, signing notes, issue
  and pull request templates.

### Fixed

- A new instance never takes over a data folder that already exists on disk, in any letter case (a hand-made
  copy's profile that is not registered), and the delete and adopt guards compare folders by identity, so the
  official profile cannot be reached through another spelling or a symlink.
- A build replaces an existing app at its target name only when it is the instance's own app (or, for an adoption,
  the selected copy), never an unrelated Claude copy; two processes can no longer build the same instance at once
  (the second one stops with a clear message), and staging folders are unique per build.
- A rebuild never replaces a foreign app that now sits at the instance's registered path (it only replaces an app
  carrying the instance's own id, or the copy being adopted); importing two hand-made copies that reach the same
  profile through a symlink or another letter case is refused; and deleting an instance now takes the same lock as
  a build, so it can no longer remove an app a rebuild is assembling (it stops with "already being built"), and a
  build and its store update run under one lock.
- Rebuilding or editing an instance now builds in the folder where its app already lives (an app adopted in
  `~/Applications` no longer gets a second copy in `/Applications`).
- Deleting an instance, and the clean-up after a rename, move an app to the Trash only when it is the instance's own
  (its `DoppelInstanceId`): if the app was moved and another instance or a hand-made copy now sits at the registered
  path, it is left alone with a warning. The hand-made copy that an adoption under a new name replaces is removed
  by its own explicit rule (exactly the selected copy, still the same folder).
- A rebuild that waited for the instance to quit (or for another process) re-reads the instance under the lock: if
  it was deleted meanwhile nothing is built, and if it changed the current entry is built, so a delete can no
  longer be followed by an installed app that no store entry knows.
- Two deleted instances that share a slug are both kept (records are told apart by id); `doppel restore` and
  `doppel forget` accept the id and stop with "matches more than one" instead of picking one, and `doppel list
  --kept` shows the ids. Importing a hand-made copy whose slug, bundle id or data folder belongs to a kept profile
  is refused until that profile is restored or forgotten.
- A kept profile whose data folder is a dangling link (an unmounted volume) or a plain file is no longer
  "restored" without its data: it is refused, the record stays, and the app lists it as unavailable.
- A data folder that lies inside another profile's folder, or holds one, is refused when importing a copy or
  restoring a profile, and deleting an instance with its data is refused when that would trash another profile.
- Changing only the badge of an instance no longer deletes its custom icon image.
- The launcher keeps Claude Code isolated (`CLAUDE_CONFIG_DIR`) even when the store cannot be read, and changing
  the Claude Code folder of an instance now rebuilds it (like the name and the icon), so the folder recorded in the
  app always matches the store and a stale one is never used.
- Update checks find a Claude installed in `~/Applications` (the launcher uses the path found by the last build).
- After a failed update the instance reopens without offering the same update again.

### Known limitations

- Instances cannot link the computer to a Claude session, so local folders cannot be attached to Cowork sessions
  in an instance (see the README).
- Releases are not notarized yet.
