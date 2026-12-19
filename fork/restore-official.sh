#!/usr/bin/env bash
# Puts the official OpenCode.app (kept by build-install.sh) back in /Applications and stops the
# nightly rebuild. Re-enable it with fork/schedule.sh install.
set -euo pipefail
WORK="${OPENCODE_FORK_WORK:-$HOME/src/opencode-build}"
INSTALL="${OPENCODE_FORK_INSTALL:-/Applications/OpenCode.app}"
OFFICIAL="$WORK/backup/OpenCode-official.app"
[ -d "$OFFICIAL" ] || { echo "no $OFFICIAL" >&2; exit 1; }
bash "$(dirname "$0")/schedule.sh" uninstall || true
rm -rf "$WORK/backup/OpenCode-patched.app"
[ -d "$INSTALL" ] && ditto "$INSTALL" "$WORK/backup/OpenCode-patched.app"
rsync -a --delete "$OFFICIAL/" "$INSTALL/"
rm -f "$WORK/installed-sha" "$WORK/installed-run"
echo "restored the official app; the patched one is in $WORK/backup/OpenCode-patched.app"
echo "the official app updates itself again; quit and reopen OpenCode"
