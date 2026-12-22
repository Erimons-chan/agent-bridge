// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! Cross-internet style transfer through a local relay server: both sides
//! only talk to the relay, never to each other directly.

use agent_bridge::proto::Header;
use agent_bridge::{recv, send, RecvOptions, SendOptions};
use std::fs;
use std::io::Cursor;
use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn temp_path(tag: &str) -> std::path::PathBuf {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("agent-bridge-relaytest-{}-{}", tag, n))
}

fn spawn_relay() -> std::net::SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn(move || {
        let _ = agent_bridge::relay::serve_on(listener, Duration::from_secs(30));
    });
    addr
}

#[test]
fn relay_roundtrip() {
    let relay_addr = spawn_relay();
    let out_path = temp_path("out");
    let out_for_thread = out_path.clone();
    let (tx, rx) = mpsc::channel::<String>();
    let handle = thread::spawn(move || {
        let opts = RecvOptions {
            out: Some(out_for_thread),
            lan: false,
            ttl: Duration::from_secs(30),
            relay: Some(relay_addr),
            ..Default::default()
        };
        recv(&opts, |code| tx.send(code.to_string()).unwrap()).unwrap()
    });
    let code = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let opts = SendOptions {
        code,
        header: Header {
            kind: "text".into(),
            name: None,
            size: Some(9),
        },
        local_only: true,
        discover_timeout: Duration::from_secs(10),
        addr: None,
        log: false,
        relay: Some(relay_addr),
    };
    send(&opts, &mut Cursor::new(b"via relay".to_vec())).unwrap();
    handle.join().unwrap();
    assert_eq!(fs::read(&out_path).unwrap(), b"via relay");
    let _ = fs::remove_file(&out_path);
}

#[test]
fn relay_large_payload() {
    let relay_addr = spawn_relay();
    let out_path = temp_path("big");
    let out_for_thread = out_path.clone();
    let (tx, rx) = mpsc::channel::<String>();
    let handle = thread::spawn(move || {
        let opts = RecvOptions {
            out: Some(out_for_thread),
            lan: false,
            ttl: Duration::from_secs(60),
            relay: Some(relay_addr),
            ..Default::default()
        };
        recv(&opts, |code| tx.send(code.to_string()).unwrap()).unwrap()
    });
    let code = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let payload: Vec<u8> = (0..3 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    let opts = SendOptions {
        code,
        header: Header {
            kind: "file".into(),
            name: Some("big.bin".into()),
            size: Some(payload.len() as u64),
        },
        local_only: true,
        discover_timeout: Duration::from_secs(10),
        addr: None,
        log: false,
        relay: Some(relay_addr),
    };
    send(&opts, &mut Cursor::new(payload.clone())).unwrap();
    handle.join().unwrap();
    assert_eq!(fs::read(&out_path).unwrap(), payload);
    let _ = fs::remove_file(&out_path);
}

#[test]
fn relay_unknown_code_fails_clearly() {
    let relay_addr = spawn_relay();
    let opts = SendOptions {
        code: "1-amber-fox".into(),
        header: Header {
            kind: "text".into(),
            name: None,
            size: None,
        },
        local_only: true,
        discover_timeout: Duration::from_secs(5),
        addr: None,
        log: false,
        relay: Some(relay_addr),
    };
    let err = send(&opts, &mut Cursor::new(b"x".to_vec())).unwrap_err();
    assert!(format!("{:#}", err).contains("中继上没有该配对码"));
}
