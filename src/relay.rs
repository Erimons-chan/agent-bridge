// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! Self-hostable rendezvous relay for cross-internet transfers.
//!
//! The relay only ever sees code fingerprints and ciphertext: SPAKE2 and
//! payload encryption stay end-to-end between sender and receiver. Run
//! `agent-bridge relay --port 9000` on any host both sides can reach (VPS,
//! Tailscale node, ...), then both sides add `--relay <host:9000>`.
//!
//! Wire protocol: first frame is `REG <fp>` (receiver) or `SEND <fp>`
//! (sender). Server replies `registered` / `paired` / `no-receiver` / `busy`,
//! then pipes raw bytes between the paired sockets — the normal transfer
//! protocol flows through unchanged. Slots are single-use and expire.

use crate::proto;
use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::io;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

pub enum Role {
    Register,
    Send,
}

/// Client side: connect to a relay and claim a fingerprint slot.
pub fn connect(addr: SocketAddr, fp: &str, role: Role) -> Result<TcpStream> {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(10))
        .with_context(|| format!("无法连接中继 {}", addr))?;
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    stream.set_write_timeout(Some(Duration::from_secs(30)))?;
    let msg = match role {
        Role::Register => format!("REG {}", fp),
        Role::Send => format!("SEND {}", fp),
    };
    proto::write_frame(&mut stream, msg.as_bytes())?;
    let status = proto::read_frame(&mut stream)?;
    match status.as_slice() {
        b"registered" | b"paired" => {}
        b"no-receiver" => bail!("中继上没有该配对码的接收方（码过期/输错，或接收方未连中继）"),
        b"busy" => bail!("中继上已有同名指纹的接收方在等待"),
        other => bail!("中继返回异常状态: {}", String::from_utf8_lossy(other)),
    }
    stream.set_nodelay(true)?;
    Ok(stream)
}

struct Pending {
    stream: TcpStream,
    since: Instant,
}

pub fn serve(port: u16, ttl: Duration) -> Result<()> {
    let listener = TcpListener::bind(("0.0.0.0", port)).context("cannot bind relay port")?;
    eprintln!(
        "中继监听 0.0.0.0:{} · 槽位 {} 秒过期 · 只转发指纹与密文",
        listener.local_addr()?.port(),
        ttl.as_secs()
    );
    serve_on(listener, ttl)
}

pub fn serve_on(listener: TcpListener, ttl: Duration) -> Result<()> {
    let waiting: Arc<Mutex<HashMap<String, Pending>>> = Arc::new(Mutex::new(HashMap::new()));
    for conn in listener.incoming() {
        let mut stream = conn?;
        let waiting = Arc::clone(&waiting);
        thread::spawn(move || {
            let _ = handle_conn(&mut stream, waiting, ttl);
        });
    }
    Ok(())
}

fn handle_conn(
    stream: &mut TcpStream,
    waiting: Arc<Mutex<HashMap<String, Pending>>>,
    ttl: Duration,
) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30)))?;
    let msg = proto::read_frame(stream)?;
    let text = String::from_utf8_lossy(&msg).into_owned();
    let mut parts = text.splitn(2, ' ');
    let verb = parts.next().unwrap_or("");
    let fp = parts.next().unwrap_or("").trim().to_string();
    if fp.is_empty() || fp.len() > 64 || !fp.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("bad relay request");
    }
    match verb {
        "REG" => {
            let mut map = waiting.lock().unwrap();
            map.retain(|_, p| p.since.elapsed() < ttl);
            if map.contains_key(&fp) {
                let _ = proto::write_frame(stream, b"busy");
                bail!("fingerprint already registered");
            }
            proto::write_frame(stream, b"registered")?;
            stream.set_read_timeout(None)?;
            stream.set_write_timeout(None)?;
            map.insert(
                fp,
                Pending {
                    stream: stream.try_clone()?,
                    since: Instant::now(),
                },
            );
            Ok(())
        }
        "SEND" => {
            let pending = {
                let mut map = waiting.lock().unwrap();
                map.retain(|_, p| p.since.elapsed() < ttl);
                map.remove(&fp)
            };
            let Some(pending) = pending else {
                let _ = proto::write_frame(stream, b"no-receiver");
                bail!("no receiver for fingerprint");
            };
            proto::write_frame(stream, b"paired")?;
            stream.set_read_timeout(None)?;
            stream.set_write_timeout(None)?;
            let mut receiver = pending.stream;
            receiver.set_read_timeout(None)?;
            receiver.set_write_timeout(None)?;
            pipe(stream, &mut receiver);
            Ok(())
        }
        _ => bail!("unknown relay verb"),
    }
}

/// Bidirectional byte pipe; when either direction ends, close both so the
/// peer's blocking read unblocks.
fn pipe(sender: &mut TcpStream, receiver: &mut TcpStream) {
    let Ok(mut s_read) = sender.try_clone() else {
        return;
    };
    let Ok(mut r_write) = receiver.try_clone() else {
        return;
    };
    let t = thread::spawn(move || {
        let _ = io::copy(&mut s_read, &mut r_write);
        let _ = r_write.shutdown(Shutdown::Write);
    });
    let _ = io::copy(receiver, sender);
    let _ = sender.shutdown(Shutdown::Write);
    let _ = t.join();
    let _ = sender.shutdown(Shutdown::Both);
    let _ = receiver.shutdown(Shutdown::Both);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_hex_fingerprint() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            let _ = serve_on(listener, Duration::from_secs(5));
        });
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        proto::write_frame(&mut s, b"REG ../../etc").unwrap();
        // Server drops the connection without a status frame.
        assert!(proto::read_frame(&mut s).is_err());
    }
}
