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

1. Ask the user for the pairing code shown on the receiving side (format
   `42-amber-fox`). Never guess a code.
2. Send the content the user indicates (last output, a file, or selection):

```bash
# text via stdin (quote heredoc-safe: write content to a temp file first if multiline)
printf '%s' "$CONTENT" | agent-bridge send --code <code>
# file
agent-bridge send --code <code> --file <path>
# mDNS-blocked network: ask receiver for ip:port (recv --port 51234 prints it)
agent-bridge send --code <code> --addr <ip:port>
```

3. Report success/failure from stderr. "没有找到该配对码" means the code is
   wrong, expired, or the receiver is unreachable — ask the user to re-check.

## Receive

Run in background so the session stays usable, then surface the code:

```bash
agent-bridge recv --clipboard --ttl 300   # content lands in system clipboard
agent-bridge recv --out <path>            # or into a file
```

Read the code from stderr and show it to the user prominently. After the
transfer completes, tell the user the content is in the clipboard (paste into
the target tool) or at the file path. Add `--qr` to also render a scannable QR.

## Notes

- Codes are single-use, expire in 5 minutes, max 5 wrong attempts.
- Same machine: no flags needed. LAN: both sides must be on the same network
  (mDNS); otherwise use `--addr` direct connect.
- Never print the code into logs meant for third parties; it grants one transfer.