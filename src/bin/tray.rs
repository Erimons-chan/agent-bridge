// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! agent-bridge-tray: menu-bar bot. One click starts a receiver that drops
//! incoming content straight into the clipboard and fires a notification.
//! Build: cargo build --release --features tray

use agent_bridge::{code, recv, RecvOptions};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use tao::event::{Event, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};

enum Status {
    Code(String),
    Done(u64),
    Failed(String),
}

fn make_icon() -> Icon {
    const S: usize = 16;
    let mut rgba = vec![0u8; S * S * 4];
    for y in 0..S {
        for x in 0..S {
            let i = (y * S + x) * 4;
            let border = x == 0 || y == 0 || x == S - 1 || y == S - 1;
            let (r, g, b) = if border { (20, 60, 90) } else { (40, 160, 220) };
            rgba[i] = r;
            rgba[i + 1] = g;
            rgba[i + 2] = b;
            rgba[i + 3] = 255;
        }
    }
    Icon::from_rgba(rgba, S as u32, S as u32).expect("valid icon")
}

fn notify(body: &str) {
    let _ = notify_rust::Notification::new()
        .summary("agent-bridge")
        .body(body)
        .show();
}

/// Abort a running receiver by connecting to its port and sending an
/// oversized frame length; the receiver errors out and cleans up.
fn abort_receiver(code: &str) {
    let fp = code::fingerprint(code);
    let Some(home) = dirs::home_dir() else { return };
    let path = home
        .join(".agent-bridge")
        .join("sessions")
        .join(format!("{}.json", fp));
    let Ok(data) = std::fs::read(&path) else {
        return;
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&data) else {
        return;
    };
    let Some(port) = v.get("port").and_then(|p| p.as_u64()) else {
        return;
    };
    if let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port as u16)) {
        use std::io::Write;
        let _ = s.write_all(&[0xff, 0xff, 0xff, 0xff]);
    }
}

fn main() -> anyhow::Result<()> {
    let event_loop = EventLoopBuilder::<()>::with_user_event().build();

    let menu = Menu::new();
    let start_item = MenuItem::new("开始接收 → 剪贴板", true, None);
    let stop_item = MenuItem::new("停止接收", false, None);
    let quit_item = MenuItem::new("退出", true, None);
    menu.append(&start_item).unwrap();
    menu.append(&stop_item).unwrap();
    menu.append(&PredefinedMenuItem::separator()).unwrap();
    menu.append(&quit_item).unwrap();

    let mut tray = Some(
        TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("agent-bridge: 点击开始接收")
            .with_icon(make_icon())
            .build()
            .unwrap(),
    );

    let (status_tx, status_rx) = mpsc::channel::<Status>();
    let receiving = Arc::new(AtomicBool::new(false));
    let mut current_code: Option<String> = None;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(200));
        match event {
            Event::NewEvents(StartCause::Init) => {}
            Event::NewEvents(_) => {
                while let Ok(ev) = MenuEvent::receiver().try_recv() {
                    if ev.id == start_item.id() {
                        if receiving.load(Ordering::SeqCst) {
                            continue;
                        }
                        receiving.store(true, Ordering::SeqCst);
                        start_item.set_enabled(false);
                        stop_item.set_enabled(true);
                        let tx = status_tx.clone();
                        let flag = receiving.clone();
                        std::thread::spawn(move || {
                            let opts = RecvOptions {
                                clipboard: true,
                                lan: true,
                                ttl: Duration::from_secs(300),
                                ..Default::default()
                            };
                            let result = recv(&opts, |c| {
                                let _ = tx.send(Status::Code(c.to_string()));
                            });
                            flag.store(false, Ordering::SeqCst);
                            let _ = tx.send(match result {
                                Ok(o) => Status::Done(o.bytes),
                                Err(e) => Status::Failed(format!("{:#}", e)),
                            });
                        });
                    } else if ev.id == stop_item.id() {
                        if let Some(c) = &current_code {
                            abort_receiver(c);
                        }
                    } else if ev.id == quit_item.id() {
                        if let Some(c) = &current_code {
                            abort_receiver(c);
                        }
                        *control_flow = ControlFlow::Exit;
                    }
                }
                while let Ok(st) = status_rx.try_recv() {
                    match st {
                        Status::Code(c) => {
                            if let Some(t) = &tray {
                                let _ =
                                    t.set_tooltip(Some(format!("配对码: {}（5 分钟内有效）", c)));
                            }
                            notify(&format!(
                                "配对码: {}\n发送方: agent-bridge send --code {}",
                                c, c
                            ));
                            current_code = Some(c);
                        }
                        Status::Done(n) => {
                            notify(&format!("已接收 {} 字节 → 剪贴板，直接去粘贴", n));
                            if let Some(t) = &tray {
                                let _ = t.set_tooltip(Some("agent-bridge: 已接收 → 剪贴板"));
                            }
                            current_code = None;
                            start_item.set_enabled(true);
                            stop_item.set_enabled(false);
                        }
                        Status::Failed(e) => {
                            if !e.contains("frame too large") {
                                notify(&format!("接收结束: {}", e));
                            }
                            if let Some(t) = &tray {
                                let _ = t.set_tooltip(Some("agent-bridge: 点击开始接收"));
                            }
                            current_code = None;
                            start_item.set_enabled(true);
                            stop_item.set_enabled(false);
                        }
                    }
                }
            }
            Event::LoopDestroyed => {
                tray.take();
            }
            _ => {}
        }
    });
}
