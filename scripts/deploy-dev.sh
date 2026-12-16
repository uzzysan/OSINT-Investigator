#!/usr/bin/env bash
# Server-side half of the developer-environment deployment. Runs ON the dev
# server (ssh ... "bash /tmp/deploy-dev.sh") — see docs/DEPLOY-DEV.md.
#
# What it does, in the order that keeps data safe:
#   1. stops the service and takes a cold, consistent backup of the
#      database (a stopped SQLite database is a plain file copy — no WAL
#      guesswork),
#   2. installs the uploaded binary beside the old one, keeping the old one
#      for rollback,
#   3. on first provisioning only, writes /opt/vesica-dev/.env from the
#      environment (VESICA_API_TOKEN included); an existing configuration
#      is never touched — token rotation is operator work,
#   4. installs/refreshes the hardened systemd unit,
#   5. starts the service and health-checks it; a failing health check
#      rolls the binary back and re-checks before giving up.
#
# Configuration lives in environment variables with defaults that match
# docs/DEPLOY-DEV.md. Every path the script writes is owned by the
# dedicated `vesica` user; nothing is world-readable that doesn't have to
# be. VESICA_API_TOKEN is consumed, never echoed.

set -euo pipefail

umask 077

APP_DIR="${APP_DIR:-/opt/vesica-dev}"
DATA_DIR="${DATA_DIR:-/var/lib/vesica-dev}"
SERVICE="${SERVICE:-vesica-dev}"
PORT="${PORT:-8787}"
PUBLIC_URL="${PUBLIC_URL:-https://osint.uzzy.cloud}"
SERVICE_USER="${SERVICE_USER:-vesica}"
STAMP="$(date -u +%Y%m%d-%H%M%S)"
UNIT_DIR="${UNIT_DIR:-/etc/systemd/system}"

echo "[deploy] starting dev deployment for ${PUBLIC_URL}"

# --- 1. the service user and the directory layout -----------------------

if ! id "$SERVICE_USER" >/dev/null 2>&1; then
  useradd --system --home "$APP_DIR" --shell /usr/sbin/nologin "$SERVICE_USER"
  echo "[deploy] created system user $SERVICE_USER"
fi

install -d -o "$SERVICE_USER" -g "$SERVICE_USER" -m 0750 "$DATA_DIR" "$DATA_DIR/blobs" \
  "$DATA_DIR/backups" "$APP_DIR"

# --- 2. cold backup of the case data ------------------------------------

if systemctl is-active --quiet "$SERVICE" 2>/dev/null; then
  systemctl stop "$SERVICE"
  echo "[deploy] service stopped for the backup window"
fi

for file in "$DATA_DIR"/vesica.sqlite "$DATA_DIR"/vesica.sqlite-wal "$DATA_DIR"/vesica.sqlite-shm; do
  [ -f "$file" ] && cp -a "$file" "$DATA_DIR/backups/$(basename "$file").$STAMP"
done
# Keep the fourteen newest backups, same as VESICA_BACKUP_KEEP's default.
ls -1t "$DATA_DIR/backups" | tail -n +15 | while read -r old; do
  rm -f "$DATA_DIR/backups/$old"
done
echo "[deploy] backup taken (if a database existed)"

# --- 3. binary install, old binary kept for rollback --------------------

install -d -o "$SERVICE_USER" -g "$SERVICE_USER" -m 0755 "$APP_DIR"
# A fresh directory per deploy: the artifact is never extracted over
# anything, and --no-same-owner keeps a root-run extraction from trying to
# chown into paths it cannot.
extract_dir="$(mktemp -d)"
tar -xzf /tmp/vesica-dev.tar.gz -C "$extract_dir" --no-same-owner
install -o "$SERVICE_USER" -g "$SERVICE_USER" -m 0755 "$extract_dir/vesica" "$APP_DIR/vesica.new"
DEPLOYED_SHA="$(cat "$extract_dir/VERIFIED_SHA")"
install -o "$SERVICE_USER" -g "$SERVICE_USER" -m 0444 "$extract_dir/VERIFIED_SHA" "$APP_DIR/VERIFIED_SHA"
rm -rf "$extract_dir" /tmp/vesica /tmp/VERIFIED_SHA /tmp/vesica-dev.tar.gz /tmp/deploy-dev.sh
if [ -f "$APP_DIR/vesica" ]; then
  cp -a "$APP_DIR/vesica" "$APP_DIR/vesica.prev"
fi
mv "$APP_DIR/vesica.new" "$APP_DIR/vesica"
echo "[deploy] installed binary built from $DEPLOYED_SHA"

# --- 4. first provisioning of the configuration -------------------------

ENV_FILE="$APP_DIR/.env"
if [ ! -f "$ENV_FILE" ]; then
  : "${VESICA_API_TOKEN:?VESICA_API_TOKEN is required for first provisioning (see docs/DEPLOY-DEV.md)}"
  cat > "$ENV_FILE" <<EOF
VESICA_BIND_ADDR=127.0.0.1
VESICA_PORT=$PORT
VESICA_PUBLIC_URL=$PUBLIC_URL
VESICA_DB_PATH=$DATA_DIR/vesica.sqlite
VESICA_BLOB_DIR=$DATA_DIR/blobs
VESICA_AUTH_MODE=token
VESICA_API_TOKEN=$VESICA_API_TOKEN
VESICA_BACKUP_DIR=$DATA_DIR/backups
EOF
  chown "$SERVICE_USER:$SERVICE_USER" "$ENV_FILE"
  echo "[deploy] wrote first-provisioning .env (existing config would have been left alone)"
else
  echo "[deploy] .env already exists — configuration untouched"
fi

# --- 5. the hardened systemd unit ---------------------------------------

cat > "${UNIT_DIR}/${SERVICE}.service" <<EOF
[Unit]
Description=Vesica (OSINT Investigator) - dev environment
After=network-online.target

[Service]
Type=exec
User=$SERVICE_USER
Group=$SERVICE_USER
WorkingDirectory=$APP_DIR
ExecStart=$APP_DIR/vesica serve
Restart=on-failure
RestartSec=3
# Hardening: the service owns only $DATA_DIR, sees no other users' files,
# cannot gain privileges, and shares nothing with the host's tmp.
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ProtectKernelTunables=true
ProtectControlGroups=true
RestrictSUIDSGID=true

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable --now "$SERVICE"
systemctl restart "$SERVICE"
echo "[deploy] service restarted"

# --- 6. health check, with rollback -------------------------------------

health() {
  curl -fsS --max-time 3 "http://127.0.0.1:${PORT}/api/v1/health" >/dev/null 2>&1
}

ok=0
for _ in $(seq 1 30); do
  if health; then ok=1; break; fi
  sleep 1
done

if [ "$ok" -ne 1 ]; then
  echo "::error::health check failed — rolling back" >&2
  if [ -f "$APP_DIR/vesica.prev" ]; then
    cp -a "$APP_DIR/vesica.prev" "$APP_DIR/vesica"
    systemctl restart "$SERVICE"
    if health; then
      echo "[deploy] rolled back to the previous binary; service healthy again" >&2
    else
      echo "[deploy] rollback did not restore health — investigate on the server" >&2
    fi
  else
    echo "[deploy] no previous binary to roll back to" >&2
  fi
  journalctl -u "$SERVICE" -n 50 --no-pager >&2 || true
  exit 1
fi

echo "[deploy] healthy — dev environment at ${PUBLIC_URL} runs $DEPLOYED_SHA"
