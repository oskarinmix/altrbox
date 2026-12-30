#!/usr/bin/env bash
# Formato, clippy, pruebas y búsqueda de EXPUNGE/\Deleted.
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if command -v python3 >/dev/null 2>&1; then
  PYTHON=python3
elif command -v python >/dev/null 2>&1; then
  PYTHON=python
else
  echo "hace falta Python 3 para buscar EXPUNGE y \\Deleted" >&2
  exit 1
fi

LOGDIR="$(mktemp -d "${TMPDIR:-/tmp}/altrbox-check.XXXXXX")"
cleanup() { rm -rf "$LOGDIR"; }
trap cleanup EXIT

failed=0

run_job() {
  local name="$1"
  shift
  local log="$LOGDIR/$name.log"
  local status="$LOGDIR/$name.status"
  (
    if "$@"; then
      echo 0 >"$status"
    else
      echo $? >"$status"
    fi
  ) >"$log" 2>&1 &
  echo $! >"$LOGDIR/$name.pid"
}

wait_job() {
  local name="$1"
  local pid
  pid="$(cat "$LOGDIR/$name.pid")"
  wait "$pid" || true
  local code
  code="$(cat "$LOGDIR/$name.status")"
  if [[ "$code" -eq 0 ]]; then
    echo "OK  $name"
  else
    echo "FALLO  $name" >&2
    cat "$LOGDIR/$name.log" >&2
    failed=1
  fi
}

ui_checks() {
  (cd "$ROOT/ui" && npm ci && npm run check && npm test && npm run build)
}

crate_checks() {
  cargo clippy --all-targets --all-features -- -D warnings &&
    cargo test --all-features
}

tauri_checks() {
  cargo clippy -p altrbox --all-targets --all-features -- -D warnings &&
    cargo test -p altrbox --all-features
}

# Independientes: formato, búsqueda, crates e interfaz.
run_job fmt cargo fmt --check
run_job expunge "$PYTHON" "$ROOT/scripts/forbid-expunge.py"
run_job crates crate_checks
run_job ui ui_checks

wait_job fmt
wait_job expunge
wait_job crates
wait_job ui

# src-tauri necesita ui/dist.
if [[ "$failed" -eq 0 ]]; then
  if tauri_checks >"$LOGDIR/tauri.log" 2>&1; then
    echo "OK  tauri"
  else
    echo "FALLO  tauri" >&2
    cat "$LOGDIR/tauri.log" >&2
    failed=1
  fi
else
  echo "Se omite la comprobación de src-tauri porque falló un paso previo." >&2
fi

exit "$failed"
