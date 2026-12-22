// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! agent-bridge: pairing-code based secure output transfer between AI tools.
//!
//! Receiver: `agent-bridge recv` prints a one-time code.
//! Sender:   `agent-bridge send --code <code>` delivers stdin/text/file.
//!
//! Same machine discovery uses a registry file; LAN discovery uses mDNS.
//! The code is a SPAKE2 password; all payload data is encrypted end-to-end
//! with ChaCha20-Poly1305. See docs/HARDWARE.md for BLE/NFC tap-to-transfer
//! design built on the same code-based protocol.

pub mod code;
pub mod crypto;
pub mod history;
#[cfg(feature = "ble")]
pub mod peripheral;
pub mod proto;
pub mod relay;
pub mod rendezvous;
#[cfg(feature = "ble")]
pub mod tap;
pub mod transfer;

pub use transfer::{recv, send, RecvOptions, RecvOutcome, SendOptions};
