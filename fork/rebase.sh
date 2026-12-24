#!/usr/bin/env bash
# Moves the fork's patches (the checked-out branch) onto upstream's newest release tag (vX.Y.Z).
# Backports (`git cherry-pick -x`) that the new tag already contains are dropped. A conflict aborts
# the rebase and exits 1, leaving the branch as it was. Prints the tag it is on, last.
#
#   fork/rebase.sh            rebase onto the newest tag
#   UPSTREAM=<remote> ...     the remote with upstream's tags (default: upstream)
set -euo pipefail
. "$(dirname "$0")/lib.sh"
cd "$FORK_REPO"
UPSTREAM="${UPSTREAM:-upstream}"

git fetch -q "$UPSTREAM" --tags --force
TAG="$(git tag -l 'v*' --sort=-v:refname | grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | head -1)"
BASE="$(git describe --tags --abbrev=0 --match 'v[0-9]*.[0-9]*.[0-9]*' --exclude '*-*' HEAD)"
[ -n "$TAG" ] && [ -n "$BASE" ] || fail "cannot find release tags"

if [ "$BASE" != "$TAG" ] && [ "$(printf '%s\n%s\n' "$BASE" "$TAG" | sort -V | tail -1)" = "$TAG" ]; then
  say "rebasing $(git rev-parse --abbrev-ref HEAD) from $BASE onto $TAG" >&2
  DROP=""
  for c in $(git rev-list "$BASE..HEAD"); do
    src="$(git log -1 --format=%B "$c" | sed -n 's/^(cherry picked from commit \([0-9a-f]*\))$/\1/p' | tail -1)"
    if [ -n "$src" ] && git merge-base --is-ancestor "$src" "$TAG" 2>/dev/null; then
      say "dropping backport $(git log -1 --format='%h %s' "$c") (in $TAG)" >&2
      DROP="$DROP $(git rev-parse --short=7 "$c" | cut -c1-7)"
    fi
  done
  export DROP
  if [ "${GITHUB_ACTIONS:-}" = true ] && [ -z "$DROP" ]; then
    # CI builds the final patch set in a detached checkout. Earlier revisions
    # of the same change may conflict even after a follow-up resolved it.
    # The fork engine's revision is 11000 + upstream's: raise the 11 whenever the fork changes the
    # engine, so an updated app never reattaches to an older one. Merge its source,
    # then regenerate the two derived values against the new release.
    installer=packages/desktop/crates/browser-pane/src/installer.rs
    record=packages/desktop/scripts/guardrails/engine-inputs.txt
    if ! diff -q <(git show "$BASE:$installer" | grep -v '^pub const ENGINE_REVISION:') \
                 <(grep -v '^pub const ENGINE_REVISION:' "$installer") >/dev/null; then
      fail "unexpected local changes to the browser engine installer"
    fi
    git restore --staged --source="$BASE" -- "$installer" "$record"
    patch="$(git commit-tree "$(git write-tree)" -p "$BASE" -m "Fork sources")"
    git restore --staged -- "$installer" "$record"
    tree="$(git merge-tree --write-tree --merge-base="$BASE" "$TAG" "$patch")" || {
      echo "$tree" >&2
      fail "fork conflicts with $TAG"
    }
    snapshot="$(git commit-tree "$tree" -p "$TAG" -m "Apply fork changes from $(git rev-parse --short HEAD)")"
    git switch --quiet --detach "$snapshot"
    rev="$(sed -n 's/^pub const ENGINE_REVISION: u32 = \([0-9]*\);$/\1/p' "$installer")"
    [ -n "$rev" ] || fail "cannot identify the browser engine revision"
    sed -i.bak "s/^pub const ENGINE_REVISION: u32 = $rev;/pub const ENGINE_REVISION: u32 = $((11000 + rev));/" "$installer"
    rm "$installer.bak"
    (cd packages/desktop && node scripts/guardrails/engine-revision.mjs --write >&2)
    git add "$installer" "$record"
    git commit --quiet --amend --no-edit
  # shellcheck disable=SC2016
  elif ! GIT_SEQUENCE_EDITOR='f() { for h in $DROP; do sed -i.bak "/^pick $h/d" "$1"; done; }; f' \
       git -c core.abbrev=7 rebase -q -i --onto "$TAG" "$BASE"; then
    git rebase --abort || true
    fail "rebase onto $TAG conflicts; resolve it by hand"
  fi
fi
git log --oneline "$TAG..HEAD" >&2
echo "$TAG"
