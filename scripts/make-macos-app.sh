#!/usr/bin/env bash
# Package agent-bridge-tray as a macOS menu-bar app (LSUIElement, no Dock icon).
set -euo pipefail
cd "$(dirname "$0")/.."

APP="target/AgentBridge.app"
BIN="target/release/agent-bridge-tray"
[[ -f "$BIN" ]] || { echo "先运行: cargo build --release --features tray"; exit 1; }

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/agent-bridge-tray"

cat > "$APP/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>AgentBridge</string>
  <key>CFBundleDisplayName</key><string>AgentBridge</string>
  <key>CFBundleIdentifier</key><string>com.erimons-chan.agent-bridge</string>
  <key>CFBundleVersion</key><string>0.3.0</string>
  <key>CFBundleShortVersionString</key><string>0.3.0</string>
  <key>CFBundleExecutable</key><string>agent-bridge-tray</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

echo "已生成 $APP"
echo "  启动: open $APP"
echo "  常驻: 拖进 /Applications，系统设置 → 通用 → 登录项 里添加"