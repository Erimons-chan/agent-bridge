// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! Opt-in history logging end-to-end. Separate test binary so the
//! AGENT_BRIDGE_HOME override cannot race with other integration suites;
//! a mutex serializes the two tests inside this binary.

use agent_bridge::proto::Header;
use agent_bridge::{recv, send, RecvOptions, SendOptions};
use std::fs;
use std::io::Cursor;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn log_records_both_sides_and_never_the_code() {
    let _guard = ENV_LOCK.lock().unwrap();
    let base = std::env::temp_dir().join(format!(
        "agent-bridge-logtest-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::env::set_var("AGENT_BRIDGE_HOME", &base);

    let out_path = base.join("out.txt");
    let out_for_thread = out_path.clone();
    let (tx, rx) = mpsc::channel::<String>();
    let handle = thread::spawn(move || {
        let opts = RecvOptions {
            out: Some(out_for_thread),
            lan: false,
            ttl: Duration::from_secs(30),
            log: true,
            ..Default::default()
        };
        recv(&opts, |code| tx.send(code.to_string()).unwrap()).unwrap()
    });
    let code = rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let payload = b"history check".to_vec();
    let opts = SendOptions {
        code: code.clone(),
        header: Header {
            kind: "text".into(),
            name: None,
            size: Some(payload.len() as u64),
        },
        local_only: true,
        discover_timeout: Duration::from_secs(10),
        addr: None,
        log: true,
        relay: None,
    };
    send(&opts, &mut Cursor::new(payload)).unwrap();
    handle.join().unwrap();

    let log_path = base.join("history.jsonl");
    let content = fs::read_to_string(&log_path).unwrap();
    assert!(!content.contains(&code), "配对码绝不能出现在历史日志里");
    assert_eq!(content.lines().count(), 2);
    let entries = agent_bridge::history::recent_from(&log_path, 10).unwrap();
    let dirs: Vec<&str> = entries.iter().map(|e| e["dir"].as_str().unwrap()).collect();
    assert!(dirs.contains(&"recv") && dirs.contains(&"send"));
    for e in &entries {
        assert_eq!(e["result"], "ok");
        assert_eq!(e["size"], 13);
        assert!(e["ts"].as_u64().unwrap() > 0);
        assert_eq!(e["sha256"].as_str().unwrap().len(), 64);
    }
    let recv_entry = entries.iter().find(|e| e["dir"] == "recv").unwrap();
    assert_eq!(
        recv_entry["dest"].as_str().unwrap(),
        out_path.display().to_string()
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn no_log_flag_means_no_history() {
    let _guard = ENV_LOCK.lock().unwrap();
    let base = std::env::temp_dir().join(format!(
        "agent-bridge-nologtest-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::env::set_var("AGENT_BRIDGE_HOME", &base);

    let out_path = base.join("out.txt");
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
    send(&opts, &mut Cursor::new(b"quiet".to_vec())).unwrap();
    handle.join().unwrap();
    assert!(!base.join("history.jsonl").exists());
    let _ = fs::remove_dir_all(&base);
}
