// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

use agent_bridge::proto::Header;
use agent_bridge::{recv, send, RecvOptions, SendOptions};
use anyhow::{bail, Context, Result};
use clap::{CommandFactory, Parser, Subcommand};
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
        /// 写入文件；目录传输时作为解包目标目录
        #[arg(long)]
        out: Option<PathBuf>,
        /// 写入系统剪贴板（仅限 UTF-8 文本）
        #[arg(long)]
        clipboard: bool,
        /// 把内容 pipe 给 shell 命令的 stdin（Unix: sh -c，Windows: cmd /C）
        #[arg(long)]
        exec: Option<String>,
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
        /// 硬件 dongle 串口设备路径（需 hardware feature）
        #[arg(long)]
        serial: Option<String>,
        /// 每次传输前人工确认（显示来源与内容摘要）
        #[arg(long)]
        confirm: bool,
        /// 连续接收 N 次，每次生成新码（团队轮流投递）
        #[arg(long, default_value_t = 1)]
        count: u32,
        /// 把本次传输元数据记入本地历史（~/.agent-bridge/history.jsonl，不记内容与配对码）
        #[arg(long)]
        log: bool,
        /// 跨互联网中继服务器 ip:port（替代局域网发现，仍端到端加密）
        #[arg(long)]
        relay: Option<String>,
        /// 用本机蓝牙广播配对码（代替 dongle，发送方 --tap 直接读；需 ble feature）
        #[arg(long)]
        ble: bool,
    },
    /// 发送方：凭配对码投递内容（--text / --file / --dir / --clipboard / stdin）
    Send {
        /// 接收方显示的配对码，例如 42-amber-fox；逗号分隔可一对多广播（与 --tap 二选一）
        #[arg(long, conflicts_with = "tap")]
        code: Option<String>,
        /// 硬件碰一下：BLE 扫描附近 dongle，靠近自动读码（需 ble feature）
        #[arg(long)]
        tap: bool,
        /// 碰一下的 RSSI 邻近阈值（dBm，越大越严格，默认 -55 ≈ 10-20cm）
        #[arg(long, default_value_t = -55)]
        rssi: i16,
        /// 直接发送一段文本
        #[arg(long, conflicts_with_all = ["file", "dir", "clipboard"])]
        text: Option<String>,
        /// 发送一个文件（流式传输，不限大小）
        #[arg(long, conflicts_with_all = ["dir", "clipboard"])]
        file: Option<PathBuf>,
        /// 发送整个目录（自动打包 tar，接收方 --out 自动解包）
        #[arg(long, conflicts_with = "clipboard")]
        dir: Option<PathBuf>,
        /// 发送当前系统剪贴板里的文本
        #[arg(long)]
        clipboard: bool,
        /// 只在本机查找接收方，跳过局域网搜索
        #[arg(long)]
        local: bool,
        /// 查找接收方的超时时间（秒）
        #[arg(long, default_value_t = 15)]
        timeout: u64,
        /// 跳过自动发现，直连接收方 ip:port（mDNS 被禁的网络）
        #[arg(long)]
        addr: Option<String>,
        /// 把本次传输元数据记入本地历史（~/.agent-bridge/history.jsonl，不记内容与配对码）
        #[arg(long)]
        log: bool,
        /// 跨互联网中继服务器 ip:port（替代局域网发现，仍端到端加密）
        #[arg(long)]
        relay: Option<String>,
    },
    /// 运行自托管中继服务器（跨互联网场景；只经手指纹与密文）
    Relay {
        /// 监听端口
        #[arg(long, default_value_t = 9000)]
        port: u16,
        /// 接收方槽位有效期（秒）
        #[arg(long, default_value_t = 300)]
        ttl: u64,
    },
    /// 查看本地传输历史（仅当 recv/send 用了 --log 才有记录）
    History {
        /// 显示最近 N 条
        #[arg(long, short = 'n', default_value_t = 20)]
        limit: usize,
    },
    /// 生成 shell 自动补全脚本（bash/zsh/fish/elvish/powershell）
    Completions {
        /// 目标 shell
        shell: clap_complete::Shell,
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
        Cmd::Completions { shell } => {
            clap_complete::generate(
                shell,
                &mut Cli::command(),
                "agent-bridge",
                &mut std::io::stdout(),
            );
            Ok(())
        }
        Cmd::Recv {
            out,
            clipboard,
            exec,
            no_lan,
            ttl,
            qr,
            port,
            serial,
            confirm,
            count,
            log,
            relay,
            ble,
        } => {
            let relay = parse_addr(relay)?;
            let opts = RecvOptions {
                out,
                clipboard,
                lan: !no_lan,
                ttl: Duration::from_secs(ttl),
                port,
                serial,
                exec,
                confirm,
                log,
                relay,
                ble,
            };
            for i in 0..count.max(1) {
                if count > 1 {
                    eprintln!("── 第 {} / {} 轮接收 ──", i + 1, count);
                }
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
                        if opts.lan {
                            "本机 + 局域网"
                        } else {
                            "仅本机"
                        }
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
            }
            Ok(())
        }
        Cmd::Send {
            code,
            tap,
            rssi,
            text,
            file,
            dir,
            clipboard,
            local,
            timeout,
            addr,
            log,
            relay,
        } => {
            let code = match (code, tap) {
                (Some(c), false) => c,
                (None, true) => {
                    #[cfg(feature = "ble")]
                    {
                        agent_bridge::tap::read_code(rssi, Duration::from_secs(timeout))?
                    }
                    #[cfg(not(feature = "ble"))]
                    {
                        let _ = rssi;
                        bail!("--tap 需要 ble feature：cargo build --features ble")
                    }
                }
                _ => bail!("--code 和 --tap 必须二选一"),
            };
            let addr = parse_addr(addr)?;
            let relay = parse_addr(relay)?;
            let codes: Vec<String> = code
                .split(',')
                .map(|c| c.trim().to_string())
                .filter(|c| !c.is_empty())
                .collect();
            if codes.is_empty() {
                bail!("--code 不能为空");
            }
            let mut header = Header {
                kind: "text".into(),
                name: None,
                size: None,
            };
            let mut temp_tar: Option<PathBuf> = None;
            let bytes: Option<Vec<u8>>;
            let file_source: Option<PathBuf>;
            if let Some(text) = text {
                bytes = Some(text.into_bytes());
                file_source = None;
            } else if let Some(path) = file {
                let meta = std::fs::metadata(&path)
                    .with_context(|| format!("无法打开文件 {}", path.display()))?;
                header.kind = "file".into();
                header.name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                header.size = Some(meta.len());
                bytes = None;
                file_source = Some(path);
            } else if let Some(path) = dir {
                let name = path
                    .file_name()
                    .context("--dir 路径没有目录名")?
                    .to_string_lossy()
                    .into_owned();
                let tmp = std::env::temp_dir().join(format!(
                    "agent-bridge-{}-{}.tar",
                    std::process::id(),
                    name
                ));
                let f = File::create(&tmp)?;
                let mut builder = tar::Builder::new(f);
                builder
                    .append_dir_all(&name, &path)
                    .with_context(|| format!("打包目录失败 {}", path.display()))?;
                builder.into_inner()?;
                header.kind = "dir".into();
                header.name = Some(format!("{}.tar", name));
                header.size = std::fs::metadata(&tmp).ok().map(|m| m.len());
                temp_tar = Some(tmp.clone());
                bytes = None;
                file_source = Some(tmp);
            } else if clipboard {
                let text = arboard::Clipboard::new()
                    .context("无法访问系统剪贴板")?
                    .get_text()
                    .context("剪贴板里没有文本")?;
                if text.is_empty() {
                    bail!("剪贴板为空");
                }
                bytes = Some(text.into_bytes());
                file_source = None;
            } else {
                let mut input = Vec::new();
                std::io::stdin()
                    .read_to_end(&mut input)
                    .context("读取标准输入失败")?;
                if input.is_empty() {
                    bail!("没有可发送的内容：用 --text/--file/--dir/--clipboard 或管道传入 stdin");
                }
                bytes = Some(input);
                file_source = None;
            }

            for (i, c) in codes.iter().enumerate() {
                if codes.len() > 1 {
                    eprintln!("── 广播 {} / {} ──", i + 1, codes.len());
                }
                let mut reader: Box<dyn Read> = match (&bytes, &file_source) {
                    (Some(b), _) => Box::new(Cursor::new(b.clone())),
                    (None, Some(p)) => Box::new(
                        File::open(p).with_context(|| format!("无法打开文件 {}", p.display()))?,
                    ),
                    _ => unreachable!(),
                };
                let opts = SendOptions {
                    code: c.clone(),
                    header: header.clone(),
                    local_only: local,
                    discover_timeout: Duration::from_secs(timeout),
                    addr,
                    log,
                    relay,
                };
                send(&opts, reader.as_mut())
                    .with_context(|| format!("第 {} 个接收方（{}）发送失败", i + 1, c))?;
            }
            if let Some(tmp) = temp_tar {
                let _ = std::fs::remove_file(tmp);
            }
            eprintln!("发送完成");
            Ok(())
        }
        Cmd::Relay { port, ttl } => agent_bridge::relay::serve(port, Duration::from_secs(ttl)),
        Cmd::History { limit } => {
            let entries = agent_bridge::history::recent(limit)?;
            if entries.is_empty() {
                eprintln!(
                    "暂无历史记录（recv/send 加 --log 才会记录；只记元数据，不记内容与配对码）"
                );
                return Ok(());
            }
            for e in entries {
                let name = e["name"]
                    .as_str()
                    .map(|n| format!(":{}", n))
                    .unwrap_or_default();
                let dest = e["dest"]
                    .as_str()
                    .map(|d| format!(" → {}", d))
                    .unwrap_or_default();
                let fp = e["fp"].as_str().unwrap_or("?");
                println!(
                    "{}  {:4}  {:10}  {}{}  {}  {}  fp={}{}",
                    agent_bridge::history::utc_string(e["ts"].as_u64().unwrap_or(0)),
                    e["dir"].as_str().unwrap_or("?"),
                    e["result"].as_str().unwrap_or("?"),
                    e["kind"].as_str().unwrap_or("?"),
                    name,
                    human_size(e["size"].as_u64().unwrap_or(0)),
                    e["peer"].as_str().unwrap_or("?"),
                    &fp[..8.min(fp.len())],
                    dest,
                );
            }
            Ok(())
        }
    }
}

fn parse_addr(s: Option<String>) -> Result<Option<std::net::SocketAddr>> {
    match s {
        Some(s) => Ok(Some(
            s.parse::<std::net::SocketAddr>()
                .with_context(|| format!("应为 ip:port，收到 {}", s))?,
        )),
        None => Ok(None),
    }
}

fn human_size(n: u64) -> String {
    if n >= 1024 * 1024 {
        format!("{:.1} MiB", n as f64 / (1024.0 * 1024.0))
    } else if n >= 1024 {
        format!("{:.1} KiB", n as f64 / 1024.0)
    } else {
        format!("{} B", n)
    }
}
