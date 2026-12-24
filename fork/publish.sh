#!/usr/bin/env bash
# Offers a build made on this Mac (fork/build.sh DIR) in OpenCode's Check for Updates, without a
# macOS runner: uploads it to a draft release of the fork, has fork-nightly.yml's from-mac job turn
# it into a build of its own, and deletes the draft.
#
#   fork/publish.sh DIR
set -euo pipefail
. "$(dirname "$0")/lib.sh"
DIR="${1:?usage: fork/publish.sh DIR}"
[ -d "$DIR/OpenCode.app" ] && [ -d "$DIR/engine" ] && [ -f "$DIR/build.env" ] || fail "incomplete build in $DIR"
"$DIR/OpenCode.app/Contents/MacOS/OpenCode" --version || fail "the built app does not run"
# fork/install.sh signs the engine with a personal Apple certificate, whose name and e-mail a
# signature carries. The download is public, so offer a build before installing it.
for engine in "$DIR"/engine/*/*.app; do
  signature="$(codesign -dvv "$engine" 2>&1 || true)"
  [[ "$signature" != *"Authority=Apple"* ]] || fail "$DIR is signed with an Apple certificate; build it again to publish it"
done

TMP="$(mktemp -d)"
RELEASE=""
cleanup() {
  rm -rf "$TMP"
  [ -z "$RELEASE" ] || gh api -X DELETE "repos/$FORK_GH_REPO/releases/$RELEASE" || true
}
trap cleanup EXIT

say "packaging $DIR"
COPYFILE_DISABLE=1 tar --no-xattrs --no-mac-metadata -czf "$TMP/opencode-fork.tar.gz" -C "$DIR" OpenCode.app engine build.env
SHA="$(shasum -a 256 "$TMP/opencode-fork.tar.gz" | awk '{print $1}')"

say "uploading $(du -h "$TMP/opencode-fork.tar.gz" | awk '{print $1}')"
TAG="mac-build-$(date +%s)"
gh release create "$TAG" "$TMP/opencode-fork.tar.gz" -R "$FORK_GH_REPO" --draft --target "$FORK_BRANCH" \
  --title "Build from the Mac" --notes "Temporary: fork/publish.sh deletes it." >/dev/null || fail "upload failed"
read -r RELEASE ASSET <<< "$(gh api "repos/$FORK_GH_REPO/releases?per_page=100" \
  --jq ".[] | select(.draft and .tag_name == \"$TAG\") | \"\(.id) \(.assets[0].id)\"")"
[[ "$ASSET" =~ ^[0-9]+$ ]] || fail "upload failed"

runs() {
  gh api "repos/$FORK_GH_REPO/actions/workflows/fork-nightly.yml/runs?event=workflow_dispatch&per_page=1" \
    --jq '.workflow_runs[0].id // 0'
}
BEFORE="$(runs)"
gh workflow run fork-nightly.yml -R "$FORK_GH_REPO" --ref "$FORK_BRANCH" -f mac_build="$ASSET $SHA"
RUN="$BEFORE"
for _ in $(seq 30); do
  RUN="$(runs)"
  [ "$RUN" = "$BEFORE" ] || break
  sleep 2
done
[ "$RUN" != "$BEFORE" ] || fail "GitHub did not start the run"
say "waiting for https://github.com/$FORK_GH_REPO/actions/runs/$RUN"
gh run watch "$RUN" -R "$FORK_GH_REPO" --exit-status --interval 10 >/dev/null || fail "the hand-over failed"
say "ready: use Check for Updates in OpenCode"
