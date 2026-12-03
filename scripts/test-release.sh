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
# Fake gh. State lives in $GH_STUB_DIR: published, drafts and stable (one tag per line), assets, log, latest (the
# tag GitHub would call "latest"), remote_tags ("<tag> <commit|tag> <sha>") and tag_objects ("<tag object sha>
# <commit sha>") for the tags that exist in the remote repository.
D="${GH_STUB_DIR:?}"
touch "$D/published" "$D/drafts" "$D/stable" "$D/assets" "$D/log" "$D/latest" "$D/remote_tags" "$D/tag_objects"
printf '%s\n' "$*" >>"$D/log"
has() { grep -Fxq "$2" "$1"; }
case "$1 ${2:-}" in
  "api repos/"*)
    [ -z "${GH_STUB_API_FAIL:-}" ] || { echo "gh: Server Error (HTTP 500)" >&2; exit 1; }
    case "$2" in
      */git/ref/tags/*)
        [ -z "${GH_STUB_TAGREF_FAIL:-}" ] || { echo "gh: Server Error (HTTP 500)" >&2; exit 1; }
        row="$(awk -v t="${2##*/git/ref/tags/}" '$1 == t { print $2, $3 }' "$D/remote_tags" | head -n 1)"
        [ -n "$row" ] || { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
        echo "$row"
        exit 0
        ;;
      */releases/latest)
        [ -s "$D/latest" ] || { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
        cat "$D/latest"
        exit 0
        ;;
      */git/tags/*)
        row="$(awk -v t="${2##*/git/tags/}" '$1 == t { print "commit", $2 }' "$D/tag_objects" | head -n 1)"
        [ -n "$row" ] || { echo "gh: Not Found (HTTP 404)" >&2; exit 1; }
        echo "$row"
        exit 0
        ;;
    esac
    tag="${2##*/}"
    if has "$D/published" "$tag"; then echo false; exit 0; fi
    echo "gh: Not Found (HTTP 404)" >&2
    exit 1
    ;;
  "api -X")
    # gh api -X POST repos/<repo>/git/refs -f ref=refs/tags/<tag> -f sha=<sha>: creates a tag ref.
    [ -z "${GH_STUB_API_FAIL:-}" ] || { echo "gh: Server Error (HTTP 500)" >&2; exit 1; }
    [ -z "${GH_STUB_POST_FAIL:-}" ] || { echo "gh: Server Error (HTTP 500)" >&2; exit 1; }
    ref=""
    sha=""
    for a in "$@"; do
      case "$a" in ref=refs/tags/*) ref="${a#ref=refs/tags/}" ;; sha=*) sha="${a#sha=}" ;; esac
    done
    if grep -q "^${ref} " "$D/remote_tags"; then echo "gh: Reference already exists (HTTP 422)" >&2; exit 1; fi
    if [ -n "${GH_STUB_POST_RACE:-}" ]; then
      # GH_STUB_POST_RACE="<lightweight|annotated|none> <commit>": someone else pushes the tag right before this
      # request, which then fails with a 422.
      set -- ${GH_STUB_POST_RACE}
      case "$1" in
        lightweight) echo "$ref commit $2" >>"$D/remote_tags" ;;
        annotated)
          echo "$ref tag aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" >>"$D/remote_tags"
          echo "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa $2" >>"$D/tag_objects"
          ;;
      esac
      echo "gh: Reference already exists (HTTP 422)" >&2
      exit 1
    fi
    echo "$ref commit $sha" >>"$D/remote_tags"
    echo "{}"
    ;;
  "release list")
    case "$*" in
      *--exclude-drafts*)
        # GH_STUB_STALE_READS=<n>: the first n reads of the stable list answer with $D/stable_stale (a parallel
        # publish that has not seen a release published a moment ago).
        n="$(cat "$D/stale_reads" 2>/dev/null || echo 0)"
        if [ "${GH_STUB_STALE_READS:-0}" -gt "$n" ]; then
          echo $((n + 1)) >"$D/stale_reads"
          cat "$D/stable_stale"
        else
          cat "$D/stable"
        fi
        ;;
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
        case "$*" in *--prerelease=false*) echo "$3" >>"$D/stable" ;; esac
        # Publishing creates the tag when it is missing, at the release target.
        grep -q "^$3 " "$D/remote_tags" || echo "$3 commit 0123456789abcdef0123456789abcdef01234567" >>"$D/remote_tags"
        ;;
    esac
    # --latest (not --latest=false) makes this release the latest one.
    case " $* " in
      *" --latest "*)
        # GH_STUB_RACE_CMD: a script that runs (once) right before the GH_STUB_RACE_NTH-th "--latest" edit of
        # GH_STUB_RACE_TAG, to interleave another publish between this job's last read and its write.
        if [ -n "${GH_STUB_RACE_CMD:-}" ] && [ "$3" = "${GH_STUB_RACE_TAG:-}" ]; then
          n=$(($(cat "$D/race_n" 2>/dev/null || echo 0) + 1))
          echo "$n" >"$D/race_n"
          if [ "$n" = "${GH_STUB_RACE_NTH:-1}" ]; then
            GH_STUB_RACE_CMD="" bash "$GH_STUB_RACE_CMD" >/dev/null 2>&1 || echo "stub gh: the interleaved publish failed" >&2
          fi
        fi
        echo "$3" >"$D/latest"
        ;;
    esac
    ;;
  "release upload")
    [ -z "${GH_STUB_PUSH_TAG_ON_UPLOAD:-}" ] || echo "$3 commit ${GH_STUB_PUSH_TAG_ON_UPLOAD}" >>"$D/remote_tags"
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
  printf '%s\n' "${1:-}" | tr ' ' '\n' | sed '/^$/d' >"$STATE_DIR/published"
  printf '%s\n' "${2:-}" | tr ' ' '\n' | sed '/^$/d' >"$STATE_DIR/drafts"
  printf '%s\n' "${3:-}" | tr ' ' '\n' | sed '/^$/d' >"$STATE_DIR/stable"
  : >"$STATE_DIR/assets"
  : >"$STATE_DIR/latest"
  : >"$STATE_DIR/remote_tags"
  : >"$STATE_DIR/tag_objects"
  export GH_STUB_DIR="$STATE_DIR"
}
# set_remote_tag <tag> <lightweight|annotated> <commit>: the tag already exists in the remote repository.
set_remote_tag() {
  if [ "$2" = "annotated" ]; then
    echo "$1 tag aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa" >>"$STATE_DIR/remote_tags"
    echo "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa $3" >>"$STATE_DIR/tag_objects"
  else
    echo "$1 commit $3" >>"$STATE_DIR/remote_tags"
  fi
}
latest_is() { test "$(cat "$STATE_DIR/latest")" = "$1"; }
# The tag the last "--latest" edit named (an exact --latest, not --latest=false).
last_latest_edit() { grep -E '^release edit .* --latest$' "$STATE_DIR/log" | tail -n 1 | awk '{print $3}'; }
mutations() { grep -cE '^(release (create|edit|upload)|api -X POST) ' "$STATE_DIR/log" || true; }
# log_before <regex A> <regex B>: both lines are in the log and the first match of A comes before the first of B.
log_before() {
  local a b
  a="$(grep -nE -- "$1" "$STATE_DIR/log" | head -n 1 | cut -d: -f1)"
  b="$(grep -nE -- "$2" "$STATE_DIR/log" | head -n 1 | cut -d: -f1)"
  [ -n "$a" ] && [ -n "$b" ] && [ "$a" -lt "$b" ]
}
logged() { grep -qE -- "$1" "$STATE_DIR/log"; }
not_logged() { ! logged "$1"; }

# files_for <tag>: prints a folder with every file a release of that tag needs.
files_for() {
  local dir="$WORK/files/${1#v}" name
  mkdir -p "$dir"
  for name in aarch64.app.zip aarch64.dmg x64-setup.exe arm64-setup.exe; do
    printf '%s' "$name" >"$dir/Doppel-for-Claude_${1#v}_${name}"
  done
  (cd "$dir" && for name in Doppel-for-Claude_*; do printf '%064d  %s\n' 0 "$name"; done >SHA256SUMS.txt)
  printf '%s\n' "$dir"
}
printf 'notes' >"$WORK/notes.md"

# publish <tag> [env...]: runs release-publish.sh with the stub and the fake files.
publish() {
  tag="$1"
  shift
  env PATH="$BIN:$PATH" GH_REPO=example/repo GH_TOKEN=unused TAG="$tag" SHA=0123456789abcdef0123456789abcdef01234567 \
    FILES_DIR="$(files_for "$tag")" NOTES_FILE="$WORK/notes.md" "$@" bash "$HERE/scripts/release-publish.sh"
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
check "new stable release: files uploaded" logged '^release upload v0.1.0 .*Doppel-for-Claude_0.1.0_aarch64.app.zip'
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

# 8. "latest" is repository-wide but the publish lock is per tag: parallel publishes of different versions can
#    both read an outdated stable list. Whichever job finishes last must leave "latest" on the highest version.
new_state "v1.0.0" "" "v1.0.0"
echo "v1.0.0" >"$STATE_DIR/latest"
check "parallel publishes: v1.2.0 succeeds" publish v1.2.0
check "parallel publishes: v1.2.0 is latest" latest_is v1.2.0
# v1.1.0 started before v1.2.0 was published: both of its reads of the stable list are outdated.
printf 'v1.0.0\n' >"$STATE_DIR/stable_stale"
check "parallel publishes: v1.1.0 succeeds" publish v1.1.0 GH_STUB_STALE_READS=2
check "parallel publishes: v1.1.0 is published" grep -Fxq v1.1.0 "$STATE_DIR/published"
check "parallel publishes: the last --latest edit names v1.2.0" test "$(last_latest_edit)" = "v1.2.0"
check "parallel publishes: latest is still v1.2.0" latest_is v1.2.0
# The other order converges too: v1.2.0 finishing after v1.1.0 (which was marked latest first).
new_state "v1.0.0" "" "v1.0.0"
echo "v1.0.0" >"$STATE_DIR/latest"
check "other order: v1.1.0 succeeds" publish v1.1.0
printf 'v1.0.0\n' >"$STATE_DIR/stable_stale"
check "other order: v1.2.0 succeeds with an outdated list" publish v1.2.0 GH_STUB_STALE_READS=2
check "other order: latest is v1.2.0" latest_is v1.2.0
# Only stable releases count: a published prerelease of a higher version must not take "latest".
new_state "v1.0.0 v2.0.0-rc.1" "" "v1.0.0"
echo "v1.0.0" >"$STATE_DIR/latest"
check "stable with a newer prerelease around: succeeds" publish v1.0.1
check "stable with a newer prerelease around: latest is v1.0.1" latest_is v1.0.1

# 9. A prerelease never moves "latest".
new_state "v1.0.0" "" "v1.0.0"
echo "v1.0.0" >"$STATE_DIR/latest"
check "prerelease: succeeds" publish v1.1.0-rc.1
check "prerelease: published" grep -Fxq v1.1.0-rc.1 "$STATE_DIR/published"
check "prerelease: no edit makes anything latest" not_logged '^release edit .* --latest$'
check "prerelease: latest is untouched" latest_is v1.0.0

# 10. The tag already exists in the remote repository. GitHub ignores --target then, so the release would point at
#     another commit than the one that was built: stop before changing anything.
OTHER=fedcba9876543210fedcba9876543210fedcba98
for kind in lightweight annotated; do
  new_state "" "" ""
  set_remote_tag v0.1.0 "$kind" "$OTHER"
  if publish v0.1.0 >/dev/null 2>"$WORK/err"; then bad "tag at another commit ($kind): must fail"; else ok "tag at another commit ($kind): fails"; fi
  check "tag at another commit ($kind): nothing was created, edited or uploaded" test "$(mutations)" = "0"
  check "tag at another commit ($kind): the error names both commits" grep -q "$OTHER.*0123456789abcdef0123456789abcdef01234567" "$WORK/err"
  check "tag at another commit ($kind): not published" test ! -s "$STATE_DIR/published"
done
# A draft left by a failed run does not change that.
new_state "" "v0.1.0" ""
set_remote_tag v0.1.0 lightweight "$OTHER"
if publish v0.1.0 >/dev/null 2>&1; then bad "draft, tag at another commit: must fail"; else ok "draft, tag at another commit: fails"; fi
check "draft, tag at another commit: nothing was edited or uploaded" test "$(mutations)" = "0"
# The tag appears (pushed by hand) while the files are uploading: stop before publishing.
new_state "" "" ""
if publish v0.1.0 GH_STUB_PUSH_TAG_ON_UPLOAD="$OTHER" >/dev/null 2>&1; then bad "tag pushed meanwhile: must fail"; else ok "tag pushed meanwhile: fails"; fi
check "tag pushed meanwhile: not published" test ! -s "$STATE_DIR/published"
check "tag pushed meanwhile: no publishing edit" not_logged '^release edit .*--draft=false'

# The tag already exists at the very commit that was built (a tag pushed by hand): carry on.
for kind in lightweight annotated; do
  new_state "" "" ""
  set_remote_tag v0.1.0 "$kind" 0123456789abcdef0123456789abcdef01234567
  check "tag at the same commit ($kind): succeeds" publish v0.1.0
  check "tag at the same commit ($kind): published" grep -Fxq v0.1.0 "$STATE_DIR/published"
  check "tag at the same commit ($kind): latest" latest_is v0.1.0
done
# No tag yet: carry on (GitHub creates it at --target when the release is published).
new_state "" "" ""
check "no tag yet: succeeds" publish v0.1.0
check "no tag yet: the draft targets the commit" logged '^release create v0.1.0 --draft --target 0123456789abcdef'

# The tag lookup fails (not a 404): fail closed, change nothing.
new_state "" "" ""
if publish v0.1.0 GH_STUB_TAGREF_FAIL=1 >/dev/null 2>&1; then bad "tag lookup error: must fail"; else ok "tag lookup error: fails"; fi
check "tag lookup error: nothing was changed" test "$(mutations)" = "0"
# A SHA that is not a full commit id is refused.
new_state "" "" ""
if publish v0.1.0 SHA=main >/dev/null 2>&1; then bad "bad SHA: must fail"; else ok "bad SHA: fails"; fi
check "bad SHA: nothing was changed" test "$(mutations)" = "0"

# 11. H1: serialization is the real fix (the workflow runs every publish one at a time), but the script must not
#     depend on it: another publish can run between this job's read of the releases and its write of "latest".
cat >"$WORK/race.sh" <<RACE
#!/usr/bin/env bash
env PATH="$BIN:\$PATH" GH_REPO=example/repo GH_TOKEN=unused TAG=v1.2.0 SHA=0123456789abcdef0123456789abcdef01234567 \\
  FILES_DIR="$(files_for v1.2.0)" NOTES_FILE="$WORK/notes.md" bash "$HERE/scripts/release-publish.sh"
RACE
for nth in 1 2; do
  # nth=1: v1.2.0 runs before v1.1.0's publishing edit; nth=2: before the edit that puts "latest" right.
  new_state "v1.0.0" "" "v1.0.0"
  echo "v1.0.0" >"$STATE_DIR/latest"
  check "interleaved publish ($nth): v1.1.0 succeeds" publish v1.1.0 GH_STUB_RACE_CMD="$WORK/race.sh" GH_STUB_RACE_TAG=v1.1.0 GH_STUB_RACE_NTH="$nth"
  check "interleaved publish ($nth): v1.2.0 was published in between" grep -Fxq v1.2.0 "$STATE_DIR/published"
  check "interleaved publish ($nth): latest is v1.2.0, not the job that wrote last" latest_is v1.2.0
done

# 12. H2: a missing tag is created at SHA right before publishing, so the release cannot end up on a tag that
#     somebody else pushes at another commit in between.
new_state "" "" ""
check "tag created: succeeds" publish v0.1.0
check "tag created: the ref is created at the built commit" logged '^api -X POST repos/example/repo/git/refs -f ref=refs/tags/v0.1.0 -f sha=0123456789abcdef0123456789abcdef01234567$'
check "tag created: before the release is published" log_before '^api -X POST ' '^release edit v0.1.0 --draft=false'
check "tag created: the release is published" grep -Fxq v0.1.0 "$STATE_DIR/published"
new_state "" "" ""
set_remote_tag v0.1.0 lightweight 0123456789abcdef0123456789abcdef01234567
check "tag already there at the commit: succeeds" publish v0.1.0
check "tag already there at the commit: no ref is created" not_logged '^api -X POST'
for kind in lightweight annotated; do
  new_state "" "" ""
  check "tag race won by the same commit ($kind): succeeds" publish v0.1.0 GH_STUB_POST_RACE="$kind 0123456789abcdef0123456789abcdef01234567"
  check "tag race won by the same commit ($kind): published" grep -Fxq v0.1.0 "$STATE_DIR/published"
  new_state "" "" ""
  if publish v0.1.0 GH_STUB_POST_RACE="$kind $OTHER" >/dev/null 2>"$WORK/err"; then bad "tag race lost to another commit ($kind): must fail"; else ok "tag race lost to another commit ($kind): fails"; fi
  check "tag race lost to another commit ($kind): not published" test ! -s "$STATE_DIR/published"
  check "tag race lost to another commit ($kind): no publishing edit" not_logged '^release edit .*--draft=false'
  check "tag race lost to another commit ($kind): the error names both commits" grep -q "$OTHER.*0123456789abcdef0123456789abcdef01234567" "$WORK/err"
done
new_state "" "" ""
if publish v0.1.0 GH_STUB_POST_RACE="none $OTHER" >/dev/null 2>&1; then bad "tag creation fails and the tag is still missing: must fail"; else ok "tag creation fails and the tag is still missing: fails"; fi
check "tag creation fails and the tag is still missing: not published" test ! -s "$STATE_DIR/published"
new_state "" "" ""
if publish v0.1.0 GH_STUB_POST_FAIL=1 >/dev/null 2>&1; then bad "tag creation error: must fail"; else ok "tag creation error: fails closed"; fi
check "tag creation error: not published" test ! -s "$STATE_DIR/published"
check "tag creation error: no publishing edit" not_logged '^release edit .*--draft=false'

# 13. H3: SemVer build metadata is a stable version for the publisher, so it is for the reconciliation too.
new_state "v1.0.0" "" "v1.0.0"
echo "v1.0.0" >"$STATE_DIR/latest"
check "build metadata: succeeds through the whole publish path" publish "v1.1.0+build.7"
check "build metadata: published" grep -Fxq "v1.1.0+build.7" "$STATE_DIR/published"
check "build metadata: latest" latest_is "v1.1.0+build.7"

# 14. A release without the files of every system, or with checksums that do not cover them, changes nothing.
for gone in aarch64.app.zip aarch64.dmg x64-setup.exe arm64-setup.exe SHA256SUMS.txt; do
  new_state "" "" ""
  cp -R "$(files_for v0.1.0)" "$WORK/partial"
  rm "$WORK/partial/"*"$gone"
  if publish v0.1.0 FILES_DIR="$WORK/partial" >/dev/null 2>&1; then bad "without $gone: must fail"; else ok "without $gone: fails"; fi
  check "without $gone: nothing was changed" test "$(mutations)" = "0"
  rm -r "$WORK/partial"
done
for edit in '/x64-setup/d' '/x64-setup/p' 's/^0*//'; do
  new_state "" "" ""
  cp -R "$(files_for v0.1.0)" "$WORK/partial"
  sed "$edit" "$WORK/partial/SHA256SUMS.txt" >"$WORK/sums"
  mv "$WORK/sums" "$WORK/partial/SHA256SUMS.txt"
  if publish v0.1.0 FILES_DIR="$WORK/partial" >/dev/null 2>&1; then bad "checksums ($edit): must fail"; else ok "checksums ($edit): fails"; fi
  check "checksums ($edit): nothing was changed" test "$(mutations)" = "0"
  rm -r "$WORK/partial"
done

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
