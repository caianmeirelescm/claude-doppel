#!/usr/bin/env bash
# The `plan` job of the Release workflow: works out the tag and whether to build and publish.
# Reads GITHUB_REF_TYPE, GITHUB_REF_NAME and GITHUB_REF, and writes build/publish/tag/version to GITHUB_OUTPUT.
# Needs `gh` with GH_TOKEN and GH_REPO, and the full git history with its tags (for release-tag-needed.mjs).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
# shellcheck source=scripts/release-lib.sh
. "$ROOT/scripts/release-lib.sh"

node scripts/check-versions.mjs
VERSION="$(node -p "require('./app/package.json').version")"
BUILD=false
PUBLISH=false
TAG=""

if [ "${GITHUB_REF_TYPE:-}" = "tag" ]; then
  # A tag pushed by hand. It must be the tag of this version.
  if [ "${GITHUB_REF_NAME}" != "v${VERSION}" ]; then
    echo "The tag ${GITHUB_REF_NAME} does not match the version ${VERSION} (expected v${VERSION})." >&2
    exit 1
  fi
  TAG="${GITHUB_REF_NAME}"
elif [ "${GITHUB_REF:-}" = "refs/heads/main" ]; then
  # main: a release is due when the version has no tag yet.
  TAG="$(node scripts/release-tag-needed.mjs)"
else
  # workflow_dispatch on another branch: build and upload a workflow artifact, never publish.
  BUILD=true
  TAG="v${VERSION}"
  echo "Dry run on ${GITHUB_REF_NAME:-this ref}: nothing will be published."
fi

if [ -n "${TAG}" ] && [ "${BUILD}" = "false" ]; then
  # Assigned on its own line so that an error stops the script (a failure inside `if [ "$(...)" ]` would not).
  STATE="$(release_state "${TAG}")"
  if [ "${STATE}" = "published" ]; then
    echo "${TAG} is already published. Nothing to do."
  else
    # No release yet, or a draft left by a failed run: build it. The publish job checks again before it changes
    # anything, because this answer can be stale by then (a re-run of an old run, or a second run).
    BUILD=true
    PUBLISH=true
  fi
elif [ -z "${TAG}" ]; then
  echo "v${VERSION} already has a tag. Nothing to release."
fi

{
  echo "build=${BUILD}"
  echo "publish=${PUBLISH}"
  echo "tag=${TAG}"
  echo "version=${VERSION}"
} >>"${GITHUB_OUTPUT:-/dev/stdout}"
echo "build=${BUILD} publish=${PUBLISH} tag=${TAG:-none} version=${VERSION}"
