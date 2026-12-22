// Copyright (c) 2026 m15993185163
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

use agent_bridge::proto::Header;
use agent_bridge::{recv, send, RecvOptions, SendOptions};
use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::fs::File;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "agent-bridge",
    version,
    about = "配对码安全传输：把一个 AI 工具的输出送到另一个工具（本机 / 局域网）"
)]
struct Cli {
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// 接收方：生成一次性配对码，等待发送方投递内容
    Recv {
        /// 写入文件（默认输出到 stdout）
        #[arg(long)]
        out: Option<PathBuf>,
        /// 写入系统剪贴板（仅限 UTF-8 文本）
        #[arg(long)]
        clipboard: bool,
        /// 仅本机接收，关闭局域网 mDNS 广播
        #[arg(long)]
        no_lan: bool,
        /// 配对码有效期（秒）
        #[arg(long, default_value_t = 300)]
        ttl: u64,
        /// 在终端显示配对码二维码（手机扫码取码）
        #[arg(long)]
        qr: bool,
        /// 固定监听端口（配合 send --addr 直连，默认随机）
        #[arg(long)]
        port: Option<u16>,
        /// 硬件 dongle 串口设备路径（需 hardware feature），如 /dev/cu.usbmodem1101
        #[arg(long)]
        serial: Option<String>,
    },
    /// 发送方：凭配对码投递内容（--text / --file / 标准输入）
    Send {
        /// 接收方显示的配对码，例如 42-amber-fox
        #[arg(long)]
        code: String,
        /// 直接发送一段文本
        #[arg(long, conflicts_with = "file")]
        text: Option<String>,
        /// 发送一个文件（流式传输，不限大小）
        #[arg(long)]
        file: Option<PathBuf>,
        /// 只在本机查找接收方，跳过局域网搜索
        #[arg(long)]
        local: bool,
        /// 查找接收方的超时时间（秒）
        #[arg(long, default_value_t = 15)]
        timeout: u64,
        /// 跳过自动发现，直连接收方 ip:port（mDNS 被禁的网络）
        #[arg(long)]
        addr: Option<String>,
    },
}

fn main() {
    if let Err(e) = run() {
        eprintln!("错误: {:#}", e);
        std::process::exit(1);
    }
}

fn print_qr(data: &str) {
    use qrcode::render::unicode;
    use qrcode::QrCode;
    match QrCode::new(data.as_bytes()) {
        Ok(code) => {
            let s = code
                .render::<unicode::Dense1x2>()
                .dark_color(unicode::Dense1x2::Light)
                .light_color(unicode::Dense1x2::Dark)
                .quiet_zone(true)
                .build();
            eprintln!("{}", s);
        }
        Err(e) => eprintln!("二维码生成失败: {}", e),
    }
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Cmd::Recv {
            out,
            clipboard,
            no_lan,
            ttl,
            qr,
            port,
            serial,
        } => {
            let opts = RecvOptions {
                out,
                clipboard,
                lan: !no_lan,
                ttl: Duration::from_secs(ttl),
                port,
                serial,
            };
            let outcome = recv(&opts, |code| {
                eprintln!();
                eprintln!("  配对码:  {}", code);
                eprintln!();
                if qr {
                    print_qr(code);
                }
                eprintln!(
                    "  有效期 {} 秒 · 一次性 · {} · 等待接收…",
                    ttl,
                    if opts.lan { "本机 + 局域网" } else { "仅本机" }
                );
                eprintln!("  发送方执行: agent-bridge send --code {}", code);
            })?;
            eprintln!(
                "已接收 {} 字节（{}{}）→ {}",
                outcome.bytes,
                outcome.header.kind,
                outcome
                    .header
                    .name
                    .map(|n| format!(": {}", n))
                    .unwrap_or_default(),
                outcome.destination
            );
            Ok(())
        }
        Cmd::Send {
            code,
            text,
            file,
            local,
            timeout,
            addr,
        } => {
            let addr = match addr {
                Some(s) => Some(
                    s.parse::<std::net::SocketAddr>()
                        .with_context(|| format!("--addr 应为 ip:port，收到 {}", s))?,
                ),
                None => None,
            };
            let opts = SendOptions {
                code,
                header: Header {
                    kind: if file.is_some() { "file" } else { "text" }.into(),
                    name: file
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned()),
                    size: file
                        .as_ref()
                        .and_then(|p| std::fs::metadata(p).ok())
                        .map(|m| m.len()),
                },
                local_only: local,
                discover_timeout: Duration::from_secs(timeout),
                addr,
            };
            if let Some(text) = text {
                send(&opts, &mut Cursor::new(text.into_bytes()))?;
            } else if let Some(path) = file {
                let mut f = File::open(&path)
                    .with_context(|| format!("无法打开文件 {}", path.display()))?;
                send(&opts, &mut f)?;
            } else {
                let mut input = Vec::new();
                std::io::stdin()
                    .read_to_end(&mut input)
                    .context("读取标准输入失败")?;
                if input.is_empty() {
                    bail!("没有可发送的内容：用 --text、--file 或通过管道传入 stdin");
                }
                send(&opts, &mut Cursor::new(input))?;
            }
            eprintln!("发送完成");
            Ok(())
        }
    }
}