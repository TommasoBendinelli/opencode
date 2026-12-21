#!/usr/bin/env bash
# Signs a fork/build.sh output with the local identity (so macOS keeps folder and keychain grants
# across builds) and installs it: the engine where the app looks for engines, the app as
# /Applications/OpenCode.app. The original official app and the previous build stay in
# $FORK_WORK/backup.
#
#   fork/install.sh DIR
set -euo pipefail
. "$(dirname "$0")/lib.sh"
DIR="${1:?usage: fork/install.sh DIR}"
# Treat build metadata as data, including during the first manual update.
VERSION="$(sed -n 's/^VERSION=//p' "$DIR/build.env")"
ENGINE_VERSION="$(sed -n 's/^ENGINE_VERSION=//p' "$DIR/build.env")"
COMMIT="$(sed -n 's/^COMMIT=//p' "$DIR/build.env")"
[[ "$VERSION" =~ ^[0-9]+(\.[0-9]+){2}$ && "$ENGINE_VERSION" =~ ^[0-9]+(\.[0-9]+)+$ &&
   "$COMMIT" =~ ^[0-9a-f]{40}$ ]] || fail "invalid build metadata"
mode="${2:-install}"
case "$mode" in prepare|apply|install) ;; *) fail "invalid install mode";; esac
APP="$DIR/OpenCode.app"
ENGINE_APP="$DIR/engine/$ENGINE_VERSION/OpenCode Browser Engine.app"
[ -d "$APP" ] && [ -d "$ENGINE_APP" ] || fail "incomplete build in $DIR"

if [ "$mode" != apply ]; then
  say "signing with $FORK_SIGN_ID"
  for helper in "$ENGINE_APP"/Contents/Frameworks/*.app; do
    codesign --force --sign "$FORK_SIGN_ID" "$helper" >/dev/null || fail "codesign $helper"
  done
  codesign --force --deep --sign "$FORK_SIGN_ID" "$ENGINE_APP/Contents/Frameworks/Chromium Embedded Framework.framework" >/dev/null \
    || fail "codesign CEF"
  codesign --force --sign "$FORK_SIGN_ID" "$ENGINE_APP" >/dev/null || fail "codesign engine"
  codesign --force --deep --sign "$FORK_SIGN_ID" "$APP" >/dev/null || fail "codesign app"
fi
# Require the local signing identity both when staging and just before replacement.
[[ "$FORK_SIGN_ID" =~ ^[a-fA-F0-9]{40}$ ]] || fail "expected the signing certificate fingerprint"
verify() { codesign --verify --deep --strict -R="certificate leaf = H\"$FORK_SIGN_ID\"" "$1"; }
verify "$APP" && verify "$ENGINE_APP" || fail "signature verification failed"
[ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$APP/Contents/Info.plist")" = ai.opencode.desktop ] &&
  [ "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$APP/Contents/Info.plist")" = "$VERSION" ] ||
  fail "wrong OpenCode bundle or version"
if [ "$mode" != apply ]; then
  "$APP/Contents/MacOS/OpenCode" --version || fail "the built app does not run"
fi
[ "$mode" != prepare ] || exit 0

say "installing engine $ENGINE_VERSION"
mkdir -p "$FORK_ENGINES"
DEST="$FORK_ENGINES/$ENGINE_VERSION"
rm -rf "$DEST.new" "$DEST.old"
mkdir -p "$DEST.new"
ditto "$ENGINE_APP" "$DEST.new/OpenCode Browser Engine.app"
[ -d "$DEST" ] && mv "$DEST" "$DEST.old"
if ! mv "$DEST.new" "$DEST"; then
  [ ! -d "$DEST.old" ] || mv "$DEST.old" "$DEST"
  fail "could not replace the browser engine"
fi
restore_engine() {
  if [ -d "$DEST.old" ]; then
    rm -rf "$DEST"
    mv "$DEST.old" "$DEST"
  fi
}
trap restore_engine EXIT

BACKUP="$FORK_WORK/backup"
mkdir -p "$BACKUP"
signer="$(codesign -dv --verbose=2 "$FORK_INSTALL" 2>&1 || true)"
if [ -d "$FORK_INSTALL" ] && [ ! -d "$BACKUP/OpenCode-official.app" ] && [[ "$signer" == *"Anomaly Innovations"* ]]; then
  say "keeping the official app as $BACKUP/OpenCode-official.app"
  ditto "$FORK_INSTALL" "$BACKUP/OpenCode-official.app" || fail "backup of the official app failed"
fi
rm -rf "$BACKUP/OpenCode-previous.app"
[ -d "$FORK_INSTALL" ] && { ditto "$FORK_INSTALL" "$BACKUP/OpenCode-previous.app" || fail "backup of the installed app failed"; }
# In place: a non-admin account owns the bundle but cannot rename entries in /Applications. Files are
# replaced by rename, so a running OpenCode keeps the version it started with until it is reopened.
mkdir -p "$FORK_INSTALL"
if ! rsync -a --delete "$APP/" "$FORK_INSTALL/" || ! verify "$FORK_INSTALL"; then
  [ -d "$BACKUP/OpenCode-previous.app" ] && rsync -a --delete "$BACKUP/OpenCode-previous.app/" "$FORK_INSTALL/"
  fail "install failed (restored the previous app)"
fi
trap - EXIT
rm -rf "$DEST.old"
echo "$COMMIT" > "$FORK_WORK/installed-sha"
say "installed $FORK_INSTALL ($VERSION, ${COMMIT:0:10})"

[ "$mode" != apply ] || exit 0
if pgrep -xq OpenCode; then
  notify "Installed $VERSION" "Quit and reopen OpenCode to use the new build."
else
  notify "Installed $VERSION" "The patched OpenCode is ready."
fi
