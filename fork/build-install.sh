#!/usr/bin/env bash
# Local fallback for the nightly GitHub Actions build: rebase onto the newest release, build on
# this Mac (at low priority), sign, install.
#
#   fork/build-install.sh              rebase + build + install when anything changed
#   fork/build-install.sh --force      rebuild and reinstall even when nothing changed
#   fork/build-install.sh --no-install build only (the result stays in $FORK_WORK/out)
set -euo pipefail
. "$(dirname "$0")/lib.sh"
FORCE=0 NO_INSTALL=0
for a in "$@"; do
  case "$a" in
    --force) FORCE=1 ;;
    --no-install) NO_INSTALL=1 ;;
    *) echo "unknown argument: $a" >&2; exit 2 ;;
  esac
done
log_to build
lock build
taskpolicy -b -p $$ 2>/dev/null || true
renice 15 -p $$ >/dev/null 2>&1 || true

cd "$FORK_REPO"
[ -z "$(git status --porcelain --untracked-files=no)" ] || fail "uncommitted changes in $FORK_REPO"
git checkout -q "$FORK_BRANCH"
bash fork/rebase.sh >/dev/null
HEAD_SHA="$(git rev-parse HEAD)"
if [ "$FORCE" = 0 ] && [ "$NO_INSTALL" = 0 ] && [ "$(cat "$FORK_WORK/installed-sha" 2>/dev/null)" = "$HEAD_SHA" ] && [ -d "$FORK_INSTALL" ]; then
  say "up to date: $FORK_INSTALL is $HEAD_SHA"
  exit 0
fi
bash fork/build.sh "$FORK_WORK/out"
[ "$NO_INSTALL" = 1 ] && { say "built $FORK_WORK/out (not installed)"; exit 0; }
bash fork/install.sh "$FORK_WORK/out"
