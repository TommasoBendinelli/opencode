# Shared by the fork/ scripts. Source it; it sets PATH and helpers.
# shellcheck shell=bash
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$HOME/.bun/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"

FORK_REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
FORK_BRANCH="${OPENCODE_FORK_BRANCH:-tbe/stable}"
FORK_GH_REPO="${OPENCODE_FORK_GH_REPO:-TommasoBendinelli/opencode}"
FORK_WORK="${OPENCODE_FORK_WORK:-$HOME/src/opencode-build}"
FORK_INSTALL="${OPENCODE_FORK_INSTALL:-/Applications/OpenCode.app}"
FORK_SIGN_ID="${OPENCODE_FORK_SIGN_ID:-4DB60270606868EBCE850BC1A2A53E10327A0B1E}" # "Thoughts Local Code Signing"
FORK_ENGINES="${OPENCODE_FORK_ENGINES:-$HOME/Library/Application Support/co.anomaly.opencode/browser-engine}"
FORK_LOGDIR="$HOME/Library/Logs/opencode-fork"

say() { echo "$(date '+%F %T') $*"; }
notify() { # <subtitle> <message>
  [ -n "${CI:-}" ] && return 0
  osascript -e "display notification \"${2//\"/\'}\" with title \"OpenCode fork\" subtitle \"${1//\"/\'}\"" >/dev/null 2>&1 || true
}
fail() { say "FAILED: $*"; notify "Failed" "$*"; exit 1; }

# Log to ~/Library/Logs/opencode-fork/<name>-<time>.log as well as the terminal; keep the last 30.
log_to() { # <name>
  [ -n "${CI:-}" ] && return 0
  mkdir -p "$FORK_LOGDIR"
  FORK_LOG="$FORK_LOGDIR/$1-$(date +%Y-%m-%d-%H%M%S).log"
  exec > >(tee -a "$FORK_LOG") 2>&1
  ls -1t "$FORK_LOGDIR/$1"-*.log 2>/dev/null | tail -n +31 | xargs rm -f 2>/dev/null || true
}

# One run at a time per lock name.
lock() { # <name>
  mkdir -p "$FORK_WORK"
  FORK_LOCK="$FORK_WORK/.$1.lock"
  mkdir "$FORK_LOCK" 2>/dev/null || { say "another $1 is running ($FORK_LOCK)" >&2; exit "${2:-0}"; }
  trap 'rmdir "$FORK_LOCK" 2>/dev/null || true' EXIT
}
