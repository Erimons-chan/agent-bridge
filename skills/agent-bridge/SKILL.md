---
name: agent-bridge
description: Send the current AI tool output to another tool or another computer via a one-time pairing code, or receive content into the clipboard. Use when the user says 发到另一个工具 / 传给同事 / 传给 Trae / bridge / 配对码发送 / 接收配对码, or wants to hand off output between Qoder, Trae, Cursor, or teammates' machines without multi-agent frameworks.
argument-hint: send <code> | recv
---

# agent-bridge

## Overview

Pairing-code transfer built on the `agent-bridge` CLI (Rust, MIT). Receiver
shows a one-time code; sender delivers text/files over an encrypted channel.
Works same-machine (any tool) and across LAN (any colleague).

## Locate the binary

Try in order, use the first that exists:
1. `agent-bridge` on PATH
2. `~/Desktop/github/agent-bridge/target/release/agent-bridge`

If neither exists, tell the user to build it:
`cd ~/Desktop/github/agent-bridge && cargo build --release` (needs Rust).

## Send (default flow)

1. Get the pairing code: ask the user (format `42-amber-fox`), or use `--tap`
   for BLE tap-to-read (an ESP32 dongle or the receiver's own Bluetooth via
   `recv --ble`; needs a `--features ble` build; never guess a code).
2. Send the content the user indicates (last output, a file, a directory,
   or the current clipboard):

```bash
# text via stdin (write multiline content to a temp file first, then pipe)
printf '%s' "$CONTENT" | agent-bridge send --code <code>
# file / whole directory / current clipboard
agent-bridge send --code <code> --file <path>
agent-bridge send --code <code> --dir <path>
agent-bridge send --code <code> --clipboard
# tap instead of a typed code (dongle or receiver running recv --ble)
agent-bridge send --tap --file <path>
# mDNS-blocked network: ask receiver for ip:port (recv --port 51234)
agent-bridge send --code <code> --addr <ip:port>
# one-to-many broadcast: comma-separated codes, same payload to each receiver
agent-bridge send --code "<code1>,<code2>" --file <path>
# cross-internet: both sides use the same self-hosted relay (agent-bridge relay --port 9000)
agent-bridge send --code <code> --relay <host:port> --file <path>
```

3. Report success/failure from stderr. "没有找到该配对码" means the code is
   wrong, expired, or the receiver is unreachable — ask the user to re-check.

## Receive

Run in background so the session stays usable, then surface the code:

```bash
agent-bridge recv --clipboard --ttl 300   # content lands in system clipboard
agent-bridge recv --out <path>            # file; directory transfers auto-extract
agent-bridge recv --exec "<cmd>"          # pipe straight into another program
agent-bridge recv --confirm               # operator approves each transfer
agent-bridge recv --count 5 --out <dir>   # team round-robin, fresh code per round
agent-bridge recv --clipboard --relay <host:port>  # receive via relay (sender must use same relay)
agent-bridge recv --ble --clipboard       # advertise code over own Bluetooth; sender uses --tap (ble feature)
```

Read the code from stderr and show it to the user prominently. After the
transfer completes, tell the user the content is in the clipboard (paste into
the target tool) or at the file path. Add `--qr` to also render a scannable QR.

## History (opt-in)

Add `--log` to recv/send to append metadata-only events to the local history;
review with `agent-bridge history` (or `-n 50`). The pairing code and payload
content are never logged.

## Notes

- Codes are single-use, expire in 5 minutes, max 5 wrong attempts.
- Same machine: no flags needed. LAN: both sides must be on the same network
  (mDNS); otherwise use `--addr` direct connect.
- Different networks/internet: run `agent-bridge relay --port 9000` on a host
  both sides reach, then both sides add `--relay host:9000`. Still E2E encrypted.
- Never print the code into logs meant for third parties; it grants one transfer.