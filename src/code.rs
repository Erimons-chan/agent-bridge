// Copyright (c) 2026 m15993185163
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! Pairing code generation, normalization and fingerprinting.
//!
//! Code format: `<0-99>-<word>-<word>` from a 256-word list (~22.6 bits).
//! The code is a SPAKE2 password, so it cannot be brute-forced offline;
//! the receiver additionally limits online attempts.

use anyhow::{bail, Result};
use rand::Rng;
use sha2::{Digest, Sha256};

pub const WORDS: [&str; 256] = [
    "acorn", "alarm", "alpha", "amber", "anchor", "apple", "arrow", "ash",
    "atom", "atlas", "aunt", "autumn", "avenue", "axiom", "azure", "armor",
    "banana", "basil", "beacon", "berry", "birch", "blade", "bloom", "bolt",
    "bonus", "boot", "boulder", "brave", "breeze", "brick", "bronze", "brook",
    "cabin", "cactus", "camel", "candle", "canyon", "carbon", "cedar", "chalk",
    "cherry", "chest", "cliff", "cloud", "clover", "cobalt", "comet", "coral",
    "daisy", "dawn", "delta", "denim", "desert", "dew", "diamond", "dolphin",
    "dome", "donkey", "dove", "dragon", "drift", "drum", "dune", "dusk",
    "eagle", "earth", "echo", "edge", "elder", "elm", "ember", "emerald",
    "engine", "envy", "epoch", "ether", "evening", "exit", "extra", "estate",
    "fable", "falcon", "fawn", "fern", "fiber", "field", "fig", "finch",
    "flame", "flint", "flora", "flute", "foam", "forest", "forge", "fox",
    "galaxy", "garden", "gate", "gazelle", "gem", "ginger", "glacier", "glade",
    "glow", "gnome", "gold", "goose", "grain", "grape", "grove", "gust",
    "habit", "harbor", "hawk", "hazel", "hedge", "heron", "hill", "holly",
    "honey", "hood", "hook", "horizon", "horn", "horse", "hover", "husk",
    "ibis", "ice", "igloo", "icon", "indigo", "inlet", "iris", "iron",
    "isle", "ivory", "ivy", "ink", "island", "impulse", "insect", "ion",
    "jade", "jaguar", "jasmine", "jaw", "jazz", "jelly", "jet", "jewel",
    "jigsaw", "jolly", "journal", "joy", "judge", "juice", "jungle", "juniper",
    "karma", "kayak", "keel", "kelp", "kettle", "key", "king", "kite",
    "kiwi", "knee", "knife", "knot", "koala", "krill", "kernel", "kind",
    "label", "lagoon", "lake", "lantern", "larch", "lava", "leaf", "lemon",
    "lens", "lichen", "lilac", "lily", "lime", "linen", "lion", "lotus",
    "magma", "mango", "maple", "marble", "marsh", "meadow", "melon", "mesa",
    "meteor", "mint", "mirror", "mist", "mole", "moss", "mountain", "mouse",
    "nail", "nectar", "needle", "neon", "nest", "nettle", "newt", "night",
    "nimble", "noble", "north", "nova", "nozzle", "nugget", "nutmeg", "nymph",
    "oak", "oasis", "ocean", "olive", "onion", "onyx", "opal", "orbit",
    "orchard", "ore", "osprey", "otter", "oval", "owl", "oxide", "oyster",
    "palm", "panda", "paper", "parcel", "peach", "pearl", "pebble", "pepper",
    "petal", "piano", "pine", "plum", "pollen", "pond", "poppy", "prism",
];

pub fn generate() -> String {
    let mut rng = rand::thread_rng();
    format!(
        "{}-{}-{}",
        rng.gen_range(0..100),
        WORDS[rng.gen_range(0..WORDS.len())],
        WORDS[rng.gen_range(0..WORDS.len())]
    )
}

pub fn normalize(input: &str) -> Result<String> {
    let lowered = input.trim().to_lowercase();
    let parts: Vec<&str> = lowered
        .split(|c: char| c == '-' || c.is_whitespace())
        .filter(|s| !s.is_empty())
        .collect();
    if parts.len() != 3 {
        bail!("配对码格式应为 数字-单词-单词，例如 42-amber-fox");
    }
    let n: u32 = parts[0]
        .parse()
        .map_err(|_| anyhow::anyhow!("配对码第一段应为 0-99 的数字"))?;
    if n > 99 {
        bail!("配对码数字段应在 0-99 之间");
    }
    if !WORDS.contains(&parts[1]) || !WORDS.contains(&parts[2]) {
        bail!("配对码包含未知单词，请核对接收方显示的码");
    }
    Ok(format!("{}-{}-{}", n, parts[1], parts[2]))
}

/// Public fingerprint of the code. Safe to broadcast (mDNS / BLE / NFC):
/// it lets a sender locate the receiver without revealing the code itself.
pub fn fingerprint(code: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"agent-bridge-code-v1:");
    h.update(code.as_bytes());
    hex::encode(&h.finalize()[..8])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn wordlist_is_256_unique_words() {
        assert_eq!(WORDS.len(), 256);
        let set: HashSet<_> = WORDS.iter().collect();
        assert_eq!(set.len(), 256);
    }

    #[test]
    fn generate_normalize_roundtrip() {
        for _ in 0..100 {
            let c = generate();
            assert_eq!(normalize(&c).unwrap(), c);
        }
    }

    #[test]
    fn normalize_accepts_spaces_and_case() {
        assert_eq!(normalize("  42 AMBER  fox ").unwrap(), "42-amber-fox");
        assert_eq!(normalize("007-amber-fox").unwrap(), "7-amber-fox");
    }

    #[test]
    fn normalize_rejects_bad_codes() {
        assert!(normalize("42-amber").is_err());
        assert!(normalize("100-amber-fox").is_err());
        assert!(normalize("42-notaword-fox").is_err());
        assert!(normalize("x-amber-fox").is_err());
    }

    #[test]
    fn fingerprint_is_stable_and_hex() {
        let f = fingerprint("42-amber-fox");
        assert_eq!(f.len(), 16);
        assert_eq!(f, fingerprint("42-amber-fox"));
        assert_ne!(f, fingerprint("43-amber-fox"));
    }
}