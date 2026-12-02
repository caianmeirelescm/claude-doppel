#!/usr/bin/env bash
# Tests install.sh against fake release files, in temporary folders. macOS only. Never touches /Applications,
# never opens an app, never uses the network. Usage: bash scripts/test-install.sh
set -euo pipefail

[ "$(uname -s)" = "Darwin" ] || { echo "test-install.sh runs on macOS only." >&2; exit 2; }

HERE="$(cd "$(dirname "$0")/.." && pwd)"
INSTALL="${HERE}/install.sh"
APP="Doppel for Claude.app"
BUNDLE_ID="io.github.caianmeirelescm.doppel"

if pgrep -f "${APP}/Contents/MacOS/" >/dev/null 2>&1; then
  echo "Doppel for Claude is running; quit it first (install.sh refuses to run while it is open)." >&2
  exit 2
fi

WORK="$(mktemp -d "${TMPDIR:-/tmp}/doppel-install-test.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

pass=0
fail=0
ok() { pass=$((pass + 1)); printf '  ok   %s\n' "$1"; }
bad() { fail=$((fail + 1)); printf '  FAIL %s\n' "$1"; }
check() { # check <description> <command...>
  desc="$1"
  shift
  if "$@" >/dev/null 2>&1; then ok "$desc"; else bad "$desc"; fi
}
refused() { ! "$@"; }

# make_release <dir> <version> <bundle id> <marker>: writes Doppel-for-Claude_<version>_aarch64.app.zip and
# SHA256SUMS.txt for a tiny ad-hoc signed fake app.
make_release() {
  dir="$1" version="$2" id="$3" marker="$4"
  src="$(mktemp -d "$WORK/src.XXXXXX")"
  mkdir -p "$src/$APP/Contents/MacOS" "$src/$APP/Contents/Resources" "$dir"
  printf '#!/bin/sh\nexit 0\n' >"$src/$APP/Contents/MacOS/fake"
  chmod +x "$src/$APP/Contents/MacOS/fake"
  printf '%s\n' "$marker" >"$src/$APP/Contents/Resources/marker.txt"
  cat >"$src/$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>${id}</string>
<key>CFBundleExecutable</key><string>fake</string>
<key>CFBundleName</key><string>Fake</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>${version}</string>
<key>CFBundleVersion</key><string>${version}</string>
</dict></plist>
PLIST
  codesign --force --sign - "$src/$APP" >/dev/null 2>&1
  ditto -c -k --sequesterRsrc --keepParent "$src/$APP" "$dir/Doppel-for-Claude_${version}_aarch64.app.zip"
  (cd "$dir" && shasum -a 256 Doppel-for-Claude_* >SHA256SUMS.txt)
}

run_install() { # run_install <release dir> <install dir> [env...]
  rel="$1" dest="$2"
  shift 2
  env DOPPEL_RELEASE_DIR="$rel" DOPPEL_INSTALL_DIR="$dest" "$@" bash "$INSTALL"
}

marker_of() { cat "$1/$APP/Contents/Resources/marker.txt"; }
is_empty() { [ -z "$(ls -A "$1")" ]; }
no_quarantine() { ! xattr -l "$1" | grep -q com.apple.quarantine; }

echo "install.sh"
check "bash -n" bash -n "$INSTALL"

# 1. Fresh install
REL1="$WORK/rel1"
make_release "$REL1" 1.0.0 "$BUNDLE_ID" first
D1="$WORK/dest1"
mkdir -p "$D1"
check "fresh install succeeds" run_install "$REL1" "$D1"
check "fresh install: app is there" test -d "$D1/$APP"
check "fresh install: no quarantine attribute" no_quarantine "$D1/$APP"
check "fresh install: signature is valid" codesign --verify --deep --strict "$D1/$APP"
check "fresh install: no staging leftovers" test "$(ls -A "$D1")" = "$APP"

# 2. Bad checksum
REL2="$WORK/rel2"
make_release "$REL2" 1.0.0 "$BUNDLE_ID" first
printf 'tampered' >>"$REL2/Doppel-for-Claude_1.0.0_aarch64.app.zip"
D2="$WORK/dest2"
mkdir -p "$D2"
check "bad checksum is refused" refused run_install "$REL2" "$D2"
check "bad checksum: nothing installed" is_empty "$D2"

# 3. Checksum file without an entry, or with a malformed one
REL3="$WORK/rel3"
make_release "$REL3" 1.0.0 "$BUNDLE_ID" first
printf '%s  other-file.zip\n' "$(printf x | shasum -a 256 | cut -d' ' -f1)" >"$REL3/SHA256SUMS.txt"
D3="$WORK/dest3"
mkdir -p "$D3"
check "no checksum entry is refused" refused run_install "$REL3" "$D3"
printf 'nothex  Doppel-for-Claude_1.0.0_aarch64.app.zip\n' >"$REL3/SHA256SUMS.txt"
check "malformed checksum entry is refused" refused run_install "$REL3" "$D3"
check "no entry/malformed: nothing installed" is_empty "$D3"

# 4. A foreign app with the same name
D4="$WORK/dest4"
mkdir -p "$D4/$APP/Contents/Resources"
cat >"$D4/$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.example.other</string></dict></plist>
PLIST
printf 'foreign\n' >"$D4/$APP/Contents/Resources/marker.txt"
check "foreign app is refused" refused run_install "$REL1" "$D4"
check "foreign app: left untouched" test "$(marker_of "$D4")" = "foreign"
check "foreign app: no staging leftovers" test "$(ls -A "$D4")" = "$APP"

# 5. Re-install over its own previous install
REL5="$WORK/rel5"
make_release "$REL5" 1.1.0 "$BUNDLE_ID" second
check "re-install over own app succeeds" run_install "$REL5" "$D1"
check "re-install: app replaced" test "$(marker_of "$D1")" = "second"
check "re-install: no leftovers" test "$(ls -A "$D1")" = "$APP"
check "re-install: signature is valid" codesign --verify --deep --strict "$D1/$APP"

# 6. A zip whose app has another bundle identifier
REL6="$WORK/rel6"
make_release "$REL6" 1.0.0 "com.example.impostor" impostor
D6="$WORK/dest6"
mkdir -p "$D6"
check "wrong bundle identifier in the zip is refused" refused run_install "$REL6" "$D6"
check "wrong bundle identifier: nothing installed" is_empty "$D6"

# 7. The destination is a symbolic link
D7="$WORK/dest7"
mkdir -p "$D7" "$WORK/elsewhere"
ln -s "$WORK/elsewhere" "$D7/$APP"
check "symlink at the destination is refused" refused run_install "$REL1" "$D7"
check "symlink: left in place" test -L "$D7/$APP"

# 8. Doppel is running: refuse, never kill. A harmless script whose path looks like the app's executable.
RUNNING="$WORK/running/$APP/Contents/MacOS"
mkdir -p "$RUNNING"
printf '#!/bin/sh\nsleep 60\n' >"$RUNNING/fake-running"
chmod +x "$RUNNING/fake-running"
"$RUNNING/fake-running" &
SLEEPER=$!
sleep 1
D8="$WORK/dest8"
mkdir -p "$D8"
check "running app is refused" refused run_install "$REL1" "$D8"
check "running app: nothing installed" is_empty "$D8"
check "running app: the process was not killed" kill -0 "$SLEEPER"
kill "$SLEEPER" 2>/dev/null || true
wait "$SLEEPER" 2>/dev/null || true

# 9. Intel Mac (fake uname and sysctl first in PATH)
FAKEBIN="$WORK/fakebin"
mkdir -p "$FAKEBIN"
printf '#!/bin/sh\nif [ "${1:-}" = "-m" ]; then echo x86_64; else /usr/bin/uname "$@"; fi\n' >"$FAKEBIN/uname"
printf '#!/bin/sh\necho 0\n' >"$FAKEBIN/sysctl"
chmod +x "$FAKEBIN/uname" "$FAKEBIN/sysctl"
D9="$WORK/dest9"
mkdir -p "$D9"
check "Intel Mac is refused" refused run_install "$REL1" "$D9" PATH="$FAKEBIN:$PATH"
check "Intel Mac: nothing installed" is_empty "$D9"

# 10. Version from DOPPEL_VERSION (with and without the v) must match the files
check "DOPPEL_VERSION=v1.0.0 works" run_install "$REL1" "$WORK/dest10" DOPPEL_VERSION=v1.0.0
check "DOPPEL_VERSION=1.0.0 works" run_install "$REL1" "$WORK/dest11" DOPPEL_VERSION=1.0.0
check "DOPPEL_VERSION with no files is refused" refused run_install "$REL1" "$WORK/dest12" DOPPEL_VERSION=v9.9.9
check "a malformed DOPPEL_VERSION is refused" refused run_install "$REL1" "$WORK/dest13" "DOPPEL_VERSION=v1.0.0/../x"

echo
echo "${pass} passed, ${fail} failed"
[ "$fail" = "0" ]
