# Spike: Cowork and entitlements in a re-signed Claude copy (macOS)

Status: static analysis and AMFI experiments done; the end-to-end Cowork run (needs a login) is left to the user,
see [cowork-user-test.md](cowork-user-test.md).

Official app inspected: Claude 18.19841.0, hardened runtime, signed by Anthropic (Developer ID, team `<anthropic-team>`).
Machine: macOS 27 (Darwin 27.3.0), Apple Silicon, one `Apple Development` identity (plus an unrelated distribution
one that the lookup skips). Identity names, hashes and team ids of the user are intentionally not recorded.

## Summary

| Question                                  | Answer                                                                                                                                                                                                     |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Does Cowork need an entitlement?          | Yes. `com.apple.security.virtualization` on the process that loads the Swift addon, which is the main process (`Claude-bin`). The app probes it itself and reports `virtualization_entitlement_missing`.   |
| Can a non-Anthropic identity apply it?    | Yes. It is not restricted: AMFI accepts it with no provisioning profile.                                                                                                                                   |
| Which entitlements make launch fail?      | Only `com.apple.developer.team-identifier` and `keychain-access-groups` (SIGKILL by AMFI, "No matching profile found"). Drop all three Anthropic-bound keys; see the recipe.                               |
| Hardened runtime on the copy?             | Recommend **off** (same as the validated copies). If it is turned on, `disable-library-validation` is mandatory, otherwise the Anthropic-signed `.node` addons are rejected.                              |
| Does Cowork VM data follow `--user-data-dir`? | Yes on macOS, by code. The bundle path is `app.getPath("userData")/vm_bundles/claudevm.bundle`. The Windows behaviour (profile-name path) does not exist here. Logs are shared, though (see below).  |
| Several VMs at once?                      | No machine-wide lock was found. State is per process and per data dir, so one VM per running instance should work. Needs the optional test with two instances.                                          |

## Method

1. Read the official signatures: `codesign -d --entitlements - --xml` on the main binary and on every helper.
2. Extract `Contents/Resources/app.asar` read-only into the system temp dir
   (`npx --yes @electron/asar extract`, 169 MB, outside the repo) and search the bundled JS for `vm_bundles`,
   `getPath("userData")`, `rootfs`, `entitlement_missing`, `requestSingleInstanceLock` and friends. The JS is minified,
   so identifiers below are described by role, not by name.
3. `strings` on `swift_addon.node` (the native module that drives Virtualization.framework).
4. AMFI matrix: copy a trivial binary, sign it with each candidate entitlement set and the real identity, execute it,
   and read `amfid` in the unified log.
5. Library-validation test: a tiny `dlopen` program signed with and without the hardened runtime tries to load a private
   copy of the Anthropic-signed `swift_addon.node`.
6. Build the real instance with `scripts/spike/make-test-instance.sh` (recommended and hardened variants) and check that
   every signed binary starts.

## Findings

### (a) Entitlements: what can be applied, what kills the app

Original entitlements (`Claude`, the main binary): `com.apple.application-identifier`,
`com.apple.developer.team-identifier`, `keychain-access-groups`, `automation.apple-events`, `cs.allow-jit`,
`device.audio-input`, `device.bluetooth`, `device.camera`, `device.print`, `device.usb`,
`personal-information.location`, `personal-information.photos-library`, `virtualization`.
The generic `Claude Helper.app` carries the same ten non-Anthropic keys (it also has `virtualization`).
`Helper (GPU)` and `Helper (Renderer)` only `cs.allow-jit`; `Helper (Plugin)` has `cs.allow-jit`,
`cs.allow-unsigned-executable-memory`, `cs.disable-library-validation`. All other helpers in `Contents/Helpers`
and the frameworks have empty entitlements. The bundle also embeds `embedded.provisionprofile` (Anthropic Developer ID
profile granting application-identifier, team-identifier, keychain-access-groups and associated-domains); it cannot
back anything for another identity.

AMFI matrix (a copy of `/usr/bin/true` signed with `codesign --force --sign <identity> --entitlements <plist>`, then
executed; exit 137 = SIGKILL):

```text
A baseline: no entitlements                                   exec OK
single: com.apple.security.automation.apple-events            exec OK
single: com.apple.security.cs.allow-jit                       exec OK
single: com.apple.security.device.audio-input                 exec OK
single: com.apple.security.device.bluetooth                   exec OK
single: com.apple.security.device.camera                      exec OK
single: com.apple.security.device.print                       exec OK
single: com.apple.security.device.usb                         exec OK
single: com.apple.security.personal-information.location      exec OK
single: com.apple.security.personal-information.photos-library exec OK
single: com.apple.security.virtualization                     exec OK
single: com.apple.application-identifier                      exec OK  (accepted, but useless: see below)
single: com.apple.developer.team-identifier                   KILLED (137)
single: keychain-access-groups                                KILLED (137)
C: the 10 keys without the 3 Anthropic-bound ones             exec OK
B: all 13 original keys                                       KILLED (137)
C + hardened runtime (--options runtime)                      exec OK
baseline + hardened runtime                                   exec OK
```

Evidence for the kills (`log show --predicate 'process == "amfid"'`):

```text
amfid: Restricted entitlements not validated, bailing out. Error: ... Code=-413 "No matching profile found"
amfid: $TMPDIR/.../t-single__keychain_access_groups_ not valid: ... "No matching profile found"
amfid: $TMPDIR/.../t-B__original_full__13_keys__ not valid: ... "No matching profile found"
```

So restricted keys need a provisioning profile that names the signing team; with a personal Apple Development identity
there is none. `com.apple.application-identifier` alone was accepted in this experiment, but it only makes sense together
with the team-bound keys and means nothing without them, so it is dropped too (the PLAN.md hypothesis holds).

Real instance (`scripts/spike/make-test-instance.sh`, recommended entitlements): `codesign --verify --deep --strict` OK,
`Claude-bin` satisfies the bundle's designated requirement, and `Claude-bin` plus the four helpers start
(`--type=utility` makes Chromium run as a bare subprocess that aborts with an IPC check: exit 133/134, never 137).
That was also true for the hardened variant. This proves that the kernel accepts the signatures; it does **not** prove
that Cowork boots.

Why the entitlement matters (code evidence):

- `swift_addon.node` (loaded in the main process) contains the string `com.apple.security.virtualization`, an
  `entitlement_missing` status, `isVirtualizationSupported`, `Virtualization is not available on this machine`, and
  the `CoworkVMManager` that builds the `VZVirtualMachine`.
- The main-process JS maps `entitlement_missing` to the feature status `virtualization_entitlement_missing`, shown to
  the user as "Claude's installation appears to be corrupted. Reinstall Claude...". So the symptom of a copy without
  the entitlement is the Cowork entry being unsupported with that message, and the probe result is cached in
  `<data dir>/vm-support-probe.json` (only a `supported` result short-circuits later probes, so `entitlement_missing` is
  re-probed after a re-sign; to be sure, delete that file).
- The guest is a Linux image (`rootfs.img`, about 1.3 GB download on arm64) with a gvisor user-space network stack
  (`usernet.node`) and vmnet in shared mode (`vmnet_network_create`). We did not find the restricted
  `com.apple.vm.networking` entitlement in the official app, so shared vmnet works without it in the original; the user
  test must confirm it in the copy.

### (b) Hardened runtime on or off

Recommendation: **off**, as in the validated copies (`flags=0x0`).

- The Electron frameworks and helpers are re-signed by `codesign --deep`, but the `.node` addons under
  `Contents/Resources/app.asar.unpacked` (`swift_addon.node`, `usernet.node`, `computer_use.node`, `pty.node`, the
  Office/GitHub helpers) are resources and stay signed by Anthropic.
- With the hardened runtime and library validation, loading such a file fails. Experiment (private copy of
  `swift_addon.node`, `dlopen` from a test program signed by our identity):

  ```text
  no hardened runtime                    -> symbol not found (_napi_throw_error)   [signature accepted]
  hardened runtime                       -> code signature ... not valid for use in process:
                                            mapping process and mapped file (non-platform) have different Team IDs
  hardened runtime + disable-library-validation
                                         -> symbol not found (_napi_throw_error)   [signature accepted]
  ```

  (The "symbol not found" is expected, the test program is not Node. It only shows that the signature check passed.)

- Hardened runtime would also require `cs.allow-jit` and friends to be real (they are inert without it), and it adds no
  protection for a locally re-signed copy that is not notarized. It adds risk (library validation, JIT, microphone
  prompts) for no gain, so keep it off. The script still has `DOPPEL_SPIKE_HARDENED=1` (adds `--options runtime` and
  `disable-library-validation` to the main process and generic helper) in case the user test suggests otherwise.
- The `cs.*` keys in the recommended plists are therefore inert, but they are kept so that the entitlement sets mirror
  the official app and a switch to the hardened runtime needs no plist change.

### (c) Where Cowork/VM data lives and whether it follows `--user-data-dir`

- The VM bundle directory is computed in the main process as
  `path.resolve(app.getPath("userData"), "vm_bundles")`, then `claudevm.bundle` inside it. `sessiondata.*`,
  `.cowork-adopted` and the image files (`rootfs.img` and the others listed in the bundle manifest) live there.
  `getPath("userData")` is what Electron sets from `--user-data-dir`, so on macOS **the VM bundle follows
  `--user-data-dir`**: every instance gets its own `vm_bundles/` and, in practice, its own copy of the roughly 1.4 GB
  image download. The Windows finding (`%APPDATA%\<profile-name>\vm_bundles` ignoring the flag) does not apply.
  An optional path-translation helper (`inUse`) exists only for the Windows packaged-app redirect.
- `CLAUDE_USER_DATA_DIR` (the env var) is deleted at startup and, in signed builds, ignored with a warning. Only the
  command-line switch works, which is what the wrapper uses.
- Other per-instance files: `vm-support-probe.json`, `cowork-wipe-record.json`, `cowork-deletion-outbox.jsonl`.
- Not per-instance: the logs directory is `app.getPath("logs")`, which the app does not move when only
  `--user-data-dir` is given, so every instance writes into the same `~/Library/Logs/Claude`
  (including the VM logs `cowork_vm_swift.log`, `coworkd.log`, `vzgvisor.log` when present). Keep that in mind when
  collecting logs and when instances run side by side.
- The single-instance lock is derived from the data dir, which is why several instances can coexist at all.

### (d) Multiple VMs at once

- Code evidence: VM start is serialized by an in-process "start in flight" promise, and the manager is a per-process
  singleton in the Swift addon. We found no lock file, fixed VM name, Mach/XPC service or fixed socket path shared
  across processes (the Windows "one VM per machine" limit comes from HCS naming, which has no macOS counterpart here).
- Each instance has its own bundle directory (the machine identifier is read from the bundle path, per the addon's
  `machineIdentifier`/`bundlePath` arguments, not verified further), so two instances should be able to run two
  Linux VMs. Apple's Virtualization.framework limits concurrent **macOS** guests (2); Linux guests have no such cap, only
  CPU and RAM.
- Not verified at runtime. The user-test checklist has an optional step (start Cowork in the spike and in the work Claude
  at the same time). Because we could not run Cowork, treat this as "likely yes".

### Safety notes learned during the spike

- The official `Claude` binary does **not** honour `ELECTRON_RUN_AS_NODE` (that fuse is off): running it with that
  variable starts the whole app on the default data dir. Do not use it for probing. For harmless launches use
  `--type=utility` (bare Chromium subprocess), which never reaches the app code.
- The app calls `setAsDefaultProtocolClient` for the `claude:` scheme (and variants) at startup, so even a short GUI
  launch of a spike or test instance can take over the `claude://` handler. This is why the spike was never launched with
  its GUI and why the user test requires the other instances to be closed.

## Recommended signing recipe (for MG-7)

Per instance, after the copy, the `Claude` to `Claude-bin` rename, the wrapper and the Info.plist edits, and `xattr -cr`:

1. `codesign --force --deep --sign "$ID" App.app` (no entitlements; this also strips the original ones from nested code).
2. Re-sign each helper bundle with its own entitlements (inside-out, before the outer bundle):
   - `Frameworks/Claude Helper.app`: the main plist below.
   - `Frameworks/Claude Helper (GPU).app` and `(Renderer).app`: the renderer plist.
   - `Frameworks/Claude Helper (Plugin).app`: the plugin plist.
   - Everything else (other `Helpers/*`, frameworks, `Electron Framework` helpers) keeps the empty entitlements from step 1.
3. `codesign --force -i <bundle-id> --entitlements main.plist --sign "$ID" App.app/Contents/MacOS/Claude-bin`.
4. `codesign --force --sign "$ID" App.app` (bundle, no entitlements, no `--deep`).
5. `codesign --verify --deep --strict App.app` and `codesign -v -R="<designated requirement of the bundle>" Claude-bin`.

Flags: no `--options runtime`. Do not use `--preserve-metadata=entitlements` (it would carry the Anthropic-bound keys and
get the app killed). Never change `CFBundleName`; remove `CFBundleIconName`. Leave `embedded.provisionprofile` as is
(the validated copies have it and AMFI only consults it for restricted keys; removing it is untested).

Rather than hard-coding the list, MG-7 should derive the main plist from the base app at build time: read the entitlements
of `Claude` and `Claude Helper*` with `codesign -d --entitlements - --xml`, then drop an allow-list of keys that are
bound to Anthropic's team (`com.apple.application-identifier`, `com.apple.developer.team-identifier`,
`keychain-access-groups`, and, to be safe, anything else not starting with `com.apple.security.`). If a future base app
adds a restricted key we do not know, the build should fail its AMFI smoke test (`Claude-bin --type=utility` must not be
killed) before replacing the old instance.

`main.plist` (also written by the script; keys are all boolean `true`):

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>com.apple.security.automation.apple-events</key><true/>
  <key>com.apple.security.cs.allow-jit</key><true/>
  <key>com.apple.security.device.audio-input</key><true/>
  <key>com.apple.security.device.bluetooth</key><true/>
  <key>com.apple.security.device.camera</key><true/>
  <key>com.apple.security.device.print</key><true/>
  <key>com.apple.security.device.usb</key><true/>
  <key>com.apple.security.personal-information.location</key><true/>
  <key>com.apple.security.personal-information.photos-library</key><true/>
  <key>com.apple.security.virtualization</key><true/>
</dict></plist>
```

`renderer.plist`: only `com.apple.security.cs.allow-jit`. `plugin.plist`: `cs.allow-jit`,
`cs.allow-unsigned-executable-memory`, `cs.disable-library-validation`.

Also worth adding to the product: after a rebuild, delete `<data dir>/vm-support-probe.json` if it recorded
`entitlement_missing` (instances created before this fix).

## Open points (need the user's test)

1. Does Cowork actually boot in the spike instance (entitlement accepted at runtime, vmnet shared mode, gvisor)?
2. Does the app compare the bundle id against `com.anthropic.claudefordesktop` anywhere that breaks the VM or the
   permission helpers (`permission-fixer`, `artifact-app-*`)? The strings contain that id; no check was proven.
3. Two VMs at once (spike instance plus work Claude).
4. Whether the `.node` addons keep working without the hardened runtime on the OS version in use (the existing
   Personal copy says yes for everything except Cowork).

## Reproduce

```bash
scripts/spike/make-test-instance.sh                          # recommended entitlements, no hardened runtime
DOPPEL_SPIKE_ENTITLEMENTS=none scripts/spike/make-test-instance.sh   # today's behaviour, for an A/B test
DOPPEL_SPIKE_HARDENED=1 DOPPEL_SPIKE_ROOT="$TMPDIR/doppel-spike-hardened" scripts/spike/make-test-instance.sh
```

## Field result (2026-12-02, Claude 18.19841.0)

Tested in a real instance ("Claude Personal", Doppel Local Signing):

- `vm-support-probe.json` reports `virtSupport: "supported"`: the virtualization entitlement works.
- Attaching a local folder to a session fails: Claude shows "This session couldn't be linked to a computer, so
  attached folders can't be used". The log has
  `[device-registry] hardware key read failed (entitlement) ... SecItemCopyMatching failed (OSStatus -34018)`.
  The device-registry key lives in the team-restricted `keychain-access-groups` group, which a re-signed copy
  cannot claim (see the AMFI matrix above). Linking the computer to a session is therefore not possible in instances.
