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
  # shellcheck disable=SC2016
  if ! GIT_SEQUENCE_EDITOR='f() { for h in $DROP; do sed -i.bak "/^pick $h/d" "$1"; done; }; f' \
       git -c core.abbrev=7 rebase -q -i --onto "$TAG" "$BASE"; then
    git rebase --abort || true
    fail "rebase onto $TAG conflicts; resolve it by hand"
  fi
fi
git log --oneline "$TAG..HEAD" >&2
echo "$TAG"
