#!/usr/bin/env bash
# Called by the signed Mac app on Rune's updater worker. Only use this app's
# bundled scripts, never execute the downloaded build.env or a checkout.
set -euo pipefail
umask 077
HERE="$(cd "$(dirname "$0")" && pwd)"
. "$HERE/lib.sh"
export PATH="/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin:$HOME/.local/bin"
export GH_PROMPT_DISABLED=1 GH_NO_UPDATE_NOTIFIER=1 GH_NO_EXTENSION_UPDATE_NOTIFIER=1
repo=TommasoBendinelli/opencode
api() { gh api --hostname github.com "$@"; }
die() { echo "$*" >&2; exit 1; }
read -r current tree number < "$HERE/current"
stage="$FORK_WORK/desktop-update"

case "${1:-}" in
  check)
    # An unchanged nightly can have a new commit hash after the rebase.
    # Compare source trees and workflow sequence before downloading anything.
    run="$(api "repos/$repo/actions/workflows/fork-nightly.yml/runs?branch=tbe%2Fstable&status=success&per_page=1" --jq '
      .workflow_runs[0] | select(.conclusion=="success" and .status=="completed"
        and .head_repository.full_name=="TommasoBendinelli/opencode" and .head_branch=="tbe/stable"
        and .path==".github/workflows/fork-nightly.yml" and (.event=="schedule" or .event=="workflow_dispatch"))
      | [.id,.run_number] | @tsv')" || die "Cannot check the fork. Check your connection and gh login."
    read -r rid seq <<< "$run"
    [[ "$rid" =~ ^[0-9]+$ && "$seq" =~ ^[0-9]+$ ]] || die "No successful build of the fork is available."
    (( seq > number )) || exit 0
    files="$(api "repos/$repo/actions/runs/$rid/artifacts" --jq '
      .artifacts[] | select(.expired==false) | [.name,.id,.digest] | @tsv')" || die "Cannot read the fork build."
    marker="$(awk '/^opencode-meta-/ {print $1}' <<< "$files")"
    [[ "$marker" =~ ^opencode-meta-([0-9]+\.[0-9]+\.[0-9]+)-([0-9a-f]{40})$ ]] || die "Build metadata missing or expired."
    version=${BASH_REMATCH[1]} next=${BASH_REMATCH[2]}
    [ "$tree" != "$next" ] || exit 0
    read -r id digest <<< "$(awk '$1=="opencode-fork" {print $2,$3}' <<< "$files")"
    [[ "$id" =~ ^[0-9]+$ && "$digest" =~ ^sha256:[0-9a-f]{64}$ ]] || die "Missing fork artifact or checksum."
    echo "$version $next $seq $rid $id ${digest#sha256:}"
    ;;
  prepare|apply)
    # Every argument comes from the same verified run. Never switch to a
    # newer run between the check, the download and the user's quit.
    read -r version next seq rid id digest <<< "$2"
    [[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ && "$next" =~ ^[0-9a-f]{40}$ &&
       "$seq" =~ ^[0-9]+$ && "$rid" =~ ^[0-9]+$ && "$id" =~ ^[0-9]+$ &&
       "$digest" =~ ^[0-9a-f]{64}$ ]] || die "Invalid update metadata."
    (( seq > number )) && [ "$tree" != "$next" ] || die "This build is already installed."
    newest="$(printf '%s\n' "$current" "$version" | sort -V | tail -1)"
    [ "$newest" = "$version" ] || die "Refusing an older OpenCode version."
    mkdir -p "$FORK_WORK"
    # The app holds the profile lease. Use the CLI updater's lock as well.
    lock update 1
    if [ "$1" = prepare ]; then
      if [ "$(cat "$stage/ready" 2>/dev/null || true)" != "$2" ]; then
        rm -rf "$stage"
        mkdir "$stage"
        api "repos/$repo/actions/artifacts/$id/zip" > "$stage/update.zip" || die "Download failed. Check your gh login."
        [ "$(shasum -a 256 "$stage/update.zip" | awk '{print $1}')" = "$digest" ] || die "Invalid update checksum."
        unzip -p "$stage/update.zip" opencode-fork.tar.gz | tar -xzf - -C "$stage" OpenCode.app engine build.env
        rm "$stage/update.zip"
        [ "$(cat "$stage/OpenCode.app/Contents/Resources/fork/current")" = "$version $next $seq" ] || die "The build does not match the update."
        bash "$HERE/install.sh" "$stage" prepare
        echo "$2" > "$stage/ready"
      fi
    else
      [ "$(cat "$stage/ready")" = "$2" ] || die "The prepared update changed."
      bash "$HERE/install.sh" "$stage" apply
      echo "$rid" > "$FORK_WORK/installed-run"
      rm -rf "$stage"
    fi
    ;;
  *) die "Expected check, prepare or apply." ;;
esac
