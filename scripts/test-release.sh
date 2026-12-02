#!/usr/bin/env bash
# Tests scripts/release-plan.sh and scripts/release-publish.sh against a stubbed `gh` (a script first in PATH that
# keeps the state of a fake GitHub repository in a temporary folder). Nothing is sent to GitHub.
# Usage: bash scripts/test-release.sh
set -euo pipefail

HERE="$(cd "$(dirname "$0")/.." && pwd)"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/doppel-release-test.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

BIN="$WORK/bin"
mkdir -p "$BIN"
cat >"$BIN/gh" <<'STUB'
#!/usr/bin/env bash
# Fake gh. State lives in $GH_STUB_DIR: published, drafts and stable (one tag per line), assets, log.
D="${GH_STUB_DIR:?}"
touch "$D/published" "$D/drafts" "$D/stable" "$D/assets" "$D/log"
printf '%s\n' "$*" >>"$D/log"
has() { grep -Fxq "$2" "$1"; }
case "$1 ${2:-}" in
  "api repos/"*)
    [ -z "${GH_STUB_API_FAIL:-}" ] || { echo "gh: Server Error (HTTP 500)" >&2; exit 1; }
    tag="${2##*/}"
    if has "$D/published" "$tag"; then echo false; exit 0; fi
    echo "gh: Not Found (HTTP 404)" >&2
    exit 1
    ;;
  "release list")
    case "$*" in
      *--exclude-drafts*) cat "$D/stable" ;;
      *)
        tag="$(printf '%s\n' "$*" | sed -n 's/.*select(\.tagName == "\([^"]*\)").*/\1/p')"
        if has "$D/drafts" "$tag"; then echo true; elif has "$D/published" "$tag"; then echo false; fi
        ;;
    esac
    ;;
  "release create")
    echo "$3" >>"$D/drafts"
    [ -z "${GH_STUB_PUBLISH_ON_CREATE:-}" ] || echo "$3" >>"$D/published" # another run published it meanwhile
    ;;
  "release edit")
    case "$*" in
      *--draft=false*)
        grep -Fxv "$3" "$D/drafts" >"$D/drafts.new" || true
        mv "$D/drafts.new" "$D/drafts"
        echo "$3" >>"$D/published"
        ;;
    esac
    ;;
  "release upload")
    shift 3
    for a in "$@"; do case "$a" in --*) ;; *) basename "$a" >>"$D/assets" ;; esac; done
    ;;
  "release view")
    case "$*" in
      *assets*)
        if [ -n "${GH_STUB_DROP_ASSET:-}" ]; then head -n 1 "$D/assets"; else cat "$D/assets"; fi
        ;;
      *) echo "$3 draft=false" ;;
    esac
    ;;
  *)
    echo "stub gh: unexpected call: $*" >&2
    exit 99
    ;;
esac
STUB
chmod +x "$BIN/gh"

pass=0
fail=0
ok() { pass=$((pass + 1)); printf '  ok   %s\n' "$1"; }
bad() { fail=$((fail + 1)); printf '  FAIL %s\n' "$1"; }
check() { # check <description> <command...>
  desc="$1"
  shift
  if "$@" >/dev/null 2>&1; then ok "$desc"; else bad "$desc"; fi
}

# A fresh fake repository: scenario <published tags> <draft tags> <stable tags>, each a space-separated list.
new_state() {
  STATE_DIR="$(mktemp -d "$WORK/state.XXXXXX")"
  : >"$STATE_DIR/log"
  printf '%s' "${1:-}" | tr ' ' '\n' | sed '/^$/d' >"$STATE_DIR/published"
  printf '%s' "${2:-}" | tr ' ' '\n' | sed '/^$/d' >"$STATE_DIR/drafts"
  printf '%s' "${3:-}" | tr ' ' '\n' | sed '/^$/d' >"$STATE_DIR/stable"
  : >"$STATE_DIR/assets"
  export GH_STUB_DIR="$STATE_DIR"
}
mutations() { grep -cE '^release (create|edit|upload) ' "$STATE_DIR/log" || true; }
logged() { grep -qE -- "$1" "$STATE_DIR/log"; }
not_logged() { ! logged "$1"; }

FILES="$WORK/files"
mkdir -p "$FILES"
printf 'zip' >"$FILES/Doppel-for-Claude_9.9.9_aarch64.app.zip"
printf 'sums' >"$FILES/SHA256SUMS.txt"
printf 'notes' >"$WORK/notes.md"

# publish <tag> [env...]: runs release-publish.sh with the stub and the fake files.
publish() {
  tag="$1"
  shift
  env PATH="$BIN:$PATH" GH_REPO=example/repo GH_TOKEN=unused TAG="$tag" SHA=0123456789abcdef0123456789abcdef01234567 \
    FILES_DIR="$FILES" NOTES_FILE="$WORK/notes.md" "$@" bash "$HERE/scripts/release-publish.sh"
}

echo "release-publish.sh"
echo "bash -n"
for f in release-lib.sh release-plan.sh release-publish.sh test-release.sh; do
  check "bash -n $f" bash -n "$HERE/scripts/$f"
done

# 1. Already published: no mutation at all (the re-run of an old run must not upload older files).
new_state "v0.1.0" "" "v0.1.0"
check "published already: exits 0" publish v0.1.0
check "published already: nothing was created, edited or uploaded" test "$(mutations)" = "0"
out="$(publish v0.1.0 2>&1)"
check "published already: message" grep -q "already published" <<<"$out"

# 2. Nothing yet: create a draft, upload, publish as latest.
new_state "" "" ""
check "new stable release: succeeds" publish v0.1.0
check "new stable release: draft created for the commit" logged '^release create v0.1.0 --draft --target 0123456789abcdef'
check "new stable release: not a prerelease" logged '^release create .* --prerelease=false'
check "new stable release: files uploaded" logged '^release upload v0.1.0 .*Doppel-for-Claude_9.9.9_aarch64.app.zip'
check "new stable release: published as latest" logged '^release edit v0.1.0 --draft=false --prerelease=false --latest$'
check "new stable release: ends published" grep -Fxq v0.1.0 "$STATE_DIR/published"
check "new stable release: no generated notes when the changelog has a section" not_logged '--generate-notes'
new_state "" "" ""
check "generated notes when the changelog has no section" publish v0.1.0 HAS_SECTION=false
check "generated notes: flag passed" logged '^release create .*--generate-notes'

# 3. A draft left by a failed run: updated, not created again.
new_state "" "v0.1.0" ""
check "draft: succeeds" publish v0.1.0
check "draft: not created again" not_logged '^release create'
check "draft: updated with the commit" logged '^release edit v0.1.0 --target 0123456789abcdef'
check "draft: published" grep -Fxq v0.1.0 "$STATE_DIR/published"
check "draft: no longer a draft" test ! -s "$STATE_DIR/drafts"

# 4. A prerelease: prerelease true, never latest (even with no other release).
new_state "" "" ""
check "prerelease: succeeds" publish v0.2.0-rc.1
check "prerelease: created as a prerelease" logged '^release create v0.2.0-rc.1 .*--prerelease=true'
check "prerelease: published as a prerelease, not latest" logged '^release edit v0.2.0-rc.1 --draft=false --prerelease=true --latest=false$'
new_state "v0.1.0" "" "v0.1.0"
check "prerelease after a stable release: not latest" publish v0.2.0-rc.1
check "prerelease after a stable release: --latest=false" logged '^release edit v0.2.0-rc.1 --draft=false --prerelease=true --latest=false$'

# 5. An older stable version: published, but not marked latest.
new_state "v0.2.0" "" "v0.2.0"
check "older stable: succeeds" publish v0.1.1
check "older stable: not a prerelease" logged '^release edit v0.1.1 --draft=false --prerelease=false --latest=false$'
new_state "v0.1.0" "" "v0.1.0"
check "newer stable: latest" publish v0.1.1
check "newer stable: --latest" logged '^release edit v0.1.1 --draft=false --prerelease=false --latest$'

# 6. Another run publishes the tag while this one works: stop before the upload, change nothing else.
new_state "" "" ""
check "published meanwhile: exits 0" publish v0.1.0 GH_STUB_PUBLISH_ON_CREATE=1
check "published meanwhile: nothing uploaded" not_logged '^release upload'
check "published meanwhile: no publishing edit" not_logged '^release edit'

# 7. Fail closed.
new_state "" "" ""
if publish v0.1.0 GH_STUB_API_FAIL=1 >/dev/null 2>&1; then bad "API error: must fail"; else ok "API error: fails"; fi
check "API error: nothing was changed" test "$(mutations)" = "0"
new_state "" "" ""
if publish v0.1.0 GH_STUB_DROP_ASSET=1 >/dev/null 2>&1; then bad "missing asset: must fail"; else ok "missing asset: fails"; fi
check "missing asset: not published" test ! -s "$STATE_DIR/published"
check "missing asset: no publishing edit" not_logged '^release edit .*--draft=false'
if publish "v0.1.0/../x" >/dev/null 2>&1; then bad "bad tag: must fail"; else ok "bad tag: fails"; fi

echo
echo "release-plan.sh"
VERSION="$(node -p "require('$HERE/app/package.json').version")"
plan() { # plan <ref type> <ref name> <ref>
  : >"$WORK/output"
  env PATH="$BIN:$PATH" GH_REPO=example/repo GH_TOKEN=unused GITHUB_REF_TYPE="$1" GITHUB_REF_NAME="$2" GITHUB_REF="$3" \
    GITHUB_OUTPUT="$WORK/output" bash "$HERE/scripts/release-plan.sh"
}
out_has() { grep -Fxq "$1" "$WORK/output"; }

new_state "v${VERSION}" "" ""
check "plan, tag already published: succeeds" plan tag "v${VERSION}" "refs/tags/v${VERSION}"
check "plan, tag already published: nothing to build" out_has "build=false"
check "plan, tag already published: nothing to publish" out_has "publish=false"
new_state "" "v${VERSION}" ""
check "plan, draft left behind: succeeds" plan tag "v${VERSION}" "refs/tags/v${VERSION}"
check "plan, draft left behind: builds and publishes" out_has "publish=true"
new_state "" "" ""
check "plan, no release yet: builds and publishes" plan tag "v${VERSION}" "refs/tags/v${VERSION}"
check "plan, no release yet: publish=true" out_has "publish=true"
check "plan, no release yet: tag output" out_has "tag=v${VERSION}"
new_state "" "" ""
if plan tag "v0.0.0-wrong" "refs/tags/v0.0.0-wrong" >/dev/null 2>&1; then bad "plan, wrong tag: must fail"; else ok "plan, wrong tag: fails"; fi
new_state "v${VERSION}" "" ""
check "plan, dry run on a branch: succeeds" plan branch feature/x refs/heads/feature/x
check "plan, dry run: builds" out_has "build=true"
check "plan, dry run: never publishes" out_has "publish=false"
check "plan, dry run: does not ask GitHub" test ! -s "$STATE_DIR/log"
new_state "" "" ""
if GH_STUB_API_FAIL=1 plan tag "v${VERSION}" "refs/tags/v${VERSION}" >/dev/null 2>&1; then bad "plan, API error: must fail"; else ok "plan, API error: fails closed"; fi

echo
echo "${pass} passed, ${fail} failed"
[ "$fail" = "0" ]
