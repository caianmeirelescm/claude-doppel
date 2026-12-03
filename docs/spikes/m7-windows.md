# Spike: Windows port (M7, issue 9)

Status: **in progress**. The static inspection is done. Every experiment that starts Claude or changes the registry is
still to be run by the user. Inspected: Claude 18.19841.1 (MSIX, arm64) on Windows 11 build 26300, read-only, through
`AppxManifest.xml`, `app.asar`, the strings of `cowork-svc.exe` and its log. Nothing under `WindowsApps` was executed.

## Findings from the inspection

| Topic | Finding | Consequence |
| --- | --- | --- |
| Data folder | The official profile moves to `%LOCALAPPDATA%\Claude-Data\<family>`. A `--user-data-dir` other than `%APPDATA%\Claude` is a "chosen folder" and stays. `CLAUDE_USER_DATA_DIR` is ignored by signed builds. | Use the switch. |
| Virtualization | AppData writes of the package go to `Packages\<family>\LocalCache`, except `Claude-Data`, `Claude-3p` and `Claude\logs` under `%LOCALAPPDATA%`. | `%APPDATA%\<name>` may live inside the package and die with it. Candidate: `Claude-Data\Doppel-<slug>` (S2). |
| Cowork | The service checks the signature and the package of its client, then gets the folder relative to Local or Roaming AppData; outside AppData only the base name is sent. Its sessions are keyed by user and data folder. | Stay under AppData. "One VM per machine" may be outdated. |
| AppUserModelID | The app sets `<family>!Claude` for its process at startup. | An ID on the shortcut is not enough (S8). |
| `claude://` | The MSIX handler and `HKCU\Software\Classes\claude` start `Claude.exe -- "%1"` without a data folder. The HKCU command Claude rewrites at every start lives in the package's virtual registry: outside the package the real key holds only `URL Protocol`, and the protocol resolves to the package (S9). | The sign-in callback reaches the official profile (S9 to S11). |
| Packages | `Claude_pzs8sxrjxfjjc` (site) and `AnthropicPBC.Claude_fnn82j28hfe8t` (Store); a legacy Squirrel install may exist. | Discover by family; do not support Squirrel in v1. |
| Alias | `%LOCALAPPDATA%\Microsoft\WindowsApps\<family>\claude-desktop.exe`, a reparse point. | Stable start path (S1). |

## S13: a child of Claude Desktop

Measured from a PowerShell started by Claude Code inside Claude Desktop: **no package identity**, yet
`%APPDATA%\Microsoft` and `Packages\<family>\LocalCache\Roaming\Microsoft` have the same file ID. The process sees a
virtualized AppData. So a check of `GetCurrentPackageFullName` alone is not a guard: Doppel must also detect the
redirection (compare file IDs) before it writes its store, a shortcut or a data folder.
The same check from an Explorer-started terminal reports `Virtualized : False`, so the two are told apart.

## Experiments

Run from an Explorer-started terminal, after a VM snapshot, with a throwaway profile. Record paths and registry value
names only: no tokens, no sign-in links, no account data.

| # | How | Passes when | Otherwise | Result |
| --- | --- | --- | --- | --- |
| S1 | `win-launch.ps1 -Via Alias` / `Direct` | Starts with the data folder | Other start path; activation manager only without `claude_config_dir` | **alias: pass**, with package identity (native API in the app log). `Direct` and env pending. The alias inherits the console, and Ctrl+C there ends Claude: start it detached from any console |
| S2 | `win-launch.ps1 -Root ClaudeData` / `Roaming` / `Roaming -PreCreate` | `ClaudeData` files stay at their path | `Roaming`, tracking the physical folder | **`ClaudeData`: pass** (35 entries there, none in LocalCache; log says `stay_chosen_folder`). `Roaming` not needed unless S3 or S4 fails |
| S3 | Restart and update Claude after S2; uninstall only in a snapshot | Profile untouched | As S2 | pending |
| S4 | Last lines of `win-launch.ps1` | "Created new VM session" for the folder | Use `Roaming`. The VM itself cannot run on this machine | pending: the signed-out profile never connected to the service; repeat after S5 |
| S5 | Two profiles, two accounts, restart | Both stay signed in | **Stop the port** | **pass**: the spike profile signed in to a second account by e-mail with the official app open; after a restart of Windows both kept their own account, and the spike profile opened signed in |
| S6 | `win-launch.ps1` lockfile lines: open, in the tray, after a crash | In use only while running | Command line only | partial: in use while running, deleted after quitting. Tray and crash pending |
| S7 | `win-window.ps1 -Action Quit` | Exits within 15 s, official app unaffected | "Quit from the tray", confirmed force | **pass** for a signed-out profile with its window open: `RmShutdown=0`, exited in under 1 s, the official main process and its windows stayed. Again for a signed-in profile, after a restart. In the tray and with work in progress pending |
| S8 | `win-window.ps1 -Action Stamp`, then reopen from the tray, restart Explorer, pin | Own taskbar group | No resident launcher; document the grouping | partial: read back with `SHGetPropertyStoreForWindow`, the window carries our ID and the official windows carry none. **Grouping: pass** on a combined taskbar: one stacked button before, two after, listed as `<family>!Claude` and `Doppel.Instance.spike` (with separate buttons, the default of this machine, the two cases look the same). **Tray: pass**: closed to the tray and reopened by hand, same process and window handle, ID kept. A new process needs a new stamp (the launcher must do it every start). Explorer restart, pin and own icon pending |
| S9 | `win-deeplink.ps1` | Our handler wins | Paste-the-link only | **fail**: with a `shell\open\command` added under the real `HKCU\Software\Classes\claude`, `claude://` still went to the package (no `UserChoice` set). The added key was removed. So the v1 signs in by e-mail code or a pasted link; a permanent handler chosen in Default apps is a new decision for the user |
| S10 | By hand, once the router exists: Google sign-in, target open and closed | Right account | Paste-the-link only | pending |
| S11 | Paste the link; e-mail code | Signs in | If S9 to S11 all fail, **do not release** | partial: an e-mail sign-in typed in the instance worked without any `claude://` callback. Pasting a link is pending |
| S12 | `win-inspect.ps1` | Square source of 256 px or more | Custom image on a neutral base | **pass**: 256x256 and 1240x1240, both readable |
| S13 | `win-inspect.ps1` inside and outside Claude | Told apart | Keep both guards | **pass**: inside, virtualized without identity; outside, not virtualized |
| S14 | Toast click, Claude in Chrome host, MSIX update with instances open | Recorded | Document | pending |

## Decisions

- **Sign-in (after S9):** the v1 signs an instance in without any `claude://` routing. The user signs in inside the
  instance with an e-mail code, which works (S5), or pastes the callback link into Doppel ("Paste link" in the app,
  `doppel login <id> --paste` reading stdin), which hands it to that instance. No registry key is written. A
  permanent handler chosen in Default apps is left out.
- **Port:** continues, since S5 passed.

Changing `TaskbarGlomLevel` in the registry does not stick: Explorer writes its own value back. Use the Settings app for the combined taskbar test.

S1, S2, S5 and S6 gate the backend; S7 gates quitting; S8 the taskbar work; S9 to S11 the sign-in router. The
scripts are in `scripts/spike/`; `win-launch.ps1`, `win-window.ps1` and `win-deeplink.ps1` refuse to run in a
virtualized terminal and ask before acting. Afterwards, delete only the `Doppel-spike` folders.
