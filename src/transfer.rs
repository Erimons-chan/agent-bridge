// Copyright (c) 2026 m15993185163
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! One-shot encrypted transfer: receiver advertises a pairing code, sender
//! delivers a payload (text or file) over a SPAKE2-authenticated channel.

use crate::code;
use crate::crypto::{self, SecureChannel, CONFIRM_MAGIC};
use crate::proto::{self, Header, CHUNK_SIZE};
use crate::rendezvous::{self, MdnsGuard, RegistryGuard};
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

const IO_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_AUTH_FAILURES: u32 = 5;

pub struct RecvOptions {
    pub out: Option<PathBuf>,
    pub clipboard: bool,
    pub lan: bool,
    pub ttl: Duration,
    /// Fixed listen port (0/None = random). Useful with `send --addr`.
    pub port: Option<u16>,
    /// Serial device of a hardware dongle; the code is written to it.
    pub serial: Option<String>,
}

impl Default for RecvOptions {
    fn default() -> Self {
        Self {
            out: None,
            clipboard: false,
            lan: true,
            ttl: Duration::from_secs(300),
            port: None,
            serial: None,
        }
    }
}

pub struct RecvOutcome {
    pub header: Header,
    pub bytes: u64,
    pub destination: String,
}

pub struct SendOptions {
    pub code: String,
    pub header: Header,
    pub local_only: bool,
    pub discover_timeout: Duration,
    /// Skip discovery and connect directly (mDNS-blocked networks).
    pub addr: Option<std::net::SocketAddr>,
}

#[cfg(feature = "hardware")]
struct SerialGuard {
    port: Box<dyn serialport::SerialPort>,
}

#[cfg(feature = "hardware")]
impl SerialGuard {
    fn open(path: &str, code: &str) -> Result<Self> {
        let mut port = serialport::new(path, 115200)
            .timeout(Duration::from_secs(2))
            .open()
            .with_context(|| format!("无法打开串口 {}", path))?;
        writeln!(port, "CODE {}", code)?;
        Ok(Self { port })
    }
}

#[cfg(feature = "hardware")]
impl Drop for SerialGuard {
    fn drop(&mut self) {
        let _ = writeln!(self.port, "STOP");
    }
}

enum AuthError {
    WrongCode,
    Other(anyhow::Error),
}

fn wrap<E: Into<anyhow::Error>>(e: E) -> AuthError {
    AuthError::Other(e.into())
}

/// Wait for one sender, receive the payload, then return. The code is
/// single-use: the listener, registry entry and mDNS service are torn down.
pub fn recv(opts: &RecvOptions, on_code: impl FnOnce(&str)) -> Result<RecvOutcome> {
    if opts.out.is_some() && opts.clipboard {
        bail!("--out 和 --clipboard 不能同时使用");
    }
    let code = code::generate();
    let fp = code::fingerprint(&code);

    let bind_host = if opts.lan { "0.0.0.0" } else { "127.0.0.1" };
    let listener =
        TcpListener::bind((bind_host, opts.port.unwrap_or(0))).context("cannot bind listener")?;
    let port = listener.local_addr()?.port();
    let _registry = RegistryGuard::create(&fp, port)?;
    let _mdns = if opts.lan {
        Some(MdnsGuard::register(&fp, port)?)
    } else {
        None
    };
    #[cfg(feature = "hardware")]
    let _serial = match &opts.serial {
        Some(path) => Some(SerialGuard::open(path, &code)?),
        None => None,
    };
    #[cfg(not(feature = "hardware"))]
    if opts.serial.is_some() {
        bail!("--serial 需要 hardware feature：cargo build --features hardware");
    }

    on_code(&code);

    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + opts.ttl;
    let mut failures = 0u32;
    loop {
        if Instant::now() >= deadline {
            bail!("配对码已过期（{} 秒内无人发送）", opts.ttl.as_secs());
        }
        match listener.accept() {
            Ok((mut stream, _peer)) => {
                stream.set_nonblocking(false)?;
                stream.set_read_timeout(Some(IO_TIMEOUT))?;
                stream.set_write_timeout(Some(IO_TIMEOUT))?;
                match receive_one(&mut stream, &code, opts) {
                    Ok(outcome) => return Ok(outcome),
                    Err(AuthError::WrongCode) => {
                        failures += 1;
                        if failures >= MAX_AUTH_FAILURES {
                            bail!("连续 {} 次配对码错误，已中止接收", failures);
                        }
                    }
                    Err(AuthError::Other(e)) => return Err(e),
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(e).context("accept failed"),
        }
    }
}

fn receive_one(
    stream: &mut TcpStream,
    code: &str,
    opts: &RecvOptions,
) -> Result<RecvOutcome, AuthError> {
    use AuthError::Other;

    let peer_msg = proto::read_frame(stream).map_err(wrap)?;
    let (state, our_msg) = crypto::start_receiver(code);
    proto::write_frame(stream, &our_msg).map_err(wrap)?;
    let root = state.finish(&peer_msg).map_err(|_| AuthError::WrongCode)?;
    let mut channel = SecureChannel::new(&root, false);

    let confirm_ct = proto::read_frame(stream).map_err(wrap)?;
    let ok = channel
        .open(&confirm_ct)
        .ok()
        .and_then(|pt| crypto::check_confirm(&pt).ok())
        .is_some();
    // Plaintext status byte: 1 = authenticated, 0 = wrong code.
    proto::write_frame(stream, &[u8::from(ok)]).map_err(wrap)?;
    if !ok {
        return Err(AuthError::WrongCode);
    }

    let header: Header = serde_json::from_slice(&channel.open(&proto::read_frame(stream).map_err(wrap)?).map_err(wrap)?)
        .map_err(wrap)?;

    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut clipboard_buf: Vec<u8> = Vec::new();
    let mut sink: Box<dyn Write> = if opts.clipboard {
        Box::new(&mut clipboard_buf)
    } else if let Some(path) = &opts.out {
        Box::new(File::create(path).map_err(wrap)?)
    } else {
        Box::new(std::io::stdout().lock())
    };

    loop {
        let ct = proto::read_frame(stream).map_err(wrap)?;
        let chunk = channel.open(&ct).map_err(wrap)?;
        if chunk.is_empty() {
            break;
        }
        hasher.update(&chunk);
        total += chunk.len() as u64;
        sink.write_all(&chunk).map_err(wrap)?;
    }
    sink.flush().map_err(wrap)?;
    drop(sink);

    let digest_ct = proto::read_frame(stream).map_err(wrap)?;
    let digest = String::from_utf8(channel.open(&digest_ct).map_err(wrap)?).map_err(wrap)?;
    if digest != hex::encode(hasher.finalize()) {
        let _ = proto::write_frame(stream, &channel.seal(b"checksum-mismatch").map_err(wrap)?);
        return Err(Other(anyhow::anyhow!("SHA-256 校验失败，数据可能损坏")));
    }
    if let Some(expected) = header.size {
        if expected != total {
            let _ = proto::write_frame(stream, &channel.seal(b"size-mismatch").map_err(wrap)?);
            return Err(Other(anyhow::anyhow!("数据长度与声明不符")));
        }
    }
    let ack = channel.seal(b"ok").map_err(wrap)?;
    proto::write_frame(stream, &ack).map_err(wrap)?;

    let destination = if opts.clipboard {
        let text = String::from_utf8(clipboard_buf)
            .map_err(|_| Other(anyhow::anyhow!("内容不是 UTF-8 文本，无法放入剪贴板")))?;
        arboard::Clipboard::new()
            .map_err(wrap)?
            .set_text(text)
            .map_err(wrap)?;
        "clipboard".to_string()
    } else if let Some(path) = &opts.out {
        path.display().to_string()
    } else {
        "stdout".to_string()
    };

    Ok(RecvOutcome {
        header,
        bytes: total,
        destination,
    })
}

/// Connect to the receiver identified by the code and stream the payload.
pub fn send(opts: &SendOptions, reader: &mut dyn Read) -> Result<()> {
    let code = code::normalize(&opts.code)?;
    let fp = code::fingerprint(&code);
    let mut stream = match opts.addr {
        Some(addr) => TcpStream::connect_timeout(&addr, Duration::from_secs(5))
            .with_context(|| format!("无法直连 {}", addr))?,
        None => rendezvous::connect(&fp, opts.local_only, opts.discover_timeout)?,
    };
    stream.set_read_timeout(Some(IO_TIMEOUT))?;
    stream.set_write_timeout(Some(IO_TIMEOUT))?;
    stream.set_nodelay(true)?;

    let (state, our_msg) = crypto::start_sender(&code);
    proto::write_frame(&mut stream, &our_msg)?;
    let peer_msg = proto::read_frame(&mut stream)?;
    let root = state
        .finish(&peer_msg)
        .map_err(|e| anyhow::anyhow!("handshake failed: {:?}", e))?;
    let mut channel = SecureChannel::new(&root, true);

    let confirm = channel.seal(CONFIRM_MAGIC)?;
    proto::write_frame(&mut stream, &confirm)?;
    let status = proto::read_frame(&mut stream)?;
    if status != [1] {
        bail!("配对码错误：接收方拒绝了本次连接");
    }

    let header_bytes = serde_json::to_vec(&opts.header)?;
    proto::write_frame(&mut stream, &channel.seal(&header_bytes)?)?;

    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; CHUNK_SIZE];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        proto::write_frame(&mut stream, &channel.seal(&buf[..n])?)?;
    }
    proto::write_frame(&mut stream, &channel.seal(b"")?)?;
    proto::write_frame(
        &mut stream,
        &channel.seal(hex::encode(hasher.finalize()).as_bytes())?,
    )?;

    let ack_ct = proto::read_frame(&mut stream)?;
    let ack = channel.open(&ack_ct)?;
    if ack != b"ok" {
        bail!("接收方报告错误: {}", String::from_utf8_lossy(&ack));
    }
    Ok(())
}