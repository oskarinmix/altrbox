#!/usr/bin/env bash
# Format, clippy, tests and the EXPUNGE/\Deleted search.
set -u

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if command -v python3 >/dev/null 2>&1; then
  PYTHON=python3
elif command -v python >/dev/null 2>&1; then
  PYTHON=python
else
  echo "Python 3 is required to search for EXPUNGE and \\Deleted" >&2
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
    echo "FAIL  $name" >&2
    cat "$LOGDIR/$name.log" >&2
    annotate "$name" "$LOGDIR/$name.log"
    failed=1
  fi
}

# On GitHub, shows the lines that matter in the run summary, which needs no log access.
annotate() {
  [[ -n "${GITHUB_ACTIONS:-}" ]] || return 0
  local text
  text="$(grep -E -A6 '^error|FAILED|panicked|FAIL |Error:|npm error|^Diff|×' "$2" | head -60 | cut -c1-240)"
  [[ -n "$text" ]] || text="$(tail -30 "$2")"
  text="${text//'%'/%25}"
  text="${text//$'\r'/}"
  echo "::error title=$1::${text//$'\n'/%0A}"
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

# Independent: format, search, crates and interface.
run_job fmt cargo fmt --check
run_job expunge "$PYTHON" "$ROOT/scripts/forbid-expunge.py"
run_job crates crate_checks
run_job ui ui_checks

wait_job fmt
wait_job expunge
wait_job crates
wait_job ui

# src-tauri needs ui/dist.
if [[ "$failed" -eq 0 ]]; then
  if tauri_checks >"$LOGDIR/tauri.log" 2>&1; then
    echo "OK  tauri"
  else
    echo "FAIL  tauri" >&2
    cat "$LOGDIR/tauri.log" >&2
    annotate tauri "$LOGDIR/tauri.log"
    failed=1
  fi
else
  echo "Skipping the src-tauri check because an earlier step failed." >&2
fi

exit "$failed"
