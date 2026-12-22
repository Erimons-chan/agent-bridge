// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! Receiver discovery.
//!
//! Same machine: a registry file under ~/.agent-bridge/sessions/<fingerprint>.json
//! maps the code fingerprint to a localhost port. No daemon needed.
//!
//! LAN: mDNS service `_agent-bridge._tcp.local.` with TXT `h=<fingerprint>`.
//! Only the fingerprint is broadcast, never the code itself.

use anyhow::{bail, Context, Result};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const SERVICE_TYPE: &str = "_agent-bridge._tcp.local.";

#[derive(Serialize, Deserialize)]
struct RegistryEntry {
    port: u16,
    created: u64,
}

fn sessions_dir() -> Result<PathBuf> {
    let home = dirs::home_dir().context("cannot locate home directory")?;
    Ok(home.join(".agent-bridge").join("sessions"))
}

pub struct RegistryGuard {
    path: PathBuf,
}

impl RegistryGuard {
    pub fn create(fingerprint: &str, port: u16) -> Result<Self> {
        let dir = sessions_dir()?;
        fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}.json", fingerprint));
        let entry = RegistryEntry {
            port,
            created: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        };
        fs::write(&path, serde_json::to_vec(&entry)?)?;
        Ok(Self { path })
    }
}

impl Drop for RegistryGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub struct MdnsGuard {
    daemon: ServiceDaemon,
    fullname: String,
}

impl MdnsGuard {
    pub fn register(fingerprint: &str, port: u16) -> Result<Self> {
        let daemon = ServiceDaemon::new().context("cannot start mDNS daemon")?;
        let ip = local_ipv4().unwrap_or_else(|| "127.0.0.1".into());
        let host = format!("agent-bridge-{}.local.", fingerprint);
        let mut props = HashMap::new();
        props.insert("h".to_string(), fingerprint.to_string());
        props.insert("v".to_string(), "1".to_string());
        let info = ServiceInfo::new(
            SERVICE_TYPE,
            fingerprint,
            &host,
            &ip,
            port,
            Some(props),
        )
        .context("cannot build mDNS service info")?;
        let fullname = info.get_fullname().to_string();
        daemon.register(info).context("mDNS register failed")?;
        Ok(Self { daemon, fullname })
    }
}

impl Drop for MdnsGuard {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

/// Best-effort local IPv4 via the UDP connect trick (no packets are sent).
fn local_ipv4() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()? {
        SocketAddr::V4(a) => Some(a.ip().to_string()),
        _ => None,
    }
}

/// Find a receiver by code fingerprint and return a connected stream.
/// Tries the local registry first, then mDNS (unless `local_only`).
pub fn connect(fingerprint: &str, local_only: bool, timeout: Duration) -> Result<TcpStream> {
    let deadline = Instant::now() + timeout;

    if let Some(stream) = try_local(fingerprint)? {
        return Ok(stream);
    }
    if local_only {
        bail!("本机没有找到该配对码对应的接收方（码是否过期或输错？）");
    }
    if let Some(stream) = try_mdns(fingerprint, deadline)? {
        return Ok(stream);
    }
    bail!("局域网内没有找到该配对码对应的接收方（确认双方在同一网络，且接收方未加 --no-lan）")
}

fn try_local(fingerprint: &str) -> Result<Option<TcpStream>> {
    let path = sessions_dir()?.join(format!("{}.json", fingerprint));
    let Ok(data) = fs::read(&path) else {
        return Ok(None);
    };
    let Ok(entry) = serde_json::from_slice::<RegistryEntry>(&data) else {
        let _ = fs::remove_file(&path);
        return Ok(None);
    };
    let addr = SocketAddr::from(([127, 0, 0, 1], entry.port));
    match TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
        Ok(s) => Ok(Some(s)),
        Err(_) => {
            // Stale entry from a crashed receiver; clean it up.
            let _ = fs::remove_file(&path);
            Ok(None)
        }
    }
}

fn try_mdns(fingerprint: &str, deadline: Instant) -> Result<Option<TcpStream>> {
    let daemon = ServiceDaemon::new().context("cannot start mDNS daemon")?;
    let browse = daemon.browse(SERVICE_TYPE)?;
    let mut found: Option<TcpStream> = None;
    while Instant::now() < deadline {
        let remaining = deadline.saturating_duration_since(Instant::now());
        match browse.recv_timeout(remaining) {
            Ok(ServiceEvent::ServiceResolved(info)) => {
                if info.get_properties().get("h").map(|s| s.val_str()) != Some(fingerprint) {
                    continue;
                }
                if let Some(ip) = info.get_addresses_v4().iter().next() {
                    let addr = SocketAddr::new(std::net::IpAddr::V4(**ip), info.get_port());
                    if let Ok(s) = TcpStream::connect_timeout(&addr, Duration::from_secs(5)) {
                        found = Some(s);
                        break;
                    }
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = daemon.shutdown();
    Ok(found)
}