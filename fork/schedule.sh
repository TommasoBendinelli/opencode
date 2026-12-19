#!/usr/bin/env bash
# Installs or removes the launchd agent that runs fork/update-from-ci.sh every morning at 07:00
# (or at the next wake, if the Mac was asleep then). The heavy build runs on GitHub Actions at
# 02:30 UTC (.github/workflows/fork-nightly.yml); this only downloads, signs and installs it.
#
#   fork/schedule.sh install | uninstall | status | run
set -euo pipefail
LABEL=ch.tbe.opencode-fork.update
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"
SCRIPT="$(cd "$(dirname "$0")" && pwd)/update-from-ci.sh"
case "${1:-status}" in
  install)
    mkdir -p "$HOME/Library/LaunchAgents" "$HOME/Library/Logs/opencode-fork"
    cat > "$PLIST" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$LABEL</string>
  <key>ProgramArguments</key><array><string>/bin/bash</string><string>$SCRIPT</string></array>
  <key>StartCalendarInterval</key><dict><key>Hour</key><integer>7</integer><key>Minute</key><integer>0</integer></dict>
  <key>LowPriorityIO</key><true/>
  <key>Nice</key><integer>10</integer>
  <key>StandardOutPath</key><string>$HOME/Library/Logs/opencode-fork/launchd.log</string>
  <key>StandardErrorPath</key><string>$HOME/Library/Logs/opencode-fork/launchd.log</string>
</dict></plist>
PLIST
    launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
    launchctl bootstrap "gui/$(id -u)" "$PLIST"
    echo "installed $LABEL (07:00 daily)"
    ;;
  uninstall)
    launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
    rm -f "$PLIST"
    echo "removed $LABEL"
    ;;
  status)
    launchctl print "gui/$(id -u)/$LABEL" 2>/dev/null | grep -E "state|last exit|runs" || echo "$LABEL not installed"
    ;;
  run)
    launchctl kickstart "gui/$(id -u)/$LABEL"
    ;;
  *) echo "usage: $0 install|uninstall|status|run" >&2; exit 2 ;;
esac
