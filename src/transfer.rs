// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! One-shot encrypted transfer: receiver advertises a pairing code, sender
//! delivers a payload (text, file, or directory tar) over a SPAKE2 channel.

use crate::code;
use crate::crypto::{self, SecureChannel, CONFIRM_MAGIC};
use crate::history;
use crate::proto::{self, Header, CHUNK_SIZE};
use crate::relay;
use crate::rendezvous::{self, MdnsGuard, RegistryGuard};
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const IO_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_AUTH_FAILURES: u32 = 5;
const MIB: u64 = 1024 * 1024;

pub struct RecvOptions {
    pub out: Option<PathBuf>,
    pub clipboard: bool,
    pub lan: bool,
    pub ttl: Duration,
    /// Fixed listen port (0/None = random). Useful with `send --addr`.
    pub port: Option<u16>,
    /// Serial device of a hardware dongle; the code is written to it.
    pub serial: Option<String>,
    /// Pipe the payload into `sh -c <cmd>` stdin.
    pub exec: Option<String>,
    /// Ask the operator to accept each incoming transfer.
    pub confirm: bool,
    /// Append this transfer's metadata to the local history log.
    pub log: bool,
    /// Rendezvous relay for cross-internet transfers (replaces discovery).
    pub relay: Option<std::net::SocketAddr>,
    /// Advertise the code over the computer's own BLE (dongle-free tap).
    pub ble: bool,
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
            exec: None,
            confirm: false,
            log: false,
            relay: None,
            ble: false,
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
    /// Append this transfer's metadata to the local history log.
    pub log: bool,
    /// Rendezvous relay for cross-internet transfers (replaces discovery).
    pub relay: Option<std::net::SocketAddr>,
}

enum AuthError {
    WrongCode,
    Rejected,
    Other(anyhow::Error),
}

fn wrap<E: Into<anyhow::Error>>(e: E) -> AuthError {
    AuthError::Other(e.into())
}

fn audit(enabled: bool, entry: history::Entry) {
    if !enabled {
        return;
    }
    if let Err(e) = history::append(&entry) {
        eprintln!("警告: 写入传输历史失败: {e}");
    }
}

fn peer_name(stream: &TcpStream) -> String {
    stream
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| "unknown".into())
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

/// Wait for one sender, receive the payload, then return. The code is
/// single-use: the listener, registry entry and mDNS service are torn down.
pub fn recv(opts: &RecvOptions, on_code: impl FnOnce(&str)) -> Result<RecvOutcome> {
    let sinks = opts.out.is_some() as u8 + opts.clipboard as u8 + opts.exec.is_some() as u8;
    if sinks > 1 {
        bail!("--out、--clipboard、--exec 只能选一个");
    }
    let code = code::generate();
    let fp = code::fingerprint(&code);

    #[cfg(feature = "hardware")]
    let _serial = match &opts.serial {
        Some(path) => Some(SerialGuard::open(path, &code)?),
        None => None,
    };
    #[cfg(not(feature = "hardware"))]
    if opts.serial.is_some() {
        bail!("--serial 需要 hardware feature：cargo build --features hardware");
    }

    #[cfg(feature = "ble")]
    let _ble = if opts.ble {
        let guard = crate::peripheral::PeripheralGuard::start(&code)?;
        eprintln!("BLE 外设模式：本机蓝牙正在广播配对码（发送方 send --tap 可直接读取）");
        Some(guard)
    } else {
        None
    };
    #[cfg(not(feature = "ble"))]
    if opts.ble {
        bail!("--ble 需要 ble feature：cargo build --features ble");
    }

    if let Some(relay_addr) = opts.relay {
        let mut stream = relay::connect(relay_addr, &fp, relay::Role::Register)?;
        on_code(&code);
        stream.set_read_timeout(Some(opts.ttl))?;
        stream.set_write_timeout(Some(IO_TIMEOUT))?;
        return match receive_one(&mut stream, &code, opts) {
            Ok(outcome) => Ok(outcome),
            Err(AuthError::WrongCode) => bail!("配对码错误（中继模式一次性，无法重试）"),
            Err(AuthError::Rejected) => bail!("本次传输已被拒绝"),
            Err(AuthError::Other(e)) => {
                if let Some(ioe) = e.downcast_ref::<std::io::Error>() {
                    if matches!(
                        ioe.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) {
                        bail!("配对码已过期（{} 秒内无人发送）", opts.ttl.as_secs());
                    }
                }
                Err(e)
            }
        };
    }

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
                        audit(
                            opts.log,
                            history::Entry {
                                dir: "recv",
                                fp: fp.clone(),
                                kind: "-".into(),
                                name: None,
                                size: 0,
                                peer: peer_name(&stream),
                                sha256: String::new(),
                                dest: None,
                                result: "wrong-code",
                            },
                        );
                        failures += 1;
                        if failures >= MAX_AUTH_FAILURES {
                            bail!("连续 {} 次配对码错误，已中止接收", failures);
                        }
                    }
                    Err(AuthError::Rejected) => {}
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

    let header: Header = serde_json::from_slice(
        &channel
            .open(&proto::read_frame(stream).map_err(wrap)?)
            .map_err(wrap)?,
    )
    .map_err(wrap)?;
    let fp = code::fingerprint(code);

    if opts.confirm {
        let peer = peer_name(stream);
        eprintln!("\n来自 {} 的传输请求:", peer);
        eprintln!(
            "  类型={} 名称={:?} 大小={:?}",
            header.kind, header.name, header.size
        );
        eprint!("接受吗? [y/N] ");
        let _ = std::io::stderr().flush();
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer).map_err(wrap)?;
        if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
            // Drain the payload so the sender gets a clean rejection ack.
            loop {
                let ct = proto::read_frame(stream).map_err(wrap)?;
                if channel.open(&ct).map_err(wrap)?.is_empty() {
                    break;
                }
            }
            let _ = proto::read_frame(stream);
            let _ = proto::write_frame(
                stream,
                &channel.seal(b"rejected-by-receiver").map_err(wrap)?,
            );
            audit(
                opts.log,
                history::Entry {
                    dir: "recv",
                    fp,
                    kind: header.kind.clone(),
                    name: header.name.clone(),
                    size: 0,
                    peer,
                    sha256: String::new(),
                    dest: None,
                    result: "rejected",
                },
            );
            return Err(AuthError::Rejected);
        }
    }

    let mut child: Option<std::process::Child> = None;
    let mut dir_temp: Option<PathBuf> = None;
    let mut clipboard_buf: Vec<u8> = Vec::new();
    let mut sink: Box<dyn Write> = if opts.clipboard {
        if header.kind == "dir" {
            return Err(Other(anyhow::anyhow!("目录传输不支持 --clipboard")));
        }
        Box::new(&mut clipboard_buf)
    } else if let Some(cmd) = &opts.exec {
        #[cfg(unix)]
        let mut c = Command::new("sh")
            .arg("-c")
            .arg(cmd)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(wrap)?;
        #[cfg(windows)]
        let mut c = Command::new("cmd")
            .arg("/C")
            .arg(cmd)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(wrap)?;
        let stdin = c.stdin.take().expect("piped stdin");
        child = Some(c);
        Box::new(stdin)
    } else if let Some(path) = &opts.out {
        if header.kind == "dir" {
            std::fs::create_dir_all(path).map_err(wrap)?;
            let tmp = path.join(format!(".agent-bridge-incoming-{}.tar", std::process::id()));
            dir_temp = Some(tmp.clone());
            Box::new(File::create(tmp).map_err(wrap)?)
        } else {
            Box::new(File::create(path).map_err(wrap)?)
        }
    } else {
        Box::new(std::io::stdout().lock())
    };

    let mut hasher = Sha256::new();
    let mut total = 0u64;
    let mut showed_progress = false;
    loop {
        let ct = proto::read_frame(stream).map_err(wrap)?;
        let chunk = channel.open(&ct).map_err(wrap)?;
        if chunk.is_empty() {
            break;
        }
        hasher.update(&chunk);
        total += chunk.len() as u64;
        sink.write_all(&chunk).map_err(wrap)?;
        if total >= MIB {
            eprint!("\r  已接收 {} MiB", total / MIB);
            showed_progress = true;
        }
    }
    sink.flush().map_err(wrap)?;
    drop(sink);
    if showed_progress {
        eprintln!();
    }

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
    } else if let Some(cmd) = &opts.exec {
        if let Some(c) = child.as_mut() {
            let status = c.wait().map_err(wrap)?;
            if !status.success() {
                return Err(Other(anyhow::anyhow!("--exec 命令退出码异常: {}", status)));
            }
        }
        format!("exec: {}", cmd)
    } else if let Some(path) = &opts.out {
        if let Some(tmp) = dir_temp {
            let f = File::open(&tmp).map_err(wrap)?;
            tar::Archive::new(f).unpack(path).map_err(wrap)?;
            let _ = std::fs::remove_file(&tmp);
            format!("{} (目录已解包)", path.display())
        } else {
            path.display().to_string()
        }
    } else {
        "stdout".to_string()
    };

    audit(
        opts.log,
        history::Entry {
            dir: "recv",
            fp,
            kind: header.kind.clone(),
            name: header.name.clone(),
            size: total,
            peer: peer_name(stream),
            sha256: digest,
            dest: Some(destination.clone()),
            result: "ok",
        },
    );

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
    let mut stream = if let Some(relay_addr) = opts.relay {
        relay::connect(relay_addr, &fp, relay::Role::Send)?
    } else {
        match opts.addr {
            Some(addr) => TcpStream::connect_timeout(&addr, Duration::from_secs(5))
                .with_context(|| format!("无法直连 {}", addr))?,
            None => rendezvous::connect(&fp, opts.local_only, opts.discover_timeout)?,
        }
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
    let mut sent = 0u64;
    let mut showed_progress = false;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        sent += n as u64;
        proto::write_frame(&mut stream, &channel.seal(&buf[..n])?)?;
        if sent >= MIB {
            eprint!("\r  已发送 {} MiB", sent / MIB);
            showed_progress = true;
        }
    }
    if showed_progress {
        eprintln!();
    }
    proto::write_frame(&mut stream, &channel.seal(b"")?)?;
    let digest = hex::encode(hasher.finalize());
    proto::write_frame(&mut stream, &channel.seal(digest.as_bytes())?)?;

    let ack_ct = proto::read_frame(&mut stream)?;
    let ack = channel.open(&ack_ct)?;
    if ack != b"ok" {
        bail!("接收方报告错误: {}", String::from_utf8_lossy(&ack));
    }
    audit(
        opts.log,
        history::Entry {
            dir: "send",
            fp,
            kind: opts.header.kind.clone(),
            name: opts.header.name.clone(),
            size: sent,
            peer: peer_name(&stream),
            sha256: digest,
            dest: None,
            result: "ok",
        },
    );
    Ok(())
}
