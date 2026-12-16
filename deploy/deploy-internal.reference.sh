#!/usr/bin/env bash
# REFERENCE implementation of the server-side forced command — Skynet's
# /opt/osint/deploy-internal.sh should do the same things. The SSH forced
# command contract runs exactly this script (no shell, no forwarding), so
# everything a safe deployment owes — data backup, previous image kept,
# health check, rollback — must live INSIDE it. This copy is never executed
# by CI; it exists so the contract is reviewable.
#
# Expects: /opt/osint/compose.yaml, /opt/osint/.env (VESICA_API_TOKEN...),
# docker + compose plugin, and curl for the health check.

set -euo pipefail

APP_DIR=/opt/osint
COMPOSE="docker compose -f $APP_DIR/compose.yaml"
HEALTH_URL=http://127.0.0.1:8787/api/v1/health

# --- 1. remember the image currently running, for rollback --------------

PREVIOUS_IMAGE="$($COMPOSE ps --format '{{.Image}}' 2>/dev/null | head -1 || true)"
PREVIOUS_ID="$($COMPOSE ps -q vesica 2>/dev/null | xargs -r docker inspect --format '{{.Image}}' || true)"

# --- 2. cold backup of the case data ------------------------------------

if docker compose -f "$APP_DIR/compose.yaml" ps --status running -q vesica | grep -q .; then
  $COMPOSE stop vesica
fi
STAMP="$(date -u +%Y%m%d-%H%M%S)"
mkdir -p "$APP_DIR/backups"
cp -a "$APP_DIR/data" "$APP_DIR/backups/data.$STAMP"
ls -1t "$APP_DIR/backups" | tail -n +15 | while read -r old; do rm -rf "$APP_DIR/backups/$old"; done
echo "[deploy] backup at $APP_DIR/backups/data.$STAMP"

# --- 3. pull the freshly promoted :dev image and start ------------------

$COMPOSE pull vesica
$COMPOSE up -d vesica
$COMPOSE ps

# --- 4. health check with rollback --------------------------------------

ok=0
for _ in $(seq 1 30); do
  code="$(curl -s -o /dev/null -w '%{http_code}' --max-time 3 "$HEALTH_URL" || true)"
  [ "$code" = "200" ] && { ok=1; break; }
  sleep 1
done

if [ "$ok" -ne 1 ]; then
  echo "::error::health check failed — rolling back" >&2
  if [ -n "${PREVIOUS_ID:-}" ]; then
    docker tag "$PREVIOUS_ID" ghcr.io/uzzysan/osint-investigator:dev
    $COMPOSE up -d vesica
    echo "[deploy] rolled back to the previous image" >&2
  else
    echo "[deploy] no previous image recorded — leaving the stack down for inspection" >&2
  fi
  $COMPOSE logs --tail 50 vesica >&2 || true
  exit 1
fi

echo "[deploy] healthy: $(docker inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$($COMPOSE ps -q vesica)" 2>/dev/null || echo sha-unknown)"
