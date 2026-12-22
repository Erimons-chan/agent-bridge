#!/usr/bin/env bash
# Simulate two isolated computers with Docker containers and verify
# cross-machine transfer, plus macOS-host -> Linux-container cross-OS transfer.
# Received files land in host-mounted dirs so verification works even though
# the receiver exits (and its container stops) after a single-use transfer.
# Requires: docker (OrbStack / Docker Desktop). Set FORCE=1 to rebuild Linux bin.
set -euo pipefail
cd "$(dirname "$0")/.."
command -v docker >/dev/null || { echo "需要 docker"; exit 1; }

mkdir -p dist
SIM_OUT=$(mktemp -d /tmp/agent-bridge-sim-XXXXXX)
cleanup() {
  docker rm -f ab-bob ab-bob2 >/dev/null 2>&1 || true
  docker network rm ab-sim-net >/dev/null 2>&1 || true
}
trap cleanup EXIT
cleanup

if [[ "${FORCE:-0}" == "1" || ! -x dist/agent-bridge-linux ]]; then
  echo "==> [1/4] 在 rust 容器内编译 Linux 二进制（与宿主 macOS 产物隔离）"
  docker run --rm \
    -v "$PWD":/src -w /src \
    -v agent-bridge-cargo:/root/.cargo/registry \
    -v "$HOME/.cargo/config.toml":/root/.cargo/config.toml:ro \
    -e CARGO_TARGET_DIR=/tmp/target \
    rust:1-slim-bookworm \
    bash -c "cargo build --release && cp /tmp/target/release/agent-bridge /src/dist/agent-bridge-linux"
else
  echo "==> [1/4] 复用已有 Linux 二进制 dist/agent-bridge-linux（FORCE=1 可重编）"
fi

echo "==> [2/4] 模拟两台电脑：Alice(发送) → Bob(接收)，隔离容器网络"
docker network create ab-sim-net >/dev/null
docker run -d --name ab-bob --network ab-sim-net \
  -v "$PWD/dist":/bridge:ro -v "$SIM_OUT":/out \
  debian:bookworm-slim \
  /bridge/agent-bridge-linux recv --port 51234 --out /out/bob.txt --ttl 120 >/dev/null
for _ in $(seq 1 60); do docker logs ab-bob 2>&1 | grep -q "配对码:" && break; sleep 0.5; done
CODE=$(docker logs ab-bob 2>&1 | grep "配对码:" | head -1 | awk '{print $2}')
BOB_IP=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' ab-bob)
echo "    Bob: ip=$BOB_IP code=$CODE"
docker run --rm --name ab-alice --network ab-sim-net \
  -v "$PWD/dist":/bridge:ro debian:bookworm-slim \
  /bridge/agent-bridge-linux send --code "$CODE" --addr "$BOB_IP:51234" \
  --text "Hello from Alice's isolated machine"
for _ in $(seq 1 40); do [[ -s "$SIM_OUT/bob.txt" ]] && break; sleep 0.25; done
grep -q "Hello from Alice's isolated machine" "$SIM_OUT/bob.txt" \
  || { echo "FAIL: Bob 未收到预期内容"; exit 1; }
echo "    Bob 收到: $(cat "$SIM_OUT/bob.txt") ✔"

echo "==> [3/4] macOS 宿主 → Linux 容器（跨操作系统）"
if [[ -x target/release/agent-bridge ]]; then
  docker run -d --name ab-bob2 --network ab-sim-net \
    -p 127.0.0.1:51235:51234 \
    -v "$PWD/dist":/bridge:ro -v "$SIM_OUT":/out \
    debian:bookworm-slim \
    /bridge/agent-bridge-linux recv --port 51234 --out /out/host.txt --ttl 120 >/dev/null
  for _ in $(seq 1 60); do docker logs ab-bob2 2>&1 | grep -q "配对码:" && break; sleep 0.5; done
  CODE2=$(docker logs ab-bob2 2>&1 | grep "配对码:" | head -1 | awk '{print $2}')
  target/release/agent-bridge send --code "$CODE2" --addr 127.0.0.1:51235 \
    --text "macOS host -> Linux container"
  for _ in $(seq 1 40); do [[ -s "$SIM_OUT/host.txt" ]] && break; sleep 0.25; done
  grep -q "macOS host -> Linux container" "$SIM_OUT/host.txt" \
    || { echo "FAIL: 容器未收到宿主内容"; exit 1; }
  echo "    容器收到: $(cat "$SIM_OUT/host.txt") ✔"
else
  echo "    跳过（先 cargo build --release）"
fi

echo "==> [4/4] 清理容器与网络"
rm -rf "$SIM_OUT"
echo "全部模拟通过 ✔"