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
#
# "latest" and the tags are repository-wide, so two races are handled here. The workflow also runs every publish one
# at a time (one concurrency group for all of them), but the script does not rely on that:
# - "latest": after publishing a stable version, the highest published stable version is worked out again from a
#   fresh read and made "latest" (idempotent). The result is then checked and written again when another publish got
#   in between, so whichever publish finishes last converges to the right answer.
# - the tag: when it already exists in the remote repository (pushed by hand) GitHub ignores the release target, so
#   the release would point at another commit than the one the files were built from. The script stops, before
#   changing anything, unless the tag points at SHA. When the tag does not exist yet, it is created at SHA right
#   before publishing (never left to GitHub), and a tag that somebody else creates first is accepted only at SHA.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
# shellcheck source=scripts/release-lib.sh
. "$ROOT/scripts/release-lib.sh"

: "${TAG:?}" "${SHA:?}" "${FILES_DIR:?}" "${NOTES_FILE:?}" "${GH_REPO:?}"
printf '%s\n' "$SHA" | grep -Eq '^[0-9a-f]{40}$' || {
  echo "SHA must be a full 40-character commit id, got: ${SHA}" >&2
  exit 1
}
HAS_SECTION="${HAS_SECTION:-true}"
TITLE="Doppel for Claude ${TAG}"

shopt -s nullglob
FILES=("${FILES_DIR}"/*)
[ "${#FILES[@]}" -gt 0 ] || { echo "No files in ${FILES_DIR}." >&2; exit 1; }
# Every system's files must be there: a release that is published is never touched again.
EXPECTED=(
  "Doppel-for-Claude_${TAG#v}_aarch64.app.zip"
  "Doppel-for-Claude_${TAG#v}_aarch64.dmg"
  "Doppel-for-Claude_${TAG#v}_x64-setup.exe"
  "Doppel-for-Claude_${TAG#v}_arm64-setup.exe"
)
for name in "${EXPECTED[@]}" SHA256SUMS.txt; do
  [ -s "${FILES_DIR}/${name}" ] || { echo "Missing ${name} in ${FILES_DIR}." >&2; exit 1; }
done
for name in "${EXPECTED[@]}"; do
  [ "$(grep -Ec "^[0-9a-f]{64} [ *]${name//+/\\+}\$" "${FILES_DIR}/SHA256SUMS.txt")" = "1" ] || {
    echo "SHA256SUMS.txt must list ${name} exactly once." >&2
    exit 1
  }
done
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

# remote_tag_commit <tag>: prints the commit the tag points at in the remote repository (an annotated tag is followed
# to its commit), or `none` when there is no such tag. Uses the API, so it needs no checkout or history. Fails
# closed: any answer other than a clear 404 is an error.
remote_tag_commit() {
  local tag="$1" out type sha depth=0
  if ! out="$(gh api "repos/${GH_REPO}/git/ref/tags/${tag}" --jq '.object.type + " " + .object.sha' 2>&1)"; then
    case "$out" in
      *"HTTP 404"*)
        echo none
        return 0
        ;;
    esac
    echo "Could not look up the tag ${tag}: ${out}" >&2
    return 1
  fi
  while :; do
    type="${out%% *}"
    sha="${out#* }"
    printf '%s\n' "$sha" | grep -Eq '^[0-9a-f]{40}$' || {
      echo "Unexpected answer for the tag ${tag}: ${out}" >&2
      return 1
    }
    case "$type" in
      commit)
        echo "$sha"
        return 0
        ;;
      tag)
        # An annotated tag: follow it (a tag of a tag is possible, but not a long chain).
        depth=$((depth + 1))
        if [ "$depth" -gt 5 ]; then
          echo "The tag ${tag} points through too many tag objects." >&2
          return 1
        fi
        out="$(gh api "repos/${GH_REPO}/git/tags/${sha}" --jq '.object.type + " " + .object.sha' 2>&1)" || {
          echo "Could not look up the tag object ${sha} of ${tag}: ${out}" >&2
          return 1
        }
        ;;
      *)
        echo "The tag ${tag} points at a ${type}, not at a commit." >&2
        return 1
        ;;
    esac
  done
}

# Exits with an error, having changed nothing, when the tag already exists in the remote repository at another
# commit than SHA (GitHub would ignore the release target and publish files built from SHA on that other commit).
# Sets TAG_COMMIT to the commit of the tag, or `none`.
check_tag() { # check_tag <what is about to happen>
  TAG_COMMIT="$(remote_tag_commit "$TAG")" || exit 1
  if [ "$TAG_COMMIT" != "none" ] && [ "$TAG_COMMIT" != "$SHA" ]; then
    echo "The tag ${TAG} already exists and points at ${TAG_COMMIT}, but the files were built from ${SHA}. Refusing to $1." >&2
    echo "Delete or move the tag by hand if that is what you want, then run the workflow again." >&2
    exit 1
  fi
}

# Like check_tag, and when the tag is missing creates it at SHA, so that publishing the release uses this tag
# instead of creating one (a tag pushed at another commit between the check and the publish would otherwise win).
# If creating it fails because somebody else created it first (422), it is read again and accepted only when it is
# at SHA. Any other error stops the script.
ensure_tag() { # ensure_tag <what is about to happen>
  local out
  check_tag "$1"
  [ "$TAG_COMMIT" = "none" ] || return 0
  if out="$(gh api -X POST "repos/${GH_REPO}/git/refs" -f "ref=refs/tags/${TAG}" -f "sha=${SHA}" 2>&1)"; then
    return 0
  fi
  case "$out" in
    *"HTTP 422"*) ;;
    *)
      echo "Could not create the tag ${TAG} at ${SHA}: ${out}" >&2
      exit 1
      ;;
  esac
  check_tag "$1"
  if [ "$TAG_COMMIT" = "none" ]; then
    echo "Could not create the tag ${TAG} at ${SHA} and it does not exist: ${out}" >&2
    exit 1
  fi
}

# Prints the highest published stable version, from a fresh read of the published releases plus this release (in
# case the list is not up to date yet). The helper decides what a stable version is (scripts/release-tag-needed.mjs),
# the same one that decided how this release is marked.
highest_stable() {
  local stable highest
  stable="$(gh release list --limit 200 --exclude-drafts --exclude-pre-releases --json tagName --jq '.[].tagName')"
  highest="$(printf '%s\n%s\n' "$stable" "$TAG" | node "$ROOT/scripts/release-tag-needed.mjs" highest)"
  [ -n "$highest" ] || {
    echo "Could not work out the highest stable release." >&2
    exit 1
  }
  printf '%s\n' "$highest"
}

# Prints the tag of the release that GitHub calls "latest" (nothing when there is none). Fails closed.
latest_release() {
  local out
  if out="$(gh api "repos/${GH_REPO}/releases/latest" --jq '.tag_name' 2>&1)"; then
    printf '%s\n' "$out"
    return 0
  fi
  case "$out" in
    *"HTTP 404"*) return 0 ;;
  esac
  echo "Could not look up the latest release: ${out}" >&2
  return 1
}

# Makes the highest published stable version the "latest" release. Called after a stable release is published. The
# workflow runs publishes one at a time, but this does not rely on it: after writing, the result is checked against
# a fresh read, and written again when another publish got in between (the read of the releases and the write are
# not atomic). Editing a release that is already latest changes nothing.
converge_latest() {
  local attempt highest latest
  for attempt in 1 2 3; do
    highest="$(highest_stable)" || exit 1
    gh release edit "$highest" --latest
    highest="$(highest_stable)" || exit 1
    latest="$(latest_release)" || exit 1
    if [ "$latest" = "$highest" ]; then
      return 0
    fi
    echo "Latest is ${latest:-unset} but the highest stable release is ${highest} (attempt ${attempt}); setting it again." >&2
  done
  echo "Could not make the highest stable release (${highest}) the latest one." >&2
  exit 1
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
check_tag "create or update the draft"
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
ensure_tag "publish"
flags
if [ "$LATEST" = "true" ]; then
  gh release edit "$TAG" --draft=false "--prerelease=${PRERELEASE}" --latest
else
  gh release edit "$TAG" --draft=false "--prerelease=${PRERELEASE}" --latest=false
fi
# A prerelease never moves "latest", so there is nothing to put right after one.
[ "$PRERELEASE" = "true" ] || converge_latest
gh release view "$TAG" --json tagName,isDraft,isPrerelease,url --jq '"\(.tagName) draft=\(.isDraft) prerelease=\(.isPrerelease) \(.url)"'
