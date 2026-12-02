# Sidecar binaries

`pnpm -C app sidecars` builds `doppel` (the CLI) and `doppel-launcher` with cargo and copies them here as
`<name>-<target-triple>[.exe]`, the naming Tauri requires for `bundle.externalBin`. Everything in this folder
except this file and `.gitkeep` is git-ignored.

`tauri.conf.json` does not declare them (so `cargo build/clippy/test` work on a checkout where they were never
built); `tauri.bundle.conf.json` does, and `pnpm -C app tauri build` merges it automatically (see
`app/scripts/tauri.mjs`). In the finished bundle they sit in `Doppel for Claude.app/Contents/MacOS/`.
