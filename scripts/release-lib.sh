# Shared helpers of the release scripts (sourced, not run). Needs the GitHub CLI (`gh`) and GH_REPO / GH_TOKEN.

# release_state <tag>: prints `published`, `draft` or `none` for the release of exactly this tag.
# Fails closed: any answer other than a clear "no such release" (an API error, a rate limit) is an error.
release_state() {
  local tag="$1" out drafts
  if ! printf '%s\n' "$tag" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+([-+][0-9A-Za-z.+-]+)?$'; then
    echo "Not a valid release tag: ${tag}" >&2
    return 1
  fi
  # Exact tag. This endpoint only returns published releases; a draft (or nothing) is a 404.
  if out="$(gh api "repos/${GH_REPO}/releases/tags/${tag}" --jq '.draft' 2>&1)"; then
    if [ "$out" = "false" ]; then
      echo published
      return 0
    fi
    echo "Unexpected answer for the release of ${tag}: ${out}" >&2
    return 1
  fi
  case "$out" in
    *"HTTP 404"*) ;;
    *)
      echo "Could not look up the release of ${tag}: ${out}" >&2
      return 1
      ;;
  esac
  # Drafts are only in the list. `true` for a draft left by a failed run.
  drafts="$(gh release list --limit 200 --json tagName,isDraft --jq ".[] | select(.tagName == \"${tag}\") | .isDraft")" || return 1
  if [ "$drafts" = "true" ]; then echo draft; else echo none; fi
}
