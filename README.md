# agent-bridge

**Hand off any AI tool's output to any other tool — on one machine, across the LAN, or with a hardware tap.**

[![CI](https://github.com/Erimons-chan/agent-bridge/actions/workflows/ci.yml/badge.svg)](https://github.com/Erimons-chan/agent-bridge/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.75%2B-orange.svg)](https://www.rust-lang.org)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-lightgrey.svg)]()
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)]()

English | [简体中文](README.zh-CN.md)

You run Qoder, Trae, Cursor, Claude Code side by side — or your team runs different tools on different machines. agent-bridge moves output between them with a **one-time pairing code**: no servers, no accounts, no IP addresses, no multi-agent framework. A single ~1 MB Rust binary, end-to-end encrypted, with a menu-bar bot, an installable AI skill, and ESP32 BLE/NFC "tap to transfer" support.

```mermaid
flowchart LR
    subgraph Machine A ["Sender (Qoder / colleague A)"]
        T1[AI tool output] --> S["agent-bridge send"]
        D1[BLE dongle] -. tap: read code .-> S
    end
    subgraph Machine B ["Receiver (Trae / colleague B)"]
        R["agent-bridge recv"] --> C[Clipboard]
        R --> F[File / directory]
        R --> E["--exec: next program"]
        D2[BLE dongle] -. advertise code .-> R
    end
    S == "SPAKE2 + ChaCha20-Poly1305<br/>local socket / LAN TCP" ==> R
    R -. shows .-> CODE["one-time code<br/>42-amber-fox"]
    CODE -. "typed / chat / QR / NFC / BLE" .-> S
```

## Features

- **One-time pairing code** (`42-amber-fox`) — single-use, 5-minute TTL, 5 wrong attempts then abort
- **Zero-config discovery** — same machine via local registry; LAN via mDNS (broadcasts only the code's *fingerprint*, never the code)
- **End-to-end encryption** — SPAKE2 PAKE (short codes can't be brute-forced offline) + ChaCha20-Poly1305 with per-direction keys
- **Any payload** — text, files (streamed, unlimited size), whole directories (auto tar/extract), clipboard-to-clipboard
- **Any sink** — stdout pipe, file, system clipboard, or `--exec` straight into the next program
- **Menu-bar bot** — one click: receive → clipboard → system notification (pure Rust, no web stack)
- **Installable AI skill** — say "send this to my colleague, code is 42-amber-fox" inside Qoder / Claude Code
- **Hardware tap** — ESP32 dongle advertises over BLE; `send --tap` reads the code at ~10–20 cm proximity; NFC tag support in firmware
- **Network fallbacks** — `--addr ip:port` direct connect for mDNS-blocked corporate networks; works over Tailscale/ZeroTier
- **Opt-in audit log** — `recv/send --log` records metadata-only history; `agent-bridge history` reviews it (never logs the code or content)

## Install

```bash
git clone https://github.com/Erimons-chan/agent-bridge.git
cd agent-bridge
./install.sh          # builds, installs to ~/.local/bin, installs skill, packages macOS .app
```

Requires [Rust](https://rustup.rs) 1.75+. Manual alternative:

```bash
cargo build --release --features tray,hardware,ble
# binaries: target/release/agent-bridge, target/release/agent-bridge-tray
```

On macOS the installer also produces `target/AgentBridge.app` — drag it to `/Applications` for a menu-bar icon (add to Login Items to keep it running).

## Quick start (30 seconds)

**Receiver** (Trae side, or any terminal):

```bash
agent-bridge recv --clipboard
#   Pairing code:  42-amber-fox
#   Valid 300s · single-use · local + LAN · waiting…
```

**Sender** (Qoder side):

```bash
echo "refactor suggestion: ..." | agent-bridge send --code 42-amber-fox
```

Content lands in the receiver's clipboard — paste into the target tool. Done.

## Usage

### `recv` — receive side

| Flag | Effect |
|---|---|
| *(default)* | payload → stdout (pipeable) |
| `--out <path>` | write file; for directory transfers, extract into this directory |
| `--clipboard` | write system clipboard (UTF-8 text) |
| `--exec <cmd>` | pipe payload into a shell command's stdin (`sh -c` on Unix, `cmd /C` on Windows) |
| `--confirm` | operator approves each transfer (shows source + metadata) |
| `--count <n>` | receive n rounds, fresh code each round |
| `--qr` | render scannable QR of the code in the terminal |
| `--no-lan` | local-only, disable mDNS |
| `--port <p>` | fixed listen port (pair with `send --addr`) |
| `--ttl <secs>` | code lifetime (default 300) |
| `--serial <dev>` | write code to hardware dongle (feature `hardware`) |
| `--log` | append this transfer's metadata to the local history log |

### `send` — sender side

| Flag | Effect |
|---|---|
| `--code <code>` | pairing code (case/space tolerant) |
| `--tap` | **hardware tap**: BLE-scan nearby dongle, read code at proximity (feature `ble`) |
| `--rssi <dBm>` | tap proximity threshold (default −55 ≈ 10–20 cm) |
| `--text <t>` / `--file <p>` / `--dir <p>` / `--clipboard` | payload source (default: stdin) |
| `--addr <ip:port>` | skip discovery, direct connect |
| `--local` | same-machine only |
| `--timeout <secs>` | discovery timeout (default 15) |
| `--log` | append this transfer's metadata to the local history log |

### Recipes

```bash
# clipboard → clipboard across machines (copy in tool A, paste in tool B)
agent-bridge recv --clipboard                          # machine B
agent-bridge send --code 42-amber-fox --clipboard      # machine A

# whole project directory
agent-bridge recv --out ./incoming                     # B: auto-extracts
agent-bridge send --code 42-amber-fox --dir ./src      # A

# automation: received output goes straight into another program
agent-bridge recv --exec "jq .action"

# paranoid mode: approve every incoming transfer
agent-bridge recv --clipboard --confirm

# team round-robin: 5 colleagues send one after another
agent-bridge recv --out ./inbox --count 5

# corporate network blocks mDNS
agent-bridge recv --port 51234                         # B: tell A your IP
agent-bridge send --code 42-amber-fox --addr 10.0.0.5:51234

# hardware tap (dongle on B, built-in BLE on A)
agent-bridge recv --clipboard --serial /dev/cu.usbmodem1101   # B
agent-bridge send --tap --clipboard                           # A: bring close, tap
```

Shell completions: `agent-bridge completions zsh > _agent-bridge` (bash/zsh/fish/elvish/powershell).

### Transfer history (opt-in)

Off by default. Add `--log` to either side to append one JSON line per event to
`~/.agent-bridge/history.jsonl`:

```bash
agent-bridge recv --clipboard --log        # B
agent-bridge send --code 42-amber-fox --text "..." --log   # A
agent-bridge history                       # last 20 events; -n 50 for more
```

Each record holds **metadata only**: UTC time, direction, code *fingerprint*
(never the code), kind/name/size, peer address, payload SHA-256, destination,
and result (`ok` / `rejected` / `wrong-code`). Payload content is never written.
Failed log writes warn but never break a transfer. Set `AGENT_BRIDGE_HOME` to
relocate all local state (history + session registry).

## How it works

```mermaid
sequenceDiagram
    participant S as Sender
    participant D as Discovery (registry / mDNS)
    participant R as Receiver
    R->>R: generate code 42-amber-fox
    R->>D: publish SHA-256 fingerprint (never the code)
    R-->>S: code via human / chat / QR / NFC / BLE tap
    S->>D: lookup fingerprint of typed code
    D-->>S: receiver address
    S->>R: TCP connect + SPAKE2 message
    R-->>S: SPAKE2 message
    Note over S,R: both derive session keys — wrong code ⇒ different keys
    S->>R: encrypted confirm
    R-->>S: status 1 (authenticated)
    S->>R: encrypted header + 1 MiB chunks + EOF + SHA-256
    R-->>S: encrypted ack (after checksum + size verify)
    R->>R: sink payload, tear down code (single-use)
```

### Security model

| Threat | Mitigation |
|---|---|
| Offline brute force of short code | SPAKE2 PAKE — code never crosses the wire; captured traffic yields nothing to crack |
| Online guessing | ≤5 wrong attempts per code, then abort; 5-min TTL; single use |
| LAN eavesdropping | ChaCha20-Poly1305 AEAD, independent per-direction keys, counter nonces |
| Discovery leakage | mDNS/BLE advertise only a SHA-256 fingerprint of the code |
| Tampering / corruption | AEAD tags + whole-payload SHA-256 + declared-size check |
| Man-in-the-middle | SPAKE2 is MITM-resistant without the code |
| Malicious sender / phishing | `--confirm` shows source address + metadata before accepting |

Code space ≈ 22.6 bits (100 × 256 words × 256 words) — same security class as magic-wormhole, given the online limits.

## Menu-bar bot

```bash
agent-bridge-tray        # or open target/AgentBridge.app on macOS
```

Menu: **Start receiving → clipboard** / Stop / Quit. Incoming content triggers a system notification; the pairing code appears in the tooltip and a notification. Pure Rust (`tao` + `tray-icon`), macOS / Windows / Linux.

## AI skill

`skills/agent-bridge/` installs into Qoder (`~/.qoder-cn/skills/`) or Claude Code (`~/.claude/skills/`) — `install.sh` does it for you. Then inside the conversation: *"send this output to my colleague, the code is 42-amber-fox"* just works.

## Hardware: tap to transfer

**The tap carries the code (~15 bytes); bulk content travels over WiFi/LAN.** See [docs/HARDWARE.md](docs/HARDWARE.md) and [firmware/](firmware/).

| Tier | Hardware | Cost | Status |
|---|---|---|---|
| 0 | QR on screen (`recv --qr`), phone scans | $0 | ✅ shipped |
| 1 | Phone NFC reads NTAG sticker written by dongle | ~$0.5/tag | 🔧 firmware ready |
| 2 | ESP32-C3 dongle: BLE advertise + `send --tap` | ~$3/board | ✅ host side shipped, firmware skeleton |
| 3 | ESP32 + PN532: dynamic NFC tag rewriting | ~$5 extra | 🔧 firmware skeleton |

```bash
# receiver machine: dongle plugged in, firmware flashed (firmware/README.md)
agent-bridge recv --clipboard --serial /dev/cu.usbmodem1101
# sender machine: bring laptops/dongles close (~10-20 cm)
agent-bridge send --tap --file report.pdf
```

## Scenarios

Full matrix — local cross-tool, LAN teammates, restricted networks, overlay networks (Tailscale), mobile/QR, NFC/BLE tap, air-gapped, CI handoff, team rounds — in [docs/SCENARIOS.md](docs/SCENARIOS.md).

## FAQ

- **"receiver not found"** — code expired/typo, receiver not running, or mDNS blocked → use `--addr`.
- **Different subnets / internet?** — not natively yet; use Tailscale/ZeroTier + `--addr` today, a relay server is on the roadmap (payload stays E2E encrypted).
- **Huge files?** — streamed in 1 MiB encrypted chunks with progress; no size limit, no full buffering.
- **Is the clipboard safe?** — content is encrypted in transit; the clipboard itself is as private as your OS session. Use `--out` for sensitive material.

## Roadmap

- [x] v0.1 core: local + LAN, code-based encrypted transfer
- [x] v0.2 QR, `--addr`, tray bot, skill, dongle serial hook
- [x] v0.3 clipboard→clipboard, directories, `--exec`, `--confirm`, `--count`, progress, BLE `--tap`, completions, CI
- [x] opt-in transfer history (`recv/send --log`, `agent-bridge history`)
- [ ] v0.4 NFC dynamic tags on real hardware, built-in-BLE peripheral mode
- [ ] v0.5 optional relay for cross-internet (E2E encrypted), one-to-many broadcast
- [ ] packaged releases (Homebrew / winget / .deb)

## Development

```bash
cargo test                              # 21 tests: unit + real-TCP end-to-end
cargo test --features hardware,tray,ble
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Architecture: `code` (pairing codes) · `crypto` (SPAKE2 + AEAD channel) · `proto` (framing) · `rendezvous` (discovery) · `transfer` (pipeline) · `history` (opt-in audit log) · `tap` (BLE) — discovery and transport are decoupled so new code carriers (NFC, QR, relay) plug in without touching the encrypted core.

Cross-machine transfer is verified in CI-style Docker simulation (two isolated Linux containers + macOS host, see `scripts/docker-sim.sh`).

## License

[MIT](LICENSE) © 2026 Erimons-chan