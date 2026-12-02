# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com), and the
project uses [Semantic Versioning](https://semver.org).

## [Unreleased]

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
- `.app` and `.dmg` packaging, and a GitHub Actions release workflow that builds them on a version tag and attaches
  them to a draft release.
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
