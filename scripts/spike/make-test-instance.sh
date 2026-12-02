#!/bin/bash
# Builds a throwaway "Doppel Spike" instance of Claude Desktop to test whether Cowork (Virtualization.framework)
# and other entitlement-gated features work in a re-signed copy. See docs/spikes/cowork.md.
#
# Output (all under the system temp dir, never in /Applications):
#   <root>/Doppel Spike.app   the instance (bundle id com.anthropic.claudefordesktop.doppel.spike)
#   <root>/data               its --user-data-dir
# where <root> is ${DOPPEL_SPIKE_ROOT:-${TMPDIR}/doppel-spike}.
#
# Environment knobs (all optional):
#   DOPPEL_SPIKE_SRC           official app to copy (default /Applications/Claude.app)
#   DOPPEL_SPIKE_ROOT          output root (must not be inside /Applications)
#   DOPPEL_SPIKE_ENTITLEMENTS  recommended (default) | none   (none = reproduces the current "no entitlements" copies)
#   DOPPEL_SPIKE_HARDENED      0 (default) | 1   (1 = sign with --options runtime and add disable-library-validation)
#
# The signing identity is the first "Apple Development" one reported by `security find-identity`; its name is never
# printed or stored. Nothing here touches /Applications, ~/Library/Application Support or the Keychain.
set -euo pipefail

SRC="${DOPPEL_SPIKE_SRC:-/Applications/Claude.app}"
TMP_BASE="${TMPDIR:-/tmp}"
ROOT="${DOPPEL_SPIKE_ROOT:-${TMP_BASE%/}/doppel-spike}"
ROOT="${ROOT%/}"
ENT_MODE="${DOPPEL_SPIKE_ENTITLEMENTS:-recommended}"
HARDENED="${DOPPEL_SPIKE_HARDENED:-0}"
NAME="Doppel Spike"
BUNDLE_ID="com.anthropic.claudefordesktop.doppel.spike"
APP="$ROOT/$NAME.app"
DATA="$ROOT/data"
PB=/usr/libexec/PlistBuddy

die() { echo "error: $*" >&2; exit 1; }

[ -d "$SRC" ] || die "official app not found at $SRC"
[ "$($PB -c 'Print :CFBundleIdentifier' "$SRC/Contents/Info.plist")" = "com.anthropic.claudefordesktop" ] \
  || die "$SRC is not the official Claude app"
$PB -c 'Print :DoppelInstanceId' "$SRC/Contents/Info.plist" >/dev/null 2>&1 && die "$SRC is a Doppel instance, not the official app"
case "$ROOT" in /Applications/*|/Applications|"$HOME"/Library/*) die "refusing to build inside $ROOT" ;; esac
case "$ENT_MODE" in recommended|none) ;; *) die "DOPPEL_SPIKE_ENTITLEMENTS must be recommended or none" ;; esac
if pgrep -f "$APP/Contents/MacOS/" >/dev/null 2>&1; then die "the spike instance is running; quit it first"; fi

ID=$(security find-identity -v -p codesigning | awk -F'"' '/Apple Development/ {print $2; exit}')
[ -n "$ID" ] || die "no Apple Development code-signing identity found (security find-identity -v -p codesigning)"
echo "== signing identity: an Apple Development identity was found (name not printed)"
echo "== output: $APP  (data: $DATA, entitlements: $ENT_MODE, hardened runtime: $HARDENED)"

# ---------------------------------------------------------------- entitlement plists
WORK="$ROOT/.work"
mkdir -p "$ROOT" "$DATA"
if [ -d "$WORK" ]; then rm -rf "$WORK"; fi
mkdir -p "$WORK"

plist() { # plist <file> <entitlement-key>...   (every key is a boolean true)
  local f="$1"; shift
  {
    echo '<?xml version="1.0" encoding="UTF-8"?>'
    echo '<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">'
    echo '<plist version="1.0"><dict>'
    for k in "$@"; do echo "  <key>$k</key><true/>"; done
    echo '</dict></plist>'
  } > "$f"
}

# Recommended set = what the official Claude-bin / generic helper carry, minus the three Anthropic-team-bound keys
# (com.apple.application-identifier, com.apple.developer.team-identifier, keychain-access-groups), which AMFI
# rejects without a matching provisioning profile (see docs/spikes/cowork.md).
MAIN_KEYS=(
  com.apple.security.automation.apple-events
  com.apple.security.cs.allow-jit
  com.apple.security.device.audio-input
  com.apple.security.device.bluetooth
  com.apple.security.device.camera
  com.apple.security.device.print
  com.apple.security.device.usb
  com.apple.security.personal-information.location
  com.apple.security.personal-information.photos-library
  com.apple.security.virtualization
)
RENDERER_KEYS=(com.apple.security.cs.allow-jit)
PLUGIN_KEYS=(com.apple.security.cs.allow-jit com.apple.security.cs.allow-unsigned-executable-memory com.apple.security.cs.disable-library-validation)
if [ "$HARDENED" = 1 ]; then
  # With the hardened runtime, library validation rejects the Anthropic-signed .node addons in Resources
  # (different Team ID), so the main process and the generic helper must disable it.
  MAIN_KEYS+=(com.apple.security.cs.disable-library-validation)
fi

if [ "$ENT_MODE" = recommended ]; then
  plist "$WORK/main.plist" "${MAIN_KEYS[@]}"
  plist "$WORK/renderer.plist" "${RENDERER_KEYS[@]}"
  plist "$WORK/plugin.plist" "${PLUGIN_KEYS[@]}"
fi

# ---------------------------------------------------------------- copy + wrapper + Info.plist
echo "== copying (APFS clone when possible)"
if [ -d "$APP" ]; then rm -rf "$APP"; fi
cp -cR "$SRC" "$APP" 2>/dev/null || cp -R "$SRC" "$APP"

MACOS="$APP/Contents/MacOS"
mv "$MACOS/Claude" "$MACOS/Claude-bin"
cat > "$MACOS/Claude" <<WRAP
#!/bin/bash
exec "\$(dirname "\$0")/Claude-bin" --user-data-dir="$DATA" "\$@"
WRAP
chmod +x "$MACOS/Claude"

PL="$APP/Contents/Info.plist"
$PB -c "Set :CFBundleIdentifier $BUNDLE_ID" "$PL"
$PB -c "Set :CFBundleDisplayName $NAME" "$PL" 2>/dev/null || $PB -c "Add :CFBundleDisplayName string $NAME" "$PL"
# Never touch CFBundleName: Electron uses it to find the Helpers.
$PB -c "Delete :CFBundleIconName" "$PL" 2>/dev/null || true
xattr -cr "$APP"

# ---------------------------------------------------------------- signing
RT=()
[ "$HARDENED" = 1 ] && RT=(--options runtime)
cs() { codesign --force "$@" 2>&1 | grep -v "replacing existing signature" || true; }

echo "== signing: pass 1 (deep, no entitlements)"
cs --deep ${RT[@]+"${RT[@]}"} --sign "$ID" "$APP"

if [ "$ENT_MODE" = recommended ]; then
  echo "== signing: helpers with their own entitlements"
  FW="$APP/Contents/Frameworks"
  cs ${RT[@]+"${RT[@]}"} --entitlements "$WORK/main.plist" --sign "$ID" "$FW/Claude Helper.app"
  cs ${RT[@]+"${RT[@]}"} --entitlements "$WORK/renderer.plist" --sign "$ID" "$FW/Claude Helper (GPU).app"
  cs ${RT[@]+"${RT[@]}"} --entitlements "$WORK/renderer.plist" --sign "$ID" "$FW/Claude Helper (Renderer).app"
  cs ${RT[@]+"${RT[@]}"} --entitlements "$WORK/plugin.plist" --sign "$ID" "$FW/Claude Helper (Plugin).app"
  echo "== signing: Claude-bin (same identifier as the bundle) with entitlements"
  cs ${RT[@]+"${RT[@]}"} -i "$BUNDLE_ID" --entitlements "$WORK/main.plist" --sign "$ID" "$MACOS/Claude-bin"
else
  echo "== signing: Claude-bin (same identifier as the bundle), no entitlements"
  cs ${RT[@]+"${RT[@]}"} -i "$BUNDLE_ID" --sign "$ID" "$MACOS/Claude-bin"
fi
echo "== signing: pass 3 (bundle)"
cs ${RT[@]+"${RT[@]}"} --sign "$ID" "$APP"

# ---------------------------------------------------------------- verification
echo
echo "== codesign --verify --deep --strict"
codesign --verify --deep --strict --verbose=1 "$APP" && echo "OK: bundle verifies (valid on disk, satisfies its Designated Requirement)"

echo
echo "== entitlements of Claude-bin"
codesign -d --entitlements - --xml "$MACOS/Claude-bin" 2>/dev/null | plutil -p -

echo
echo "== signature flags / identifier of Claude-bin"
codesign -dvv "$MACOS/Claude-bin" 2>&1 | grep -E "^Identifier=|flags=" | sed 's/^/   /'

echo
echo "== Claude-bin satisfies the bundle's designated requirement"
DR=$(codesign -d -r- "$APP" 2>&1 | sed -n 's/^designated => //p')
codesign -v -R="$DR" "$MACOS/Claude-bin" && echo "OK: Claude-bin satisfies the DR of the bundle"

echo
echo "== Info.plist sanity"
echo "   CFBundleName=$($PB -c 'Print :CFBundleName' "$PL")  CFBundleIdentifier=$($PB -c 'Print :CFBundleIdentifier' "$PL")"
$PB -c 'Print :CFBundleIconName' "$PL" >/dev/null 2>&1 && die "CFBundleIconName still present" || echo "   CFBundleIconName absent"

echo
echo "== AMFI smoke test (does the kernel let each signed binary start?)"
# --type=utility makes Chromium run as a bare subprocess: it exits with an IPC error without loading the app,
# the UI or the claude:// handler. A rejected signature/entitlement set would instead end in SIGKILL (exit 137).
smoke() {
  local rc=0
  ( timeout 15 "$1" --type=utility --user-data-dir="$DATA" >/dev/null 2>&1 </dev/null ) 2>/dev/null || rc=$?
  if [ "$rc" -eq 137 ] || [ "$rc" -eq 9 ]; then echo "   KILLED (exit $rc): $2"; return 1; fi
  echo "   started (exit $rc, not killed by AMFI): $2"
}
FAIL=0
smoke "$MACOS/Claude-bin" "Claude-bin" || FAIL=1
for h in "Claude Helper" "Claude Helper (GPU)" "Claude Helper (Renderer)" "Claude Helper (Plugin)"; do
  smoke "$APP/Contents/Frameworks/$h.app/Contents/MacOS/$h" "$h" || FAIL=1
done
[ "$FAIL" -eq 0 ] || die "a binary was killed at launch (see log show --last 5m --predicate 'process == \"amfid\"')"

echo
echo "Ready. Open it with: open \"$APP\""
echo "Data dir: $DATA"
echo "Remove with: rm -rf \"$ROOT\""
