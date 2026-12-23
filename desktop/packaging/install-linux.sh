#!/usr/bin/env bash
# One-time Linux installer for the tinyasr-dictate release bundle.
# Copies the app to ~/.local/share/tinyasr-dictate, adds an application-menu launcher, an autostart entry and
# (if a Desktop folder exists) a desktop shortcut, then starts the app.
set -eu

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"
CONFIG_HOME="${XDG_CONFIG_HOME:-$HOME/.config}"
TARGET="$DATA_HOME/tinyasr-dictate"

if [ ! -f "$DIR/start-tinyasr-dictate.sh" ] && [ ! -f "$TARGET/start-tinyasr-dictate.sh" ]; then
  echo "start-tinyasr-dictate.sh not found in $DIR. Run this from the extracted tinyasr-dictate bundle." >&2
  exit 1
fi

mkdir -p "$TARGET"
if [ "$(cd "$DIR" && pwd -P)" != "$(cd "$TARGET" && pwd -P)" ]; then
  cp -a "$DIR/." "$TARGET/"
fi
chmod +x "$TARGET/start-tinyasr-dictate.sh" 2>/dev/null || true
[ -f "$TARGET/tinyasr-dictate" ] && chmod +x "$TARGET/tinyasr-dictate"

APPS="$DATA_HOME/applications"
AUTOSTART="$CONFIG_HOME/autostart"
mkdir -p "$APPS" "$AUTOSTART"

EXEC_PATH="$TARGET/start-tinyasr-dictate.sh"
ESC=${EXEC_PATH//\\/\\\\}
ESC=${ESC//\"/\\\"}
ESC=${ESC//\$/\\\$}
ESC=${ESC//%/%%}

write_desktop() {
  cat > "$1" <<EOF
[Desktop Entry]
Type=Application
Name=tinyasr Dictate
Name[fa]=دیکتهٔ tinyasr
Comment=Always-running dictation for Persian, Arabic, Russian and English
Comment[fa]=دیکتهٔ همیشه‌فعال برای فارسی، عربی، روسی و انگلیسی
Exec="$ESC"
Path=$TARGET
Icon=audio-input-microphone
Terminal=false
Categories=Utility;Accessibility;
StartupNotify=false
X-GNOME-Autostart-enabled=true
EOF
  chmod +x "$1"
}

write_desktop "$TARGET/tinyasr-dictate.desktop"
cp "$TARGET/tinyasr-dictate.desktop" "$APPS/tinyasr-dictate.desktop"
cp "$TARGET/tinyasr-dictate.desktop" "$AUTOSTART/tinyasr-dictate.desktop"

DESK=""
if command -v xdg-user-dir >/dev/null 2>&1; then
  DESK="$(xdg-user-dir DESKTOP 2>/dev/null || true)"
fi
[ -n "$DESK" ] || DESK="$HOME/Desktop"
if [ -d "$DESK" ]; then
  cp "$TARGET/tinyasr-dictate.desktop" "$DESK/tinyasr-dictate.desktop"
  chmod +x "$DESK/tinyasr-dictate.desktop"
  if command -v gio >/dev/null 2>&1; then
    gio set "$DESK/tinyasr-dictate.desktop" metadata::trusted true >/dev/null 2>&1 || true
  fi
fi

echo "Installed to $TARGET"
echo "Menu entry: $APPS/tinyasr-dictate.desktop (autostart: $AUTOSTART/tinyasr-dictate.desktop)"
"$TARGET/start-tinyasr-dictate.sh"
