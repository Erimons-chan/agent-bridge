# agent-bridge

**把一个 AI 工具的输出，送到另一个工具 —— 本机跨工具、局域网跨电脑、硬件「碰一下」。**

[![CI](https://github.com/Erimons-chan/agent-bridge/actions/workflows/ci.yml/badge.svg)](https://github.com/Erimons-chan/agent-bridge/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.75%2B-orange.svg)](https://www.rust-lang.org)
[![Platform](https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-lightgrey.svg)]()

[English](README.md) | 简体中文

同时开着 Qoder、Trae、Cursor、Claude Code，或者同事之间用不同电脑不同工具？agent-bridge 用一个**一次性配对码**在它们之间传输出：无账号、无第三方服务器、不用知道 IP、不搞多智能体框架。单个 ~1 MB 的 Rust 二进制，端到端加密，带菜单栏小 bot、可安装 AI skill、ESP32 蓝牙/NFC 碰传支持。

```mermaid
flowchart LR
    subgraph A ["发送方电脑（Qoder / 同事 A）"]
        T1[AI 工具输出] --> S["agent-bridge send"]
        D1[蓝牙 dongle] -. 碰一下读码 .-> S
    end
    subgraph B ["接收方电脑（Trae / 同事 B）"]
        R["agent-bridge recv"] --> C[剪贴板]
        R --> F[文件 / 目录]
        R --> E["--exec: 下一个程序"]
        D2[蓝牙 dongle] -. 广播码 .-> R
    end
    S == "SPAKE2 + ChaCha20-Poly1305 加密<br/>本机 / 局域网 / 中继 TCP" ==> R
    R -. 显示 .-> CODE["一次性配对码<br/>42-amber-fox"]
    CODE -. "口述 / 聊天 / 二维码 / NFC / 蓝牙" .-> S
```

## 特性

- **一次性配对码**（`42-amber-fox`）：用后即焚、5 分钟过期、错 5 次中止
- **零配置发现**：本机走注册文件；局域网走 mDNS（只广播码的指纹，不广播码）
- **端到端加密**：SPAKE2（短码无法离线爆破）+ ChaCha20-Poly1305 双向独立密钥
- **任意载荷**：文本、文件（流式不限大小）、整个目录（自动打包/解包）、剪贴板对剪贴板
- **任意去处**：stdout 管道、文件、系统剪贴板、`--exec` 直接喂给下一个程序
- **菜单栏小 bot**：一键接收→剪贴板+系统通知（纯 Rust，无 web 栈）
- **可安装 AI skill**：在 Qoder / Claude Code 里说「把输出发给同事，码是 xxx」即可
- **硬件碰传**：`send --tap` 靠近 10-20cm 自动读码——读 ESP32 dongle，或**接收方电脑自带蓝牙**（`recv --ble`，零硬件）；固件支持 NFC 写标签
- **网络兜底**：`--addr ip:port` 直连（mDNS 被禁的公司网络）；Tailscale/ZeroTier 可用
- **跨互联网中继**：自建 `agent-bridge relay`，两端加 `--relay 主机:端口`；中继只见指纹与密文，加密仍是端到端
- **一对多广播**：`send --code "码1,码2,..."` 一条命令把同一内容发给多个接收方
- **可选审计日志**：`recv/send --log` 只记元数据，`agent-bridge history` 回看（不记配对码与内容）

## 安装

**预编译包**：到 [Releases](https://github.com/Erimons-chan/agent-bridge/releases) 下载对应平台（macOS arm64 `.tar.gz`、Windows x64 `.zip`、Linux x64 `.tar.gz` + `.deb`）：

```bash
# Debian / Ubuntu
sudo dpkg -i agent-bridge-linux-x86_64.deb
```

Homebrew formula 与 winget 清单已备好在 [packaging/](packaging/)（tap 仓库发布 / winget-pkgs 提交待办）。

**cargo 安装**（已发布到 [crates.io](https://crates.io/crates/agent-bridge-cli)；包名是 agent-bridge-cli，装好的命令仍是 `agent-bridge`）：

```bash
cargo install agent-bridge-cli                                # 核心：本机/局域网/中继/广播
cargo install agent-bridge-cli --features tray,hardware,ble   # + 菜单栏 bot、dongle 串口、碰一下
```

**源码安装：**

```bash
git clone https://github.com/Erimons-chan/agent-bridge.git
cd agent-bridge
./install.sh    # 编译 + 装到 ~/.local/bin + 装 skill + 打包 macOS .app
```

需要 [Rust](https://rustup.rs) 1.75+。macOS 会额外生成 `target/AgentBridge.app`，拖进 `/Applications` 即有菜单栏图标（可加登录项常驻）。

## 如何使用（30 秒上手）

完整操作手册（安装、分场景步骤、预期输出、故障排查）：**[docs/USAGE.md](docs/USAGE.md)**。

最常用场景：A 电脑 AI 工具的输出 → B 电脑另一个 AI 工具。

**① B 开接收**（任意终端）：

```bash
agent-bridge recv --clipboard
#   配对码:  42-amber-fox
#   有效期 300 秒 · 一次性 · 本机 + 局域网 · 等待接收…
```

**② 把码告诉 A**（聊天/口头/扫码均可；码 5 分钟过期、用一次即废）。

**③ A 发送**（先复制好内容）：

```bash
agent-bridge send --code 42-amber-fox --clipboard
# 发送完成
```

**④ B 粘贴**：B 显示 `已接收 … → clipboard`，内容已在剪贴板，去目标工具 Cmd/Ctrl+V。

不动剪贴板的替代：`send --code 码 --text "内容"`，或 `cat 输出.md | agent-bridge send --code 码`。传文件/目录/跨互联网/碰一下等见 [操作手册](docs/USAGE.md) 与下方配方。

## 常用配方

```bash
# 剪贴板 → 剪贴板（A 电脑复制，B 电脑粘贴）
agent-bridge recv --clipboard                          # B
agent-bridge send --code 42-amber-fox --clipboard      # A

# 传整个目录（B 自动解包）
agent-bridge recv --out ./incoming                     # B
agent-bridge send --code 42-amber-fox --dir ./src      # A

# 自动化：收到的内容直接进下一个程序
agent-bridge recv --exec "jq .action"

# 安全模式：每笔传输人工确认
agent-bridge recv --clipboard --confirm

# 团队轮流投递 5 轮
agent-bridge recv --out ./inbox --count 5

# 公司网络禁 mDNS：直连
agent-bridge recv --port 51234                         # B 告知 IP
agent-bridge send --code 42-amber-fox --addr 10.0.0.5:51234

# 一对多广播：同一份内容发给三位同事
agent-bridge send --code "42-amber-fox,7-bold-owl,19-calm-elk" --file report.pdf

# 跨互联网：自建中继（任意双方都能访问的主机）
agent-bridge relay --port 9000                                    # 中继主机
agent-bridge recv --clipboard --relay 主机:9000                   # B
agent-bridge send --code 42-amber-fox --text "..." --relay 主机:9000  # A

# 碰一下·零硬件（B 用自带蓝牙广播，需 --features ble 构建）
agent-bridge recv --ble --clipboard                       # B
agent-bridge send --tap --clipboard                       # A 靠近即传

# 碰一下·dongle（B 插 dongle，A 用自带蓝牙）
agent-bridge recv --clipboard --serial /dev/cu.usbmodem1101   # B
agent-bridge send --tap --clipboard                           # A 靠近即传
```

完整参数表见 [英文 README](README.md#usage)，全场景矩阵见 [docs/SCENARIOS.md](docs/SCENARIOS.md)。

## 传输历史（可选）

默认不记录。任一端加 `--log`，每次事件往 `~/.agent-bridge/history.jsonl` 追加一行 JSON：

```bash
agent-bridge recv --clipboard --log                      # B
agent-bridge send --code 42-amber-fox --text "..." --log # A
agent-bridge history                                     # 最近 20 条；-n 50 更多
```

只记**元数据**：UTC 时间、方向、码指纹（**绝不记码本身**）、类型/名称/大小、对端地址、内容 SHA-256、去处、结果（`ok` / `rejected` / `wrong-code`）。内容明文永不落盘；日志写失败只警告、不影响传输。`AGENT_BRIDGE_HOME` 环境变量可整体迁移本地状态（历史 + 会话注册）。

## 跨互联网中继

两台电脑不在同一网络、也没有 VPN？在双方都能访问的主机（VPS、Tailscale 节点、家用服务器）上跑内置中继：

```bash
agent-bridge relay --port 9000                # 中继主机（槽位 300 秒过期，--ttl 可调）
```

然后两端都加 `--relay 主机:9000`（见上方配方）。中继只是一根「会合管道」：按码的**指纹**（不是码本身）配对两个连接，之后原样转发字节。SPAKE2 协商与内容加密仍然发生在发送方和接收方之间——中继被攻破也只能看到密文，最多丢弃/延迟传输，**读不了也伪造不了**。槽位一次性、会过期，错 5 次中止的限制同样生效。

## 安全模型

| 威胁 | 对策 |
|---|---|
| 短码离线爆破 | SPAKE2：码不上网，抓包无可爆破材料 |
| 在线猜码 | 错 5 次中止 + 5 分钟过期 + 一次性 |
| 局域网窃听 | ChaCha20-Poly1305 AEAD，双向独立密钥 |
| 发现层泄码 | mDNS/BLE 只广播 SHA-256 指纹 |
| 篡改/损坏 | AEAD + 整体 SHA-256 + 长度校验 |
| 中间人 | SPAKE2 无码不可参与协商 |
| 中继被攻破 | 中继只转发指纹 + 密文，端到端密钥不经过它 |
| 钓鱼发送方 | `--confirm` 显示来源与摘要后再接受 |

## 硬件碰传

**碰一下传的是码（~15 字节），大内容走 WiFi/局域网。** 详见 [docs/HARDWARE.md](docs/HARDWARE.md) 与 [firmware/](firmware/)（ESP32 固件骨架 + 购物清单 + 接线图）。

| 档 | 硬件 | 成本 | 状态 |
|---|---|---|---|
| 0 | 屏幕二维码 `recv --qr`，手机扫 | 0 元 | ✅ 已发布 |
| 0.5 | **零硬件**：接收方自带蓝牙 `recv --ble` + `send --tap` | 0 元 | ✅ 已发布（macOS/Windows/Linux，`ble` feature） |
| 1 | 手机 NFC 读 dongle 写的 NTAG 贴纸 | ~0.5 元/张 | 🔧 固件就绪 |
| 2 | ESP32-C3 dongle + `send --tap` | ~15 元/块 | ✅ 主机侧已发布 |
| 3 | ESP32 + PN532 动态写 NFC | +~15 元 | 🔧 固件骨架 |

```bash
agent-bridge recv --ble --clipboard          # 接收方：自带蓝牙广播（--features ble 构建）
agent-bridge send --tap --file report.pdf    # 发送方：靠近 10-20cm 即传
```

码本身从不广播：BLE 广播里只有名字 `agent-bridge`，码要建 GATT 连接后才能读到——和 dongle 同一套安全模型。macOS 首次使用会弹蓝牙权限授权。

## 验证

- 26 个测试：单元 + 真实 TCP 端到端（含 5 MiB 分块、错码拒绝、目录解包、exec 管道、历史日志并发写入、中继传输、一对多广播）
- Docker 隔离模拟两台电脑 + macOS→Linux 跨系统：`./scripts/docker-sim.sh`
- GitHub Actions 三平台 CI

## 路线图

- [x] v0.1 核心：本机 + 局域网配对码加密传输
- [x] v0.2 二维码、直连、托盘 bot、skill、dongle 串口钩子
- [x] v0.3 剪贴板互传、目录、exec、确认、多轮、进度、BLE 碰传、补全、CI
- [x] 可选传输历史（`recv/send --log`、`agent-bridge history`）
- [x] v0.4 跨互联网中继（仍端到端加密）、一对多广播、`.deb` 自动构建；Homebrew formula + winget 清单在 `packaging/`
- [x] 电脑自带 BLE 外设模式（`recv --ble`）：macOS/Windows/Linux 零硬件碰传
- [ ] v0.5 NFC 动态标签上板（待购硬件验证）
- [ ] Homebrew tap 发布 / winget-pkgs 提交

## 许可证

[MIT](LICENSE) © 2026 Erimons-chan