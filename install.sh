#!/usr/bin/env bash
# Install TubeDock for the current user:
#   - builds the release binary if needed
#   - installs the binary to ~/.local/bin/tubedock
#   - installs icons and a desktop entry so it shows up in the app launcher
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_SRC="$HERE/target/release/tubedock"
BIN_DST="$HOME/.local/bin/tubedock"
APPS="$HOME/.local/share/applications"
ICONS="$HOME/.local/share/icons/hicolor"

if [ ! -x "$BIN_SRC" ]; then
  echo "Building release binary…"
  (cd "$HERE" && cargo build --release)
fi

mkdir -p "$HOME/.local/bin" "$APPS" "$ICONS/256x256/apps" "$ICONS/64x64/apps"
install -m 755 "$BIN_SRC" "$BIN_DST"
install -m 644 "$HERE/assets/icon.png" "$ICONS/256x256/apps/tubedock.png"
install -m 644 "$HERE/assets/icon-64.png" "$ICONS/64x64/apps/tubedock.png"

cat > "$APPS/tubedock.desktop" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=TubeDock
GenericName=Video Downloader
Comment=yt-dlp, but pleasant — a modern desktop GUI for downloading videos and audio
Exec=$BIN_DST
Icon=tubedock
Terminal=false
Categories=Network;FileTransfer;Video;AudioVideo;
Keywords=video;audio;download;youtube;yt-dlp;playlist;mp3;
StartupWMClass=TubeDock
StartupNotify=true
EOF

if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APPS" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache -q "$ICONS" >/dev/null 2>&1 || true
fi

echo "Installed:"
echo "  $BIN_DST"
echo "  $APPS/tubedock.desktop"
echo "  $ICONS/256x256/apps/tubedock.png"
echo
echo "Run it from your app launcher, or just type: tubedock"
