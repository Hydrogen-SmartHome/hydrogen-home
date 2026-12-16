#!/usr/bin/env bash
# Measure startup time and idle memory of a Hydrogen binary.
#   scripts/bench.sh [path/to/hydrogen] [max-rss-mb]
# Prints a JSON line; exits 1 if idle RSS exceeds the limit. Works on Linux (incl.
# Raspberry Pi) and macOS. Starts the demo home, the embedded broker and the
# mqtt-discovery integration, so the number reflects a realistic install.
set -euo pipefail

BIN="${1:-target/release/hydrogen}"
LIMIT_MB="${2:-50}"
IDLE_S="${IDLE_S:-30}"
PORT="${PORT:-18990}"
MQTT_PORT="${MQTT_PORT:-18991}"
DATA="$(mktemp -d)"
trap 'kill "$PID" 2>/dev/null || true; wait "$PID" 2>/dev/null || true; rm -rf "$DATA"' EXIT

now_ms() { python3 -c 'import time; print(int(time.time() * 1000))'; }
rss_kb() {
  if [ -r "/proc/$1/status" ]; then awk '/VmRSS/ {print $2}' "/proc/$1/status"; else ps -o rss= -p "$1" | tr -d ' '; fi
}

START=$(now_ms)
"$BIN" --data "$DATA" --demo --bind "127.0.0.1:$PORT" --mqtt-bind "127.0.0.1:$MQTT_PORT" --integration mqtt-discovery >"$DATA/log" 2>&1 &
PID=$!
until curl -fsS "http://127.0.0.1:$PORT/api/health" >/dev/null 2>&1; do
  kill -0 "$PID" 2>/dev/null || { cat "$DATA/log"; echo "hydrogen exited" >&2; exit 1; }
  sleep 0.02
done
READY=$(( $(now_ms) - START ))

sleep "$IDLE_S"
CORE_KB=$(rss_kb "$PID")
CHILD_KB=0
for c in $(pgrep -P "$PID" || true); do CHILD_KB=$(( CHILD_KB + $(rss_kb "$c") )); done
CORE_MB=$(awk "BEGIN {printf \"%.1f\", $CORE_KB / 1024}")
TOTAL_MB=$(awk "BEGIN {printf \"%.1f\", ($CORE_KB + $CHILD_KB) / 1024}")

echo "{\"startup_ms\": $READY, \"idle_rss_mb\": $CORE_MB, \"idle_rss_with_integrations_mb\": $TOTAL_MB, \"limit_mb\": $LIMIT_MB, \"arch\": \"$(uname -m)\"}"
if awk "BEGIN {exit !($CORE_MB > $LIMIT_MB)}"; then
  echo "idle RSS ${CORE_MB} MB is over the ${LIMIT_MB} MB budget" >&2
  exit 1
fi
