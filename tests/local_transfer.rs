// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! End-to-end tests over real localhost TCP sockets.

use agent_bridge::proto::Header;
use agent_bridge::{recv, send, RecvOptions, SendOptions};
use std::fs;
use std::io::Cursor;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn temp_path(tag: &str) -> std::path::PathBuf {
    let n = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("agent-bridge-test-{}-{}", tag, n))
}

fn run_transfer(payload: Vec<u8>, header: Header) -> Vec<u8> {
    let out_path = temp_path("out");
    let (tx, rx) = mpsc::channel::<String>();
    let out_for_thread = out_path.clone();
    let handle = thread::spawn(move || {
        let opts = RecvOptions {
            out: Some(out_for_thread),
            clipboard: false,
            lan: false,
            ttl: Duration::from_secs(30),
            port: None,
            serial: None,
            exec: None,
            confirm: false,
            log: false,
            relay: None,
            ble: false,
        };
        recv(&opts, |code| tx.send(code.to_string()).unwrap()).unwrap()
    });
    let code = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let opts = SendOptions {
        code,
        header,
        local_only: true,
        discover_timeout: Duration::from_secs(10),
        addr: None,
        log: false,
        relay: None,
    };
    send(&opts, &mut Cursor::new(payload.clone())).unwrap();
    let outcome = handle.join().unwrap();
    assert_eq!(outcome.bytes, payload.len() as u64);
    let received = fs::read(&out_path).unwrap();
    let _ = fs::remove_file(&out_path);
    received
}

#[test]
fn text_roundtrip() {
    let payload = "你好，来自另一个 AI 工具的输出 🚀\nline2"
        .as_bytes()
        .to_vec();
    let received = run_transfer(
        payload.clone(),
        Header {
            kind: "text".into(),
            name: None,
            size: Some(payload.len() as u64),
        },
    );
    assert_eq!(received, payload);
}

#[test]
fn large_multi_chunk_roundtrip() {
    // 5 MiB crosses several 1 MiB chunks.
    let payload: Vec<u8> = (0..5 * 1024 * 1024).map(|i| (i % 251) as u8).collect();
    let received = run_transfer(
        payload.clone(),
        Header {
            kind: "file".into(),
            name: Some("big.bin".into()),
            size: Some(payload.len() as u64),
        },
    );
    assert_eq!(received, payload);
}

#[test]
fn wrong_code_is_rejected() {
    let out_path = temp_path("wrong");
    let out_for_thread = out_path.clone();
    let (tx, rx) = mpsc::channel::<String>();
    let handle = thread::spawn(move || {
        let opts = RecvOptions {
            out: Some(out_for_thread),
            clipboard: false,
            lan: false,
            ttl: Duration::from_secs(15),
            port: None,
            serial: None,
            exec: None,
            confirm: false,
            log: false,
            relay: None,
            ble: false,
        };
        recv(&opts, |code| tx.send(code.to_string()).unwrap())
    });
    let real_code = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    // Flip the number segment to make a valid-format but wrong code.
    let mut parts = real_code.split('-');
    let n: u32 = parts.next().unwrap().parse().unwrap();
    let wrong = format!(
        "{}-{}-{}",
        (n + 1) % 100,
        parts.next().unwrap(),
        parts.next().unwrap()
    );
    let opts = SendOptions {
        code: wrong,
        header: Header {
            kind: "text".into(),
            name: None,
            size: None,
        },
        local_only: true,
        discover_timeout: Duration::from_secs(10),
        addr: None,
        log: false,
        relay: None,
    };
    let err = send(&opts, &mut Cursor::new(b"secret".to_vec())).unwrap_err();
    // A wrong code hashes to a different fingerprint, so the sender cannot
    // even discover the receiver.
    assert!(format!("{:#}", err).contains("没有找到该配对码"));
    // Receiver survives a wrong attempt; a correct send still works.
    let opts = SendOptions {
        code: real_code,
        header: Header {
            kind: "text".into(),
            name: None,
            size: None,
        },
        local_only: true,
        discover_timeout: Duration::from_secs(10),
        addr: None,
        log: false,
        relay: None,
    };
    send(&opts, &mut Cursor::new(b"final".to_vec())).unwrap();
    let outcome = handle.join().unwrap().unwrap();
    assert_eq!(outcome.bytes, 5);
    assert_eq!(fs::read(&out_path).unwrap(), b"final");
    let _ = fs::remove_file(&out_path);
}
#[test]
fn direct_addr_transfer() {
    // Fixed port + --addr style direct connect, bypassing discovery.
    let out_path = temp_path("addr");
    let out_for_thread = out_path.clone();
    let (tx, rx) = mpsc::channel::<String>();
    let handle = thread::spawn(move || {
        let opts = RecvOptions {
            out: Some(out_for_thread),
            clipboard: false,
            lan: false,
            ttl: Duration::from_secs(15),
            port: Some(47321),
            serial: None,
            exec: None,
            confirm: false,
            log: false,
            relay: None,
            ble: false,
        };
        recv(&opts, |code| tx.send(code.to_string()).unwrap()).unwrap()
    });
    let code = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let opts = SendOptions {
        code,
        header: Header {
            kind: "text".into(),
            name: None,
            size: None,
        },
        local_only: true,
        discover_timeout: Duration::from_secs(10),
        addr: Some("127.0.0.1:47321".parse().unwrap()),
        log: false,
        relay: None,
    };
    send(&opts, &mut Cursor::new(b"direct".to_vec())).unwrap();
    handle.join().unwrap();
    assert_eq!(fs::read(&out_path).unwrap(), b"direct");
    let _ = fs::remove_file(&out_path);
}

#[test]
#[cfg(unix)]
fn exec_sink_roundtrip() {
    let target = temp_path("exec");
    let target_for_thread = target.clone();
    let (tx, rx) = mpsc::channel::<String>();
    let handle = thread::spawn(move || {
        let opts = RecvOptions {
            exec: Some(format!("cat > {}", target_for_thread.display())),
            lan: false,
            ttl: Duration::from_secs(15),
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
            size: None,
        },
        local_only: true,
        discover_timeout: Duration::from_secs(10),
        addr: None,
        log: false,
        relay: None,
    };
    send(&opts, &mut Cursor::new(b"piped".to_vec())).unwrap();
    handle.join().unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"piped");
    let _ = fs::remove_file(&target);
}

#[test]
fn dir_roundtrip_auto_extract() {
    // Build a source directory, tar it, send as kind=dir, receiver extracts.
    let src = temp_path("srcdir");
    fs::create_dir_all(src.join("sub")).unwrap();
    fs::write(src.join("a.txt"), b"alpha").unwrap();
    fs::write(src.join("sub/b.txt"), b"beta").unwrap();
    let tar_path = temp_path("tar");
    {
        let f = fs::File::create(&tar_path).unwrap();
        let mut b = tar::Builder::new(f);
        b.append_dir_all("srcdir", &src).unwrap();
        b.into_inner().unwrap();
    }
    let out_dir = temp_path("outdir");
    let out_for_thread = out_dir.clone();
    let (tx, rx) = mpsc::channel::<String>();
    let handle = thread::spawn(move || {
        let opts = RecvOptions {
            out: Some(out_for_thread),
            lan: false,
            ttl: Duration::from_secs(15),
            ..Default::default()
        };
        recv(&opts, |code| tx.send(code.to_string()).unwrap()).unwrap()
    });
    let code = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let tar_bytes = fs::read(&tar_path).unwrap();
    let opts = SendOptions {
        code,
        header: Header {
            kind: "dir".into(),
            name: Some("srcdir.tar".into()),
            size: Some(tar_bytes.len() as u64),
        },
        local_only: true,
        discover_timeout: Duration::from_secs(10),
        addr: None,
        log: false,
        relay: None,
    };
    send(&opts, &mut Cursor::new(tar_bytes)).unwrap();
    handle.join().unwrap();
    assert_eq!(fs::read(out_dir.join("srcdir/a.txt")).unwrap(), b"alpha");
    assert_eq!(fs::read(out_dir.join("srcdir/sub/b.txt")).unwrap(), b"beta");
    let _ = fs::remove_dir_all(&src);
    let _ = fs::remove_dir_all(&out_dir);
    let _ = fs::remove_file(&tar_path);
}

#[test]
fn broadcast_one_to_many_via_cli() {
    // Two receivers, one CLI send with comma-separated codes.
    let mut receivers = Vec::new();
    let mut codes = Vec::new();
    for i in 0..2 {
        let out_path = temp_path(&format!("bcast{}", i));
        let out_for_thread = out_path.clone();
        let (tx, rx) = mpsc::channel::<String>();
        let handle = thread::spawn(move || {
            let opts = RecvOptions {
                out: Some(out_for_thread),
                lan: false,
                ttl: Duration::from_secs(30),
                ..Default::default()
            };
            recv(&opts, |code| tx.send(code.to_string()).unwrap()).unwrap()
        });
        let code = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        codes.push(code);
        receivers.push((handle, out_path));
    }
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_agent-bridge"))
        .args([
            "send",
            "--code",
            &codes.join(","),
            "--text",
            "broadcast payload",
            "--local",
        ])
        .status()
        .unwrap();
    assert!(status.success());
    for (handle, out_path) in receivers {
        handle.join().unwrap();
        assert_eq!(fs::read(&out_path).unwrap(), b"broadcast payload");
        let _ = fs::remove_file(&out_path);
    }
}
