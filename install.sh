#!/usr/bin/env bash
# Installs "Doppel for Claude" from the latest GitHub release.
#
#   curl -fsSL https://raw.githubusercontent.com/caianmeirelescm/claude-doppel/main/install.sh | bash
#
# What it does:
#   1. Looks up the latest release (or the one in DOPPEL_VERSION) on GitHub.
#   2. Downloads the zip of the app and SHA256SUMS.txt with curl into a temporary folder.
#   3. Verifies the SHA-256 checksum of the zip. Any mismatch stops the installation (nothing is installed).
#   4. Takes a lock in the destination folder (two installers cannot swap the app at the same time), then refuses
#      to continue if Doppel for Claude is running (it never quits or kills anything).
#   5. Unpacks the app, checks its bundle identifier and code signature, and copies it to /Applications
#      (or ~/Applications when /Applications is not writable by you). No sudo is used.
#
# Why this avoids the Gatekeeper prompt: macOS marks files downloaded by a *browser* with the
# com.apple.quarantine attribute, and that mark is what makes Gatekeeper block an app that is not notarized.
# `curl` does not set the attribute, so an app installed by this script opens normally. The release is still
# ad-hoc signed and not notarized, and the checksum only protects against a corrupt or truncated download
# (it comes from the same release as the zip). Read this script before you run it; it is short.
#
# Environment variables (all optional):
#   DOPPEL_VERSION      Version to install, for example v0.1.0 (default: the latest stable release; GitHub's
#                       "latest" never points at a prerelease, so pin one here, for example v0.2.0-rc.1).
#   DOPPEL_INSTALL_DIR  Folder to install into (default: /Applications, or ~/Applications if not writable).
#   DOPPEL_LOCK_WAIT    Seconds to wait for another installer that holds the lock (default: 5).
#   DOPPEL_RELEASE_DIR  For testing only: a local folder with the zip and SHA256SUMS.txt, used instead of
#                       downloading from GitHub.
#
# Only an existing "Doppel for Claude.app" whose CFBundleIdentifier is io.github.caianmeirelescm.doppel is
# replaced. Anything else with that name is left alone and the script stops.
#
# Lock: the folder "<destination>/.doppel-install.lock" exists while an installer runs (created with an atomic
# mkdir, removed when it ends, also on Ctrl-C). If a previous run was killed hard and left it behind, and no other
# installer is running, remove that folder yourself.

set -euo pipefail

REPO="caianmeirelescm/claude-doppel"
APP_NAME="Doppel for Claude"
APP_BUNDLE="${APP_NAME}.app"
BUNDLE_ID="io.github.caianmeirelescm.doppel"
README_URL="https://github.com/${REPO}#readme"

say() { printf '%s\n' "$*"; }
die() {
  printf 'Error: %s\n' "$*" >&2
  exit 1
}

TMP_DIR=""
STAGE_DIR=""
OLD_ASIDE=""
DEST=""
LOCK_DIR="" # set only once this run owns the lock, so a lock held by another installer is never removed

cleanup() {
  status=$?
  keep_stage=""
  # If the swap was interrupted after the old app was moved aside and before the new one was in place, put it back.
  if [ -n "$OLD_ASIDE" ] && [ -d "$OLD_ASIDE" ]; then
    if [ -n "$DEST" ] && [ ! -e "$DEST" ] && [ ! -L "$DEST" ] && mv "$OLD_ASIDE" "$DEST" 2>/dev/null; then
      OLD_ASIDE=""
    else
      # Something else is at the destination now: never delete the old app, leave it where it is.
      printf 'Could not restore the previous app; it is at: %s\n' "$OLD_ASIDE" >&2
      keep_stage=1
    fi
  fi
  if [ -z "$keep_stage" ] && [ -n "$STAGE_DIR" ] && [ -d "$STAGE_DIR" ]; then
    rm -rf "$STAGE_DIR"
  fi
  if [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
  if [ -n "$LOCK_DIR" ]; then
    rmdir "$LOCK_DIR" 2>/dev/null || true # the lock folder is always empty
  fi
  exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP

# ---------------------------------------------------------------------------------------------------------------
# Platform checks
# ---------------------------------------------------------------------------------------------------------------

[ "$(uname -s)" = "Darwin" ] || die "Doppel for Claude runs on macOS only. See ${README_URL} for the roadmap."

arch="$(uname -m)"
if [ "$arch" != "arm64" ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = "1" ]; then
  arch="arm64" # a shell running under Rosetta on an Apple Silicon Mac
fi
if [ "$arch" != "arm64" ]; then
  die "The prebuilt app is for Apple Silicon only. Intel Macs: build from source (${README_URL})."
fi

for tool in curl shasum ditto codesign awk sed grep; do
  command -v "$tool" >/dev/null 2>&1 || die "Required tool not found: ${tool}"
done
PLIST_BUDDY="/usr/libexec/PlistBuddy"
[ -x "$PLIST_BUDDY" ] || die "Required tool not found: ${PLIST_BUDDY}"

bundle_id_of() { # path to an .app -> its CFBundleIdentifier (empty if unreadable)
  "$PLIST_BUDDY" -c 'Print :CFBundleIdentifier' "$1/Contents/Info.plist" 2>/dev/null || true
}

# ---------------------------------------------------------------------------------------------------------------
# Which version
# ---------------------------------------------------------------------------------------------------------------

TAG_RE='^v[0-9]+\.[0-9]+\.[0-9]+([.+-][0-9A-Za-z.+-]*)?$'

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/doppel-install.XXXXXX")"
[ -d "$TMP_DIR" ] || die "Could not create a temporary folder."

tag="${DOPPEL_VERSION:-}"
if [ -n "$tag" ]; then
  case "$tag" in v*) ;; *) tag="v${tag}" ;; esac
elif [ -n "${DOPPEL_RELEASE_DIR:-}" ]; then
  # Test mode without a version: take it from the only app zip in the folder.
  found="$(find "${DOPPEL_RELEASE_DIR}" -maxdepth 1 -name 'Doppel-for-Claude_*_aarch64.app.zip' | head -n 2)"
  [ -n "$found" ] && [ "$(printf '%s\n' "$found" | wc -l | tr -d ' ')" = "1" ] ||
    die "DOPPEL_RELEASE_DIR must contain exactly one Doppel-for-Claude_<version>_aarch64.app.zip (or set DOPPEL_VERSION)."
  tag="$(basename "$found" | sed -n 's/^Doppel-for-Claude_\(.*\)_aarch64\.app\.zip$/v\1/p')"
else
  say "Looking up the latest release..."
  api="https://api.github.com/repos/${REPO}/releases/latest"
  json="$(curl -fsSL --proto '=https' --tlsv1.2 --retry 2 -H 'Accept: application/vnd.github+json' "$api")" ||
    die "Could not read ${api}. Check your connection (GitHub limits anonymous API calls), or set DOPPEL_VERSION=v<version>."
  tag="$(printf '%s\n' "$json" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
  [ -n "$tag" ] || die "The latest release has no version tag."
fi
printf '%s\n' "$tag" | grep -Eq "$TAG_RE" || die "Not a valid version tag: ${tag}"
version="${tag#v}"

asset="Doppel-for-Claude_${version}_aarch64.app.zip"
sums="SHA256SUMS.txt"

# ---------------------------------------------------------------------------------------------------------------
# Download (or copy, in test mode) and verify
# ---------------------------------------------------------------------------------------------------------------

if [ -n "${DOPPEL_RELEASE_DIR:-}" ]; then
  say "Test mode: using the files in ${DOPPEL_RELEASE_DIR} instead of GitHub."
  [ -f "${DOPPEL_RELEASE_DIR}/${asset}" ] || die "Missing ${DOPPEL_RELEASE_DIR}/${asset}"
  [ -f "${DOPPEL_RELEASE_DIR}/${sums}" ] || die "Missing ${DOPPEL_RELEASE_DIR}/${sums}"
  cp "${DOPPEL_RELEASE_DIR}/${asset}" "${TMP_DIR}/${asset}"
  cp "${DOPPEL_RELEASE_DIR}/${sums}" "${TMP_DIR}/${sums}"
else
  base="https://github.com/${REPO}/releases/download/${tag}"
  say "Downloading ${APP_NAME} ${tag}..."
  curl -fsSL --proto '=https' --tlsv1.2 --retry 2 -o "${TMP_DIR}/${asset}" "${base}/${asset}" ||
    die "Could not download ${base}/${asset}. Does the release ${tag} exist and have this file?"
  curl -fsSL --proto '=https' --tlsv1.2 --retry 2 -o "${TMP_DIR}/${sums}" "${base}/${sums}" ||
    die "Could not download ${base}/${sums}."
fi

say "Verifying the SHA-256 checksum..."
# Keep only the line for our file, so other files listed in SHA256SUMS.txt do not matter. Fail closed when it is
# missing, listed twice or malformed.
expected_lines="$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1 }' "${TMP_DIR}/${sums}")"
[ -n "$expected_lines" ] || die "${sums} has no entry for ${asset}. Nothing was installed."
[ "$(printf '%s\n' "$expected_lines" | wc -l | tr -d ' ')" = "1" ] || die "${sums} lists ${asset} more than once. Nothing was installed."
printf '%s\n' "$expected_lines" | grep -Eq '^[0-9a-fA-F]{64}$' || die "${sums} has a malformed entry for ${asset}. Nothing was installed."
printf '%s  %s\n' "$expected_lines" "$asset" >"${TMP_DIR}/check.txt"
(cd "$TMP_DIR" && shasum -a 256 -c check.txt >/dev/null 2>&1) ||
  die "The checksum of ${asset} does not match ${sums}. The download is corrupt or was modified. Nothing was installed."
say "Checksum OK."

# ---------------------------------------------------------------------------------------------------------------
# Where to install
# ---------------------------------------------------------------------------------------------------------------

if [ -n "${DOPPEL_INSTALL_DIR:-}" ]; then
  install_dir="${DOPPEL_INSTALL_DIR}"
  mkdir -p "$install_dir" 2>/dev/null || true
elif [ -d "/Applications" ] && [ -w "/Applications" ]; then
  install_dir="/Applications"
else
  install_dir="${HOME}/Applications"
  mkdir -p "$install_dir" || die "Could not create ${install_dir}."
fi
[ -d "$install_dir" ] && [ -w "$install_dir" ] || die "Cannot write to ${install_dir}. Set DOPPEL_INSTALL_DIR to a folder you own."
install_dir="$(cd "$install_dir" && pwd -P)"
DEST="${install_dir}/${APP_BUNDLE}"

# ---------------------------------------------------------------------------------------------------------------
# Lock the destination, then check everything the swap depends on while holding it
# ---------------------------------------------------------------------------------------------------------------

# mkdir is atomic: exactly one installer creates the folder. The lock covers the running check, the ownership check
# and the swap, so two installers can never both see an empty destination and nest one bundle inside the other.
lock_wait="${DOPPEL_LOCK_WAIT:-5}"
case "$lock_wait" in '' | *[!0-9]*) die "DOPPEL_LOCK_WAIT must be a whole number of seconds." ;; esac
lock_path="${install_dir}/.doppel-install.lock"
waited=0
until mkdir "$lock_path" 2>/dev/null; do
  if [ "$waited" -ge "$lock_wait" ]; then
    die "Another installer is using ${install_dir} (${lock_path} exists). Wait for it to finish and run this again. If no installer is running (a previous run was killed), remove that folder and try again. Nothing was changed."
  fi
  [ "$waited" -gt 0 ] || say "Another installer is running in ${install_dir}; waiting for it..."
  sleep 1
  waited=$((waited + 1))
done
LOCK_DIR="$lock_path"

if pgrep -f "${APP_BUNDLE}/Contents/MacOS/" >/dev/null 2>&1; then
  die "${APP_NAME} is running. Quit it (Doppel for Claude > Quit) and run this installer again. Nothing was changed."
fi

if [ -L "$DEST" ]; then
  die "${DEST} is a symbolic link. Remove it yourself if you want to install here. Nothing was changed."
fi
if [ -e "$DEST" ]; then
  existing_id="$(bundle_id_of "$DEST")"
  if [ "$existing_id" != "$BUNDLE_ID" ]; then
    die "${DEST} exists but is not Doppel for Claude (bundle identifier '${existing_id:-unknown}'). Nothing was changed."
  fi
fi

# ---------------------------------------------------------------------------------------------------------------
# Unpack in a staging folder next to the destination (same volume, so the swap is a rename), then check it
# ---------------------------------------------------------------------------------------------------------------

STAGE_DIR="$(mktemp -d "${install_dir}/.doppel-install.XXXXXX")" || die "Could not create a staging folder in ${install_dir}."
say "Unpacking..."
ditto -x -k "${TMP_DIR}/${asset}" "$STAGE_DIR" || die "Could not unpack ${asset}."

entries="$(find "$STAGE_DIR" -mindepth 1 -maxdepth 1 | wc -l | tr -d ' ')"
NEW_APP="${STAGE_DIR}/${APP_BUNDLE}"
[ "$entries" = "1" ] && [ -d "$NEW_APP" ] && [ ! -L "$NEW_APP" ] || die "The zip does not contain just ${APP_BUNDLE}. Nothing was installed."
[ "$(bundle_id_of "$NEW_APP")" = "$BUNDLE_ID" ] || die "The unpacked app has an unexpected bundle identifier. Nothing was installed."
codesign --verify --deep --strict "$NEW_APP" >/dev/null 2>&1 || die "The code signature of the unpacked app is not valid. Nothing was installed."

# curl and ditto do not set the quarantine attribute, so this normally does nothing. If something else did (for
# example a proxy or a security tool), remove it from this freshly unpacked app only.
if xattr -p com.apple.quarantine "$NEW_APP" >/dev/null 2>&1; then
  xattr -dr com.apple.quarantine "$NEW_APP"
fi

# ---------------------------------------------------------------------------------------------------------------
# Swap
# ---------------------------------------------------------------------------------------------------------------

# The ownership check above was done before the unpacking, so look again right before the swap: if the target
# changed meanwhile (not through another installer, which the lock keeps out), stop instead of replacing it.
if [ -L "$DEST" ]; then
  die "${DEST} became a symbolic link. Nothing was changed."
fi
if [ -e "$DEST" ]; then
  [ "$(bundle_id_of "$DEST")" = "$BUNDLE_ID" ] || die "${DEST} changed and is no longer Doppel for Claude. Nothing was changed."
  say "Replacing the existing ${APP_BUNDLE}..."
  OLD_ASIDE="${STAGE_DIR}/previous.app"
  mv "$DEST" "$OLD_ASIDE" || die "Could not move the existing app aside. Nothing was changed."
fi
# `mv -n` never replaces anything, and the destination is the folder (not the app path), so a bundle that appeared
# at DEST in the meantime is never entered: `mv app existing-app` would put the new bundle inside the old one.
# If the new app is still in the staging folder afterwards, nothing was moved.
mv -n "$NEW_APP" "${install_dir}/" 2>/dev/null || true
if [ -e "$NEW_APP" ]; then
  die "Could not move the new app into ${install_dir} (something appeared at ${DEST}). The existing app was left in place."
fi
if [ -n "$OLD_ASIDE" ]; then
  # Only the verified old Doppel bundle that was moved aside above is removed.
  rm -rf "$OLD_ASIDE"
  OLD_ASIDE=""
fi

installed_version="$("$PLIST_BUDDY" -c 'Print :CFBundleShortVersionString' "$DEST/Contents/Info.plist" 2>/dev/null || true)"

say ""
say "Installed ${APP_NAME} ${installed_version:-$version} to ${DEST}"
say ""
say "Next steps:"
say "  1. Open ${APP_NAME} from ${install_dir} (or run: open \"${DEST}\")."
say "  2. Optional: in the app, go to Settings > Terminal command to install the 'doppel' command."
say "  3. Doppel needs the official Claude Desktop app: https://claude.ai/download"
