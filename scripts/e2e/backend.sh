#!/usr/bin/env bash
# Isolated E2E backend for cli_adventure_sheet.
#
# Brings up a throwaway Postgres (own container, own port), runs migrations,
# imports the compendium through the API, creates a test account, and starts
# the API on a non-default port.
#
# Nothing here touches the developer database: the container name, port and
# database are all distinct, and every artifact lives under $E2E_ROOT.
#
# Usage:
#   scripts/e2e/backend.sh up     # start pg + api, import, create account
#   scripts/e2e/backend.sh down   # stop api + pg, remove temp dirs
set -uo pipefail

BACKEND_REPO="${E2E_BACKEND_REPO:-$HOME/Code/rust/adventure_sheets}"
PG_CONTAINER="${E2E_PG_CONTAINER:-cad_e2e_pg}"
PG_PORT="${E2E_PG_PORT:-5434}"
API_PORT="${E2E_API_PORT:-8081}"
DB_NAME="adventure_sheet_scratch"
DB_USER="e2e"
DB_PASS="e2epw"
TEST_EMAIL="e2e@example.invalid"
TEST_PASSWORD="E2ePassw0rd!23"

# Never point at the developer database, whatever the environment says.
DB_URL="postgres://${DB_USER}:${DB_PASS}@127.0.0.1:${PG_PORT}/${DB_NAME}"
API_URL="http://localhost:${API_PORT}/api/v1"

ROOT_FILE="/tmp/cad_e2e_root"
PID_FILE="/tmp/cad_e2e_api.pid"
LOG_FILE="/tmp/cad_e2e_backend.log"

say() { printf '%s\n' "$*"; }
die() { say "ERROR: $*" >&2; exit 1; }

pg_ready() {
  docker exec "$PG_CONTAINER" pg_isready -U "$DB_USER" -d "$DB_NAME" >/dev/null 2>&1
}

api_ready() {
  [ "$(curl -s -o /dev/null -w '%{http_code}' "${API_URL}/check_health")" = "200" ]
}

wait_api() {
  local waited=0
  while [ "$waited" -lt 300 ]; do
    api_ready && return 0
    sleep 0.5
    waited=$((waited + 1))
  done
  return 1
}

cmd_up() {
  command -v docker >/dev/null || die "docker not found"
  command -v sqlx >/dev/null || die "sqlx-cli not found"

  # The test port must be free: a stale API from a previous run would serve
  # requests against a database that no longer exists ("Database error").
  if ss -ltn 2>/dev/null | grep -q ":${API_PORT} "; then
    die "port ${API_PORT} is already in use — a stale test API is still running"
  fi

  E2E_ROOT="$(mktemp -d /tmp/cad_e2e.XXXXXX)"
  printf '%s' "$E2E_ROOT" > "$ROOT_FILE"
  mkdir -p "$E2E_ROOT/cache" "$E2E_ROOT/config" "$E2E_ROOT/data"
  say "E2E_ROOT=$E2E_ROOT"

  docker rm -f "$PG_CONTAINER" >/dev/null 2>&1 || true
  docker run -d --name "$PG_CONTAINER" \
    -e POSTGRES_USER="$DB_USER" -e POSTGRES_PASSWORD="$DB_PASS" \
    -e POSTGRES_DB="$DB_NAME" -p "127.0.0.1:${PG_PORT}:5432" \
    postgres:16-alpine >/dev/null || die "could not start postgres"
  # Postgres needs a moment to init; poll longer and require a real query, not just pg_isready.
  for _ in $(seq 1 120); do
    if pg_ready && docker exec "$PG_CONTAINER" psql -U "$DB_USER" -d "$DB_NAME" -tAc 'select 1' >/dev/null 2>&1; then
      break
    fi
    sleep 0.5
  done
  pg_ready || die "postgres did not become ready"
  docker exec "$PG_CONTAINER" psql -U "$DB_USER" -d "$DB_NAME" -tAc 'select 1' >/dev/null 2>&1 \
    || die "postgres accepted connections but queries fail"
  say "postgres ready on 127.0.0.1:${PG_PORT}/${DB_NAME}"

  ( cd "$BACKEND_REPO" && DATABASE_URL="$DB_URL" sqlx migrate run ) >/dev/null \
    || die "sqlx migrate run failed"

  # sqlx macros read DATABASE_URL at compile time, so the build must see the
  # scratch database; the developer .env is never used.
  ( cd "$BACKEND_REPO" && DATABASE_URL="$DB_URL" cargo build --release ) >/dev/null \
    || die "backend build failed"

  # `setsid` detaches the API from the harness' process group: without it
  # the API can be killed by a signal aimed at the group when the shell that
  # started it goes away (it then dies mid-run with "error sending request").
  #
  # The PID that is recorded must be the API itself, not the subshell that
  # spawned it: `echo $!` inside the subshell yields the subshell's job pid.
  # The API pid is therefore read back from the port it listens on, which is
  # unique to this harness.
  ( cd "$BACKEND_REPO" && \
    DATABASE_URL="$DB_URL" PORT="$API_PORT" \
    JWT_SECRET="e2e_scratch_jwt_secret_not_production" \
    ADMIN_TOKEN="e2e_scratch_admin_token" \
    IMAGE_ASSETS_DIR="adventure_sheet_json/img" \
    setsid nohup ./target/release/adventure_sheets > "$LOG_FILE" 2>&1 & )

  wait_api || { tail -20 "$LOG_FILE"; die "api did not become healthy on $API_PORT"; }
  api_pid="$(ss -ltnp 2>/dev/null | grep ":${API_PORT} " | grep -o 'pid=[0-9]*' | head -1 | cut -d= -f2)"
  if [ -z "$api_pid" ]; then
    tail -20 "$LOG_FILE"
    die "could not determine the api pid on port ${API_PORT}"
  fi
  printf '%s' "$api_pid" > "$PID_FILE"
  say "api pid $api_pid on port $API_PORT"

  wait_api || { tail -20 "$LOG_FILE"; die "api did not become healthy on $API_PORT"; }
  say "api healthy on $API_PORT"

  ( cd "$BACKEND_REPO" && PORT="$API_PORT" ADMIN_TOKEN="e2e_scratch_admin_token" ./import.sh ) \
    >/dev/null 2>&1 || die "compendium import failed"
  say "compendium imported into scratch"

  # The import opens a lot of connections; the pool can still be saturated
  # right afterwards ("pool timed out while waiting for an open connection").
  # Wait until the API answers again before the CLI is started.
  local waited=0
  until api_ready; do
    waited=$((waited + 1))
    if [ "$waited" -gt 60 ]; then
      tail -20 "$LOG_FILE"
      die "api did not recover after the compendium import"
    fi
    sleep 1
  done
  say "api healthy again after import (waited ${waited}s)"

  # The API must survive until the CLI is done: check that it is still
  # running and that it answers a real request (not just the health probe).
  if ! kill -0 "$(cat "$PID_FILE" 2>/dev/null || echo 0)" 2>/dev/null; then
    tail -20 "$LOG_FILE"
    die "the test API died during setup"
  fi

  curl -s -X POST "${API_URL}/signup" -H 'content-type: application/json' \
    -d "{\"username\":\"e2euser\",\"email\":\"${TEST_EMAIL}\",\"password\":\"${TEST_PASSWORD}\"}" \
    -o /dev/null -w 'signup=%{http_code}\n'
  curl -s -X POST "${API_URL}/login" -H 'content-type: application/json' \
    -d "{\"email\":\"${TEST_EMAIL}\",\"password\":\"${TEST_PASSWORD}\"}" \
    -o /dev/null -w 'login=%{http_code}\n'
}

cmd_down() {
  # Kill whatever still listens on the test port first (the port is only
  # used by this harness). A stale API whose database was already dropped
  # answers every request with "Database error".
  local stale
  stale="$(ss -ltnp 2>/dev/null | grep ":${API_PORT} " | grep -o 'pid=[0-9]*' | cut -d= -f2 | sort -u)"
  for p in $stale; do
    kill -9 "$p" 2>/dev/null || true
  done
  if [ -f "$PID_FILE" ]; then
    kill -9 "$(cat "$PID_FILE" 2>/dev/null || echo 0)" 2>/dev/null || true
    rm -f "$PID_FILE"
  fi
  # Wait until the port is really free again.
  local waited=0
  while ss -ltn 2>/dev/null | grep -q ":${API_PORT} "; do
    waited=$((waited + 1))
    [ "$waited" -gt 40 ] && break
    sleep 0.25
  done
  if ss -ltn 2>/dev/null | grep -q ":${API_PORT} "; then
    say "WARNING: port ${API_PORT} is still in use after cleanup"
  fi
  docker rm -f "$PG_CONTAINER" >/dev/null 2>&1 || true
  if [ -f "$ROOT_FILE" ]; then
    rm -rf "$(cat "$ROOT_FILE")"
    rm -f "$ROOT_FILE"
  fi
  tmux kill-session -t cli_e2e 2>/dev/null || true
  say "e2e backend stopped and temp state removed"
}

case "${1:-}" in
  up) cmd_up ;;
  down) cmd_down ;;
  *) echo "usage: $0 {up|down}" >&2; exit 2 ;;
esac