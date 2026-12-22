// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! Wire framing and payload header.
//!
//! Frame = u32 big-endian length + bytes. After the SPAKE2 handshake all
//! frames are sealed with the secure channel. An empty sealed frame marks
//! end-of-payload; it is followed by a sealed SHA-256 hex digest frame.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

pub const MAX_FRAME: usize = 2 * 1024 * 1024;
pub const CHUNK_SIZE: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Header {
    /// "text" or "file"
    pub kind: String,
    pub name: Option<String>,
    pub size: Option<u64>,
}

pub fn write_frame(w: &mut impl Write, data: &[u8]) -> Result<()> {
    if data.len() > MAX_FRAME {
        bail!("frame too large");
    }
    w.write_all(&(data.len() as u32).to_be_bytes())?;
    w.write_all(data)?;
    w.flush()?;
    Ok(())
}

pub fn read_frame(r: &mut impl Read) -> Result<Vec<u8>> {
    let mut len_buf = [0u8; 4];
    r.read_exact(&mut len_buf)?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_FRAME {
        bail!("frame too large: {} bytes", len);
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf)?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn frame_roundtrip() {
        let mut buf = Vec::new();
        write_frame(&mut buf, b"hello").unwrap();
        write_frame(&mut buf, b"").unwrap();
        let mut r = Cursor::new(buf);
        assert_eq!(read_frame(&mut r).unwrap(), b"hello");
        assert_eq!(read_frame(&mut r).unwrap(), b"");
    }

    #[test]
    fn oversized_frame_rejected() {
        let mut buf = Vec::new();
        buf.extend_from_slice(&u32::MAX.to_be_bytes());
        assert!(read_frame(&mut Cursor::new(buf)).is_err());
    }

    #[test]
    fn header_json_roundtrip() {
        let h = Header {
            kind: "file".into(),
            name: Some("a.txt".into()),
            size: Some(3),
        };
        let s = serde_json::to_vec(&h).unwrap();
        let h2: Header = serde_json::from_slice(&s).unwrap();
        assert_eq!(h2.name.as_deref(), Some("a.txt"));
    }
}
