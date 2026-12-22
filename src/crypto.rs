// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! SPAKE2 key agreement over the pairing code, then a ChaCha20-Poly1305
//! secure channel with per-direction keys and counter nonces.

use anyhow::{bail, Result};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};

pub const CONFIRM_MAGIC: &[u8] = b"agent-bridge-confirm-v1";

const ID_SENDER: &[u8] = b"agent-bridge:sender";
const ID_RECEIVER: &[u8] = b"agent-bridge:receiver";

pub fn start_sender(code: &str) -> (Spake2<Ed25519Group>, Vec<u8>) {
    Spake2::<Ed25519Group>::start_a(
        &Password::new(code.as_bytes()),
        &Identity::new(ID_SENDER),
        &Identity::new(ID_RECEIVER),
    )
}

pub fn start_receiver(code: &str) -> (Spake2<Ed25519Group>, Vec<u8>) {
    Spake2::<Ed25519Group>::start_b(
        &Password::new(code.as_bytes()),
        &Identity::new(ID_SENDER),
        &Identity::new(ID_RECEIVER),
    )
}

fn subkey(root: &[u8], info: &[u8]) -> [u8; 32] {
    let hk = Hkdf::<Sha256>::new(None, root);
    let mut okm = [0u8; 32];
    hk.expand(info, &mut okm).expect("32 bytes is valid");
    okm
}

pub struct SecureChannel {
    tx: ChaCha20Poly1305,
    rx: ChaCha20Poly1305,
    tx_ctr: u64,
    rx_ctr: u64,
}

impl SecureChannel {
    pub fn new(root_key: &[u8], is_sender: bool) -> Self {
        let s2r = subkey(root_key, b"agent-bridge sender->receiver");
        let r2s = subkey(root_key, b"agent-bridge receiver->sender");
        let (tx, rx) = if is_sender { (s2r, r2s) } else { (r2s, s2r) };
        Self {
            tx: ChaCha20Poly1305::new(Key::from_slice(&tx)),
            rx: ChaCha20Poly1305::new(Key::from_slice(&rx)),
            tx_ctr: 0,
            rx_ctr: 0,
        }
    }

    pub fn seal(&mut self, plaintext: &[u8]) -> Result<Vec<u8>> {
        let nonce = nonce_from_counter(self.tx_ctr);
        self.tx_ctr += 1;
        self.tx
            .encrypt(&nonce, plaintext)
            .map_err(|_| anyhow::anyhow!("encryption failed"))
    }

    pub fn open(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>> {
        let nonce = nonce_from_counter(self.rx_ctr);
        let pt = self
            .rx
            .decrypt(&nonce, ciphertext)
            .map_err(|_| anyhow::anyhow!("decryption failed (wrong code or tampered data)"))?;
        self.rx_ctr += 1;
        Ok(pt)
    }
}

fn nonce_from_counter(counter: u64) -> Nonce {
    let mut n = [0u8; 12];
    n[4..].copy_from_slice(&counter.to_be_bytes());
    *Nonce::from_slice(&n)
}

pub fn check_confirm(plaintext: &[u8]) -> Result<()> {
    if plaintext != CONFIRM_MAGIC {
        bail!("key confirmation mismatch");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(code_a: &str, code_b: &str) -> (SecureChannel, SecureChannel) {
        let (sa, msg_a) = start_sender(code_a);
        let (sb, msg_b) = start_receiver(code_b);
        let key_a = sa.finish(&msg_b).unwrap();
        let key_b = sb.finish(&msg_a).unwrap();
        (
            SecureChannel::new(&key_a, true),
            SecureChannel::new(&key_b, false),
        )
    }

    #[test]
    fn matching_codes_exchange_data() {
        let (mut sender, mut receiver) = pair("42-amber-fox", "42-amber-fox");
        for i in 0..10u32 {
            let msg = format!("hello {}", i);
            let ct = sender.seal(msg.as_bytes()).unwrap();
            assert_eq!(receiver.open(&ct).unwrap(), msg.as_bytes());
            let ack = receiver.seal(b"ok").unwrap();
            assert_eq!(sender.open(&ack).unwrap(), b"ok");
        }
    }

    #[test]
    fn wrong_code_fails_decryption() {
        let (mut sender, mut receiver) = pair("42-amber-fox", "43-amber-fox");
        let ct = sender.seal(CONFIRM_MAGIC).unwrap();
        assert!(receiver.open(&ct).is_err());
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let (mut sender, mut receiver) = pair("42-amber-fox", "42-amber-fox");
        let mut ct = sender.seal(b"secret").unwrap();
        ct[0] ^= 0xff;
        assert!(receiver.open(&ct).is_err());
    }
}
