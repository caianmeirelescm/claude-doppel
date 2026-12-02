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
# Two races are handled here, because the publish lock of the workflow is per tag while "latest" and the tags are
# repository-wide:
# - "latest": after publishing a stable version, the highest published stable version is worked out again from a
#   fresh read and made "latest" (idempotent), so whichever of several parallel publishes finishes last converges
#   to the right answer.
# - the tag: when it already exists in the remote repository (pushed by hand) GitHub ignores the release target, so
#   the release would point at another commit than the one the files were built from. The script stops, before
#   changing anything, unless the tag points at SHA.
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
check_tag() { # check_tag <what is about to happen>
  local commit
  commit="$(remote_tag_commit "$TAG")" || exit 1
  if [ "$commit" != "none" ] && [ "$commit" != "$SHA" ]; then
    echo "The tag ${TAG} already exists and points at ${commit}, but the files were built from ${SHA}. Refusing to $1." >&2
    echo "Delete or move the tag by hand if that is what you want, then run the workflow again." >&2
    exit 1
  fi
}

# Makes the highest published stable version the "latest" release. Called after a stable release is published, from a
# fresh read of the published releases (this one is added in case the list is not up to date yet), so it fixes what
# a parallel publish of another version did in the meantime. Editing a release that is already latest changes nothing.
converge_latest() {
  local stable highest
  stable="$(gh release list --limit 200 --exclude-drafts --exclude-pre-releases --json tagName --jq '.[].tagName')"
  highest="$(printf '%s\n%s\n' "$stable" "$TAG" | node "$ROOT/scripts/release-tag-needed.mjs" highest)"
  printf '%s\n' "$highest" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$' || {
    echo "Could not work out the highest stable release: ${highest}" >&2
    exit 1
  }
  gh release edit "$highest" --latest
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
check_tag "publish"
flags
if [ "$LATEST" = "true" ]; then
  gh release edit "$TAG" --draft=false "--prerelease=${PRERELEASE}" --latest
else
  gh release edit "$TAG" --draft=false "--prerelease=${PRERELEASE}" --latest=false
fi
# A prerelease never moves "latest", so there is nothing to put right after one.
[ "$PRERELEASE" = "true" ] || converge_latest
gh release view "$TAG" --json tagName,isDraft,isPrerelease,url --jq '"\(.tagName) draft=\(.isDraft) prerelease=\(.isPrerelease) \(.url)"'
