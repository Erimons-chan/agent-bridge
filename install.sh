#!/usr/bin/env bash
# agent-bridge one-command installer (macOS / Linux).
# Builds release binaries with tray + hardware + BLE support, installs them
# to ~/.local/bin, installs the Qoder/Claude skill, and on macOS packages
# the tray bot as a menu-bar .app.
set -euo pipefail
cd "$(dirname "$0")"

PREFIX="${PREFIX:-$HOME/.local}"
FEATURES="tray,hardware,ble"

command -v cargo >/dev/null || { echo "需要 Rust: https://rustup.rs"; exit 1; }

echo "==> 编译 release（features: $FEATURES）"
cargo build --release --features "$FEATURES"

echo "==> 安装二进制到 $PREFIX/bin"
mkdir -p "$PREFIX/bin"
install -m 755 target/release/agent-bridge "$PREFIX/bin/agent-bridge"
install -m 755 target/release/agent-bridge-tray "$PREFIX/bin/agent-bridge-tray"

echo "==> 安装 skill"
mkdir -p "$HOME/.qoder-cn/skills" "$HOME/.claude/skills"
cp -R skills/agent-bridge "$HOME/.qoder-cn/skills/"
cp -R skills/agent-bridge "$HOME/.claude/skills/"

if [[ "$(uname)" == "Darwin" ]]; then
  echo "==> 打包 macOS 菜单栏应用"
  bash scripts/make-macos-app.sh
fi

case ":$PATH:" in
  *":$PREFIX/bin:"*) ;;
  *) echo "提示: 把 $PREFIX/bin 加入 PATH（zsh: echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.zshrc）";;
esac

echo
echo "安装完成:"
echo "  CLI:      $PREFIX/bin/agent-bridge --help"
echo "  托盘 bot: $PREFIX/bin/agent-bridge-tray"
[[ "$(uname)" == "Darwin" ]] && echo "  macOS app: target/AgentBridge.app（拖进 /Applications，双击启动菜单栏图标）"
echo "  skill:    Qoder / Claude Code 里说「把输出发给同事，码是 xxx」"