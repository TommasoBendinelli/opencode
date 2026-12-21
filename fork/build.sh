#!/usr/bin/env bash
# Builds the checked-out tree into OUT, ad-hoc signed (fork/install.sh signs and installs it):
#   OUT/OpenCode.app                          the app, stable identity, fork-only updater,
#                                             accepting only an engine installed beside it locally
#   OUT/engine/<cef>.<revision>/OpenCode Browser Engine.app
#   OUT/build.env                             VERSION, ENGINE_VERSION, COMMIT
#
#   fork/build.sh OUT
#   OPENCODE_RUNE_PROFILE=release-thin fork/build.sh OUT   (less memory; CI uses it)
set -euo pipefail
. "$(dirname "$0")/lib.sh"
OUT="${1:?usage: fork/build.sh OUT}"
mkdir -p "$OUT"; OUT="$(cd "$OUT" && pwd)"
DESKTOP="$FORK_REPO/packages/desktop"
ENGINE="$DESKTOP/apps/browser-engine"
PKG="$ENGINE/scripts/package-release.sh"
TAG="$(git -C "$FORK_REPO" describe --tags --abbrev=0 --match 'v[0-9]*.[0-9]*.[0-9]*' --exclude '*-*' HEAD)"
VERSION="${TAG#v}"
rm -rf "$OUT/OpenCode.app" "$OUT/engine" "$OUT/build.env"

# Upstream's pinned proprietary-codec CEF, as package-release.sh's prepare_cef unpacks it.
export CEF_PATH="${CEF_PATH:-$HOME/.local/share/cef}"
mkdir -p "$CEF_PATH"
CEF_BUILD="$(grep -A1 '^name = "cef-dll-sys"$' "$ENGINE/Cargo.lock" | sed -n 's/^version = ".*+\(.*\)"$/\1/p')"
CEF_FULL_VERSION="$(sed -n 's/^CEF_FULL_VERSION="\(.*\)"$/\1/p' "$PKG")"
CEF_DIST_BASE_URL="$(sed -n 's/^CEF_DIST_BASE_URL="\${CEF_DIST_BASE_URL:-\(.*\)}"$/\1/p' "$PKG")"
CEF_SHA256="$(awk '/CEF_PLATFORM="macosarm64"/{f=1} f&&/CEF_SHA256=/{gsub(/.*CEF_SHA256="|".*/,""); print; exit}' "$PKG")"
REVISION="$(sed -n 's/^pub const ENGINE_REVISION: u32 = \([0-9]*\);$/\1/p' "$DESKTOP/crates/browser-pane/src/installer.rs")"
[ -n "$CEF_BUILD" ] && [ -n "$CEF_FULL_VERSION" ] && [ -n "$CEF_DIST_BASE_URL" ] && [ -n "$CEF_SHA256" ] && [ -n "$REVISION" ] \
  || fail "cannot read the pinned CEF or ENGINE_REVISION"
ENGINE_VERSION="$CEF_BUILD.$REVISION"
CEF_DIR="$CEF_PATH/$CEF_BUILD/cef_macos_aarch64"
if ! grep -q "\"sha256\": \"$CEF_SHA256\"" "$CEF_DIR/archive.json" 2>/dev/null; then
  ARCHIVE="cef_binary_${CEF_FULL_VERSION}_macosarm64_minimal.tar.bz2"
  say "downloading $ARCHIVE"
  curl -fsSL --retry 3 -o "$CEF_PATH/$ARCHIVE.part" "${CEF_DIST_BASE_URL%/}/${ARCHIVE//+/%2B}" || fail "CEF download failed"
  mv -f "$CEF_PATH/$ARCHIVE.part" "$CEF_PATH/$ARCHIVE"
  [ "$(shasum -a 256 "$CEF_PATH/$ARCHIVE" | awk '{print $1}')" = "$CEF_SHA256" ] || { rm -f "$CEF_PATH/$ARCHIVE"; fail "CEF archive SHA-256 mismatch"; }
  SHA1="$(shasum -a 1 "$CEF_PATH/$ARCHIVE" | awk '{print $1}')"
  UNPACK="$(mktemp -d "$CEF_PATH/.unpack.XXXXXXXX")"
  tar -xjf "$CEF_PATH/$ARCHIVE" -C "$UNPACK"
  ROOT="$UNPACK/${ARCHIVE%.tar.bz2}"
  mv "$ROOT/Release" "$UNPACK/stage"
  for item in CMakeLists.txt cmake include libcef_dll CREDITS.html LICENSE.txt; do
    [ -e "$ROOT/$item" ] && mv "$ROOT/$item" "$UNPACK/stage/"
  done
  printf '{\n  "type": "minimal",\n  "name": "%s",\n  "sha1": "%s",\n  "sha256": "%s"\n}\n' "$ARCHIVE" "$SHA1" "$CEF_SHA256" > "$UNPACK/stage/archive.json"
  mkdir -p "$CEF_PATH/$CEF_BUILD"
  rm -rf "$CEF_DIR"
  mv "$UNPACK/stage" "$CEF_DIR"
  rm -rf "$UNPACK" "$CEF_PATH/$ARCHIVE"
fi

say "building the browser engine $ENGINE_VERSION"
MAC_APP_SIGN=- bash "$ENGINE/scripts/install-local.sh" "$OUT/engine/$ENGINE_VERSION" || fail "engine build failed"

say "building OpenCode $VERSION ($(git -C "$FORK_REPO" rev-parse --short HEAD), profile ${OPENCODE_RUNE_PROFILE:-release})"
APP_OUT="$OUT/.app"
rm -rf "$APP_OUT"; mkdir -p "$APP_OUT"
build_app() {
  OPENCODE_RUNE_VERSION="$VERSION" \
  OPENCODE_RUNE_BUILD_CHANNEL=stable \
  OPENCODE_RUNE_SQUIRREL_BRIDGE=0 \
  OPENCODE_FORK_UPDATER=1 \
  OPENCODE_BROWSER_ENGINE_SOURCE="" \
  OPENCODE_BROWSER_ENGINE_TRUST="sha256:0000000000000000000000000000000000000000000000000000000000000000" \
  OPENCODE_RUNE_SYMBOLS="$OUT/symbols" \
    bash "$DESKTOP/apps/desktop/scripts/build-app.sh" "$APP_OUT"
}
if ! build_app; then
  say "build with PGO failed; retrying without it"
  OPENCODE_NO_PGO=1 build_app || fail "app build failed"
fi
mv "$APP_OUT/OpenCode.app" "$OUT/OpenCode.app"
rm -rf "$APP_OUT"
# Ship the updater with the app. A local checkout may be on another branch.
HELPER="$OUT/OpenCode.app/Contents/Resources/fork"
mkdir -p "$HELPER"
cp "$FORK_REPO"/fork/{lib,nightly,install}.sh "$HELPER/"
TREE="$(git -C "$FORK_REPO" rev-parse 'HEAD^{tree}')"
echo "$VERSION $TREE ${GITHUB_RUN_NUMBER:-0}" > "$HELPER/current"
if [ -n "${GITHUB_OUTPUT:-}" ]; then
  echo "marker=opencode-meta-$VERSION-$TREE" >> "$GITHUB_OUTPUT"
fi
printf 'VERSION=%s\nENGINE_VERSION=%s\nCOMMIT=%s\n' "$VERSION" "$ENGINE_VERSION" "$(git -C "$FORK_REPO" rev-parse HEAD)" > "$OUT/build.env"
say "built $OUT (OpenCode $VERSION, engine $ENGINE_VERSION)"
