#!/usr/bin/env bash
# Installs the newest successful nightly build from GitHub Actions (.github/workflows/fork-nightly.yml)
# when it is not installed yet, and says when the newest run failed (a rebase conflict, a broken build).
#
#   fork/update-from-ci.sh            install the newest successful build if it is new
#   fork/update-from-ci.sh --force    reinstall it even when it is installed
set -euo pipefail
. "$(dirname "$0")/lib.sh"
FORCE=0
[ "${1:-}" = --force ] && FORCE=1
log_to update
lock update
WF=fork-nightly.yml

latest="$(gh run list -R "$FORK_GH_REPO" -w "$WF" -b "$FORK_BRANCH" -L 1 --json databaseId,status,conclusion,url \
  --jq '.[0] | "\(.databaseId) \(.status) \(.conclusion) \(.url)"')" || fail "cannot list runs (gh auth?)"
read -r LID LSTATUS LCONC LURL <<< "$latest"
if [ "$LSTATUS" = completed ] && [ "$LCONC" != success ] && [ "$(cat "$FORK_WORK/notified-run" 2>/dev/null)" != "$LID" ]; then
  echo "$LID" > "$FORK_WORK/notified-run"
  notify "Nightly build $LCONC" "Rebase or build failed; still on the last good build. $LURL"
  say "newest run $LID: $LCONC ($LURL)"
fi

RID="$(gh run list -R "$FORK_GH_REPO" -w "$WF" -b "$FORK_BRANCH" -s success -L 1 --json databaseId --jq '.[0].databaseId // empty')"
[ -n "$RID" ] || { say "no successful build yet"; exit 0; }
if [ "$FORCE" = 0 ] && [ "$(cat "$FORK_WORK/installed-run" 2>/dev/null)" = "$RID" ]; then
  say "up to date (run $RID)"
  exit 0
fi

say "downloading run $RID"
DL="$FORK_WORK/ci"
rm -rf "$DL"; mkdir -p "$DL"
gh run download "$RID" -R "$FORK_GH_REPO" -n opencode-fork -D "$DL" || fail "download of run $RID failed"
tar -xzf "$DL/opencode-fork.tar.gz" -C "$DL" && rm -f "$DL/opencode-fork.tar.gz"
xattr -dr com.apple.quarantine "$DL" 2>/dev/null || true
bash "$(dirname "$0")/install.sh" "$DL"
echo "$RID" > "$FORK_WORK/installed-run"
rm -rf "$DL"
