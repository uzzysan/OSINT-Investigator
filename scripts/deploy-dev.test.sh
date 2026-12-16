#!/usr/bin/env bash
# Sandbox test for scripts/deploy-dev.sh: runs a full deploy and a failing
# deploy (with rollback) against fake systemctl/curl/useradd, so the real
# logic is exercised without a server and without systemd. Not CI-wired —
# it exists for operators changing the deploy script.
#
#   bash scripts/deploy-dev.test.sh

set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
SAND="$(mktemp -d)"
trap 'rm -rf "$SAND"' EXIT

fail() { echo "::error::$*" >&2; exit 1; }
command -v curl >/dev/null || fail "the test needs a real curl"

# --- the fakes -----------------------------------------------------------

mkdir -p "$SAND/bin" "$SAND/run" "$SAND/etc"
export PATH="$SAND/bin:$PATH"

SERVICE_STATE="$SAND/run/service-state"
HEALTH_MODE="$SAND/run/health-mode"           # ok | fail | fail-once
export HEALTH_MODE  # both fakes derive their files from this path

cat > "$SAND/bin/systemctl" <<'EOF'
#!/usr/bin/env bash
state_file="$(dirname "$HEALTH_MODE")/service-state"
case "$1" in
  is-active*) grep -q active "$state_file" ;;
  stop)       echo inactive > "$state_file" ;;
  start|restart)
    echo active > "$state_file" ;;
  enable) echo active > "$state_file" ;;
  daemon-reload) : ;;
  *) echo "systemctl fake: unhandled $*" >&2; exit 1 ;;
esac
EOF
chmod +x "$SAND/bin/systemctl"

# curl succeeds while HEALTH_MODE says ok; the first request after the mode
# flips to fail fails (the real health loop's `--max-time` shortness is
# what the fake models).
cat > "$SAND/bin/curl" <<'EOF'
#!/usr/bin/env bash
mode_file="$(dirname "$(dirname "$HEALTH_MODE")")/run/health-mode"
[ -f "$mode_file" ] || mode_file="$HEALTH_MODE"
mode="$(cat "$mode_file")"
if [ "$mode" = "fail" ]; then exit 7; fi
if [ "$mode" = "fail-once" ]; then echo ok > "$mode_file"; exit 7; fi
echo '{"status":"ok"}'
EOF
chmod +x "$SAND/bin/curl"

cat > "$SAND/bin/useradd" <<'EOF'
#!/usr/bin/env bash
echo "user $1" >> "$(dirname "$0")/../run/useradd.log"
EOF
chmod +x "$SAND/bin/useradd"

# install is wrapped: the sandbox has no `vesica` user in /etc/passwd, so
# the fake drops the -o/-g ownership flags and keeps everything else.
# chown is likewise a no-op.
cat > "$SAND/bin/chown" <<'EOF'
#!/usr/bin/env bash
exit 0
EOF
chmod +x "$SAND/bin/chown"
cat > "$SAND/bin/install" <<'EOF'
#!/usr/bin/env bash
args=(); own=0
while [ $# -gt 0 ]; do
  case "$1" in
    -o|-g) own=1; shift 2 ;;
    -o*) own=1; shift ;;
    -g*) own=1; shift ;;
    *) args+=("$1"); shift ;;
  esac
done
exec /usr/bin/install "${args[@]}"
EOF
chmod +x "$SAND/bin/install"

# journalctl may not exist in the sandbox PATH; the script tolerates that
# (`|| true` on its final diagnostics), so no fake is needed.

# --- the artifact the deploy consumes ------------------------------------

mkdir -p "$SAND/artifact"
printf 'fake-binary' > "$SAND/artifact/vesica"
printf 'abc123\n' > "$SAND/artifact/VERIFIED_SHA"
tar -C "$SAND/artifact" -czf /tmp/vesica-dev.tar.gz .
mkdir -p "$SAND/scripts"
cp "$ROOT/deploy-dev.sh" "$SAND/scripts/deploy-dev.sh"

run_deploy() {
  bash "$SAND/scripts/deploy-dev.sh" \
    APP_DIR="$SAND/app" DATA_DIR="$SAND/data" PORT=8787 \
    VESICA_API_TOKEN=first-token
}

# The script reads its overrides as KEY=VALUE variable assignments; source
# them into the environment the way the workflow's env: block would.
run_deploy() {
  local APP_DIR="$SAND/app" DATA_DIR="$SAND/data" PORT=8787 VESICA_API_TOKEN=first-token
  tar -C "$SAND/artifact" -czf /tmp/vesica-dev.tar.gz .
  export APP_DIR DATA_DIR PORT VESICA_API_TOKEN UNIT_DIR="$SAND/etc"
  export PUBLIC_URL="${PUBLIC_URL:-http://127.0.0.1:$PORT}" SERVICE=vesica-dev
  bash "$SAND/scripts/deploy-dev.sh"
}

# --- test 1: first deployment --------------------------------------------

mkdir -p "$SAND/data"
printf "data" > "$SAND/data/vesica.sqlite"
echo active > "$SAND/run/service-state"

run_deploy > "$SAND/out1.log" 2>&1 || { cat "$SAND/out1.log"; fail "first deploy failed"; }

[ "$(cat "$SAND/app/VERIFIED_SHA" 2>/dev/null)" = "abc123" ] || fail "VERIFIED_SHA not installed"
grep -q "first-token" "$SAND/app/.env" || fail ".env was not provisioned on first deploy"
[ "$(stat -c %a "$SAND/app/.env")" = "600" ] || fail ".env is not 0600"
[ -f "$SAND/data/backups/vesica.sqlite."* ] 2>/dev/null || fail "no backup was taken"
grep -q "healthy" "$SAND/out1.log" || fail "first deploy did not report health"

# --- test 2: second deployment keeps the config, refreshes the binary ----

echo "VESICA_API_TOKEN=operator-set" > "$SAND/app/.env"
run_deploy > "$SAND/out2.log" 2>&1 || { cat "$SAND/out2.log"; fail "second deploy failed"; }
grep -q "operator-set" "$SAND/app/.env" || fail "second deploy overwrote the operator's .env"
grep -q "configuration untouched" "$SAND/out2.log" || fail "second deploy did not say config was untouched"
cmp -s "$SAND/app/vesica" <(printf 'fake-binary') || fail "binary not installed"

# --- test 3: failing health check rolls back ------------------------------

echo fail > "$SAND/run/health-mode"
run_deploy > "$SAND/out3.log" 2>&1 && fail "deploy with a failing health check should exit non-zero"
grep -q "rolling back" "$SAND/out3.log" || fail "no rollback message"
cmp -s "$SAND/app/vesica" <(printf 'fake-binary') || fail "rollback lost the binary"

# --- test 4: health flaps once, retry loop absorbs it ----------------------

echo fail-once > "$SAND/run/health-mode"
run_deploy > "$SAND/out4.log" 2>&1 || fail "a single health flap should be retried, not fatal"
grep -q "healthy" "$SAND/out4.log" || fail "flap test did not reach health"

echo "deploy-dev.test.sh: all 4 scenarios passed"
