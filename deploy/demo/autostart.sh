#!/usr/bin/env bash
# autostart.sh — idempotent demo-sandbox autostart for launchd (RunAtLoad).
# Starts colima if it's down, waits for the docker socket, then brings up the
# demo compose (opencloud + collaboration + docserver + tika + gw).
#
# Wired via ~/Library/LaunchAgents/com.tobias-weiss.worldoffice.plist
# (launchctl bootstrap gui/$UID ...). Manual run is safe anytime.
set -euo pipefail

export PATH="$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
COMPOSE="$HOME/worldoffice/deploy/demo/docker-compose.yml"
LOG="$HOME/.worldoffice-autostart.log"

log() { echo "[$(date '+%F %T')] $*" >> "$LOG"; }

# 1) ensure colima is running
if ! docker info >/dev/null 2>&1; then
  log "colima not running — starting"
  colima start >> "$LOG" 2>&1 || { log "colima start failed"; exit 1; }
fi

# 2) wait for the docker socket to be ready
for i in $(seq 1 60); do
  docker info >/dev/null 2>&1 && break
  sleep 2
  [ "$i" = 60 ] && { log "docker never became ready"; exit 1; }
done

# 3) certificates must exist before gw starts
[ -f "$HOME/worldoffice/deploy/demo/certs/server.crt" ] || {
  log "generating self-signed certs"
  "$HOME/worldoffice/deploy/demo/setup-certs.sh" >> "$LOG" 2>&1
}

# 4) bring up the stack (idempotent)
docker-compose -f "$COMPOSE" up -d >> "$LOG" 2>&1 || { log "compose up failed"; exit 1; }
log "worldoffice sandbox up: https://192.168.42.7:9200 (OpenCloud) / :8082 (docserver)"
