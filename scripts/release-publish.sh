#!/usr/bin/env bash
# The publishing half of the Release workflow: creates (or updates) the draft release, uploads the files, checks
# them and publishes. It never touches a published release: the state of the exact tag is read again right before
# every step that changes something, because a re-run of an old workflow run can arrive after another run has
# already published the same version (and would otherwise upload older files over it).
#
# Environment: TAG (v<version>), SHA (the commit to tag), FILES_DIR (the files to upload), NOTES_FILE,
# HAS_SECTION (`true` when NOTES_FILE already has the "what is new" text, otherwise GitHub appends generated
# notes), GH_REPO and GH_TOKEN. Needs `gh` and `node`.
#
# Marks the release as a prerelease when the version has a suffix (`0.2.0-rc.1`), and as "latest" only when it is a
# stable version greater than every published stable release (scripts/release-tag-needed.mjs, `flags`).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=scripts/release-lib.sh
. "$ROOT/scripts/release-lib.sh"

: "${TAG:?}" "${SHA:?}" "${FILES_DIR:?}" "${NOTES_FILE:?}" "${GH_REPO:?}"
HAS_SECTION="${HAS_SECTION:-true}"
TITLE="Doppel for Claude ${TAG}"

shopt -s nullglob
FILES=("${FILES_DIR}"/*)
[ "${#FILES[@]}" -gt 0 ] || { echo "No files in ${FILES_DIR}." >&2; exit 1; }
[ -f "$NOTES_FILE" ] || { echo "Missing ${NOTES_FILE}." >&2; exit 1; }

STATE=""
PRERELEASE=""
LATEST=""

# Exits successfully, having changed nothing, when the release of this tag is already published.
guard() { # guard <what is about to happen>
  STATE="$(release_state "$TAG")"
  if [ "$STATE" = "published" ]; then
    echo "${TAG} is already published; skipping: $1. Nothing was changed by this run."
    exit 0
  fi
}

# Sets PRERELEASE and LATEST (true/false) from the version and the stable releases published right now.
flags() {
  local stable out
  stable="$(gh release list --limit 200 --exclude-drafts --exclude-pre-releases --json tagName --jq '.[].tagName')"
  out="$(printf '%s\n' "$stable" | node "$ROOT/scripts/release-tag-needed.mjs" flags "$TAG")"
  PRERELEASE="$(printf '%s\n' "$out" | sed -n 's/^prerelease=//p')"
  LATEST="$(printf '%s\n' "$out" | sed -n 's/^latest=//p')"
  case "${PRERELEASE}/${LATEST}" in
    true/false | false/true | false/false) ;;
    *)
      echo "Could not work out the release flags: ${out}" >&2
      exit 1
      ;;
  esac
}

# 1. The draft: created, or updated when a failed run left one.
guard "create or update the draft"
flags
if [ "$STATE" = "none" ]; then
  args=(release create "$TAG" --draft --target "$SHA" --title "$TITLE" --notes-file "$NOTES_FILE" "--prerelease=${PRERELEASE}")
  [ "$HAS_SECTION" = "true" ] || args+=(--generate-notes)
  gh "${args[@]}"
else
  gh release edit "$TAG" --target "$SHA" --title "$TITLE" --notes-file "$NOTES_FILE" "--prerelease=${PRERELEASE}"
fi

# 2. The files. Only a draft can get here; --clobber replaces what a failed earlier run of this job left on it.
guard "upload the files"
gh release upload "$TAG" "${FILES[@]}" --clobber

# 3. Every file is on the draft.
assets="$(gh release view "$TAG" --json assets --jq '.assets[].name')"
for f in "${FILES[@]}"; do
  name="$(basename "$f")"
  printf '%s\n' "$assets" | grep -Fxq "$name" || {
    echo "Missing asset ${name} on the draft." >&2
    exit 1
  }
done

# 4. Publish. The "latest" decision is made here, from the releases as they are now.
guard "publish"
[ "$STATE" = "draft" ] || {
  echo "Expected a draft of ${TAG} but found: ${STATE}." >&2
  exit 1
}
flags
if [ "$LATEST" = "true" ]; then
  gh release edit "$TAG" --draft=false "--prerelease=${PRERELEASE}" --latest
else
  gh release edit "$TAG" --draft=false "--prerelease=${PRERELEASE}" --latest=false
fi
gh release view "$TAG" --json tagName,isDraft,isPrerelease,url --jq '"\(.tagName) draft=\(.isDraft) prerelease=\(.isPrerelease) \(.url)"'
