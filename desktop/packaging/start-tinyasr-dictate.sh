#!/usr/bin/env bash
# Double-click launcher for tinyasr-dictate on Linux.
# Starts the background dictation app with the models folder that ships next to it.
set -u

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

find_bin() {
  local p
  for p in \
    "$DIR/tinyasr-dictate" \
    "$DIR/../target/release/tinyasr-dictate" \
    "$DIR/target/release/tinyasr-dictate" \
    "$DIR/desktop/target/release/tinyasr-dictate"; do
    if [ -x "$p" ]; then printf '%s\n' "$p"; return 0; fi
  done
  return 1
}

find_models() {
  local p
  for p in \
    "$DIR/models" \
    "$DIR/../../models" \
    "$DIR/../models" \
    "$DIR/desktop/models"; do
    if [ -f "$p/fa.tzf.gz" ] || [ -f "$p/fa.tzf" ]; then printf '%s\n' "$p"; return 0; fi
  done
  return 1
}

notify() {
  local title="$1" body="$2" level="${3:-info}"
  if command -v notify-send >/dev/null 2>&1; then
    notify-send -a tinyasr-dictate -u "$level" "$title" "$body" >/dev/null 2>&1 || true
  elif command -v zenity >/dev/null 2>&1; then
    if [ "$level" = "error" ]; then zenity --error --no-wrap --text="$title: $body" >/dev/null 2>&1 || true
    else zenity --info --no-wrap --text="$title: $body" >/dev/null 2>&1 || true; fi
  fi
}

if ! BIN="$(find_bin)"; then
  msg="tinyasr-dictate executable not found next to $DIR. Extract the release bundle or build it with: cargo build --release --manifest-path desktop/Cargo.toml"
  echo "$msg" >&2
  notify "tinyasr-dictate" "$msg" error
  exit 1
fi

if ! MODELS="$(find_models)"; then
  msg="models folder not found next to $DIR (need fa.tzf.gz, ar.tzf.gz, en-ru-uk.tzf.gz, tinylid.bin.gz, silero_vad.onnx.gz)."
  echo "$msg" >&2
  notify "tinyasr-dictate" "$msg" error
  exit 1
fi

if command -v pgrep >/dev/null 2>&1 && pgrep -x tinyasr-dictate >/dev/null 2>&1; then
  echo "tinyasr-dictate is already running."
  notify "tinyasr-dictate" "Already running — press Ctrl+Alt+Space to dictate." info
  exit 0
fi

LOG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/tinyasr-dictate"
mkdir -p "$LOG_DIR" 2>/dev/null || true
LOG="$LOG_DIR/launcher.log"

cd "$DIR" || exit 1
nohup "$BIN" --models-dir "$MODELS" >>"$LOG" 2>&1 &
PID=$!
disown "$PID" 2>/dev/null || true
sleep 1

if kill -0 "$PID" 2>/dev/null; then
  msg="Started — press Ctrl+Alt+Space to start/stop dictation."
  echo "$msg"
  notify "tinyasr-dictate" "$msg" info
  exit 0
fi

TAIL="$(tail -n 8 "$LOG" 2>/dev/null || true)"
msg="tinyasr-dictate failed to start. See $LOG${TAIL:+\\n$TAIL}"
echo "$msg" >&2
notify "tinyasr-dictate" "$msg" error
exit 1
