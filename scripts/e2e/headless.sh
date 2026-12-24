#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
CLI_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
BACKEND_ROOT="${CAD_BACKEND_ROOT:-$(cd "$CLI_ROOT/../adventure_sheets" && pwd)}"
SCENARIOS=()
if [[ "$#" -gt 0 ]]; then
    SCENARIOS=("$@")
else
    for f in "$CLI_ROOT"/scripts/e2e/scenarios/*.scenario; do
        SCENARIOS+=("$f")
    done
fi

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cad-target}"
E2E_PG_CONTAINER="${CAD_E2E_PG_CONTAINER:-cad_e2e_pg}"
E2E_DB_URL="${CAD_E2E_DATABASE_URL:-postgres://e2e:e2epw@127.0.0.1:5434/adventure_sheet_scratch}"
E2E_PORT="${CAD_E2E_PORT:-8081}"
E2E_API_URL="http://127.0.0.1:${E2E_PORT}/api/v1"

BACKEND_PID=""
cleanup() {
    if [[ -n "$BACKEND_PID" ]] && kill -0 "$BACKEND_PID" 2>/dev/null; then
        kill "$BACKEND_PID" 2>/dev/null || true
        wait "$BACKEND_PID" 2>/dev/null || true
    fi
}
trap cleanup EXIT INT TERM

if ! docker start "$E2E_PG_CONTAINER" >/dev/null 2>&1; then
    echo "error: failed to start container $E2E_PG_CONTAINER" >&2
    exit 2
fi

for _ in $(seq 1 30); do
    if docker exec "$E2E_PG_CONTAINER" pg_isready -U e2e -d adventure_sheet_scratch >/dev/null 2>&1; then
        break
    fi
    sleep 0.5
done

echo "== Building test backend =="
DATABASE_URL="$E2E_DB_URL" cargo build --manifest-path "$BACKEND_ROOT/Cargo.toml" --bin adventure_sheets

echo "== Starting test backend on port $E2E_PORT =="
BACKEND_LOG="$(mktemp)"
DATABASE_URL="$E2E_DB_URL" \
PORT="$E2E_PORT" \
JWT_SECRET="e2e-headless-secret-key-12345" \
    "$CARGO_TARGET_DIR/debug/adventure_sheets" >"$BACKEND_LOG" 2>&1 &
BACKEND_PID=$!

READY=0
for _ in $(seq 1 40); do
    if curl -sf "${E2E_API_URL}/classes" >/dev/null 2>&1; then
        READY=1
        break
    fi
    sleep 0.5
done

if [[ "$READY" -ne 1 ]]; then
    echo "error: test backend did not become ready on ${E2E_API_URL}" >&2
    cat "$BACKEND_LOG" >&2 || true
    rm -f "$BACKEND_LOG"
    exit 2
fi
rm -f "$BACKEND_LOG"

echo "== Building CLI (--features headless) =="
cargo build --manifest-path "$CLI_ROOT/Cargo.toml" --features headless --bin cli-adventure-sheet

for sc in "${SCENARIOS[@]}"; do
    echo "== Running headless scenario: $sc =="
    CAD_API_URL="$E2E_API_URL" "$CARGO_TARGET_DIR/debug/cli-adventure-sheet" --headless "$sc"
done
