# agent-bridge

> 把一个 AI 工具的输出，安全地送到另一个工具 —— 本机跨工具、局域网跨电脑，未来支持蓝牙 / NFC「碰一下」。

**Rust 实现 · 单二进制 · 无服务器 · 无账号 · MIT 开源**

## 解决什么痛点

- **小范围**：同一台电脑开了 Qoder、Trae 等多个 AI 工具，想把一个工具的输出直接给另一个，不想搞多智能体通信框架。
- **大范围**：同事之间用不同电脑、不同工具，想互相传输出内容。
- **硬件方向**：蓝牙 / WiFi / NFC「碰一下」拿到当前输出 —— 本质上传的是「配对码」，大内容走局域网。见 [docs/HARDWARE.md](docs/HARDWARE.md)。

## 核心模型：配对码

接收方生成一个**一次性配对码**（如 `42-amber-fox`），发送方凭码投递：

```
接收方 (Trae / 同事 B)                    发送方 (Qoder / 同事 A)
─────────────────────                    ─────────────────────
$ agent-bridge recv --clipboard          $ agent-bridge send --code 42-amber-fox --text "..."
  配对码: 42-amber-fox                    # 或管道:  cat output.md | agent-bridge send --code 42-amber-fox
  等待接收…                               # 或文件:  agent-bridge send --code 42-amber-fox --file report.pdf
  ✓ 已写入剪贴板                          ✓ 发送完成
```

- 同机：通过本地注册文件自动发现，零配置。
- 局域网：mDNS 自动发现，**广播的是码的指纹（SHA-256 前 8 字节），不是码本身**。
- 不需要知道对方 IP，不需要服务器，不需要注册。

## 安装

```bash
# 从源码（需要 Rust 1.75+）
cargo install --path .

# 或编译 release
cargo build --release   # 产物: target/release/agent-bridge
```

## 用法

### 接收 `recv`

| 参数 | 说明 |
|---|---|
| （默认） | 内容输出到 stdout，可接管道 |
| `--out <file>` | 写入文件 |
| `--clipboard` | 写入系统剪贴板（UTF-8 文本），直接去另一个工具里粘贴 |
| `--no-lan` | 仅本机接收，关闭局域网广播 |
| `--ttl <secs>` | 配对码有效期，默认 300 秒 |
| `--qr` | 终端显示配对码二维码，手机扫码取码 |
| `--port <port>` | 固定监听端口（配合 `send --addr` 直连） |
| `--serial <dev>` | 把码写入硬件 dongle 串口（需 `--features hardware`） |

### 发送 `send`

| 参数 | 说明 |
|---|---|
| `--code <code>` | 必填，接收方显示的配对码（大小写、空格、`-` 均可容错） |
| `--text <text>` | 直接发送文本 |
| `--file <path>` | 流式发送文件，不限大小 |
| （默认） | 从 stdin 读取 |
| `--local` | 只在本机查找接收方 |
| `--timeout <secs>` | 查找接收方超时，默认 15 秒 |
| `--addr <ip:port>` | 跳过自动发现直连（mDNS 被禁的公司网络兜底） |

### 典型场景

```bash
# 场景 1：本机 Qoder → Trae（Trae 侧先 recv --clipboard，Qoder 侧管道发送）
echo "重构建议：..." | agent-bridge send --code 42-amber-fox

# 场景 2：同事之间传文件（同一局域网）
# 同事 B:
agent-bridge recv --out ./from-alice.zip
# 同事 A:
agent-bridge send --code 7-coral-fox --file ./build.zip

# 场景 3：接收后直接进管道给另一个程序
agent-bridge recv --no-lan | another-tool --stdin
```

## 安全设计

| 威胁 | 对策 |
|---|---|
| 短码被离线暴力破解 | **SPAKE2** 口令认证密钥交换：码不落地传输，抓包无法离线穷举 |
| 在线猜码 | 接收方最多容忍 **5 次**错误尝试，随后中止；码 5 分钟过期、一次性使用 |
| 局域网窃听 | 全部载荷 **ChaCha20-Poly1305** 端到端加密，双向独立密钥 + 计数器 nonce |
| mDNS 广播泄露码 | 只广播码的 SHA-256 指纹，无法反推出码 |
| 数据损坏 / 篡改 | AEAD 认证 + 整体 SHA-256 校验 + 长度校验 |
| 中间人 | SPAKE2 本身抗 MITM：不知道码的第三方无法参与密钥协商 |

码空间约 22.6 bit（100 × 256 词 × 256 词），配合在线次数限制与短有效期，安全模型与 magic-wormhole 同类。

## 协议（v1）

```
TCP 连接
 ├─ 帧: SPAKE2 消息（发送方 → 接收方 → 发送方）
 ├─ 帧: 加密确认字（发送方）→ 明文状态字节 0/1（接收方）
 ├─ 帧: 加密 JSON 头 {kind, name, size}
 ├─ 帧×N: 加密数据块（≤1 MiB）
 ├─ 帧: 加密空帧（EOF）
 ├─ 帧: 加密 SHA-256 摘要
 └─ 帧: 加密 ack
```

帧格式：`u32 BE 长度 + 字节`。发现层（本地注册文件 / mDNS）与传输层解耦，蓝牙 / NFC 只需替换「码的载体」，见硬件设计文档。

## 托盘小 bot（菜单栏应用）

接收端彻底告别终端：一键「开始接收 → 剪贴板」，收到内容弹系统通知。

```bash
cargo build --release --features tray
./target/release/agent-bridge-tray
```

纯 Rust（tao + tray-icon），macOS / Windows / Linux，复用同一加密核心。

## Skill（AI 工具内直接调用）

`skills/agent-bridge/` 是可安装的 Qoder / Claude Code skill：

```bash
cp -R skills/agent-bridge ~/.qoder-cn/skills/     # Qoder 用户级
cp -R skills/agent-bridge ~/.claude/skills/       # Claude Code
```

之后在对话里说「把这段输出发给同事，码是 42-amber-fox」即可自动调用。

## 硬件「碰一下」

见 [docs/HARDWARE.md](docs/HARDWARE.md) 与 [firmware/](firmware/)：
ESP32 dongle 固件骨架（BLE 广播 + NFC 写码），`recv --serial` 已预留主机侧钩子。
路线：二维码（0 元）→ 手机 NFC → 自带 BLE → 专用 dongle。

## 路线图

- [x] v0.1 本机 + 局域网，配对码安全传输（文本 / 文件 / 剪贴板）
- [x] v0.2 二维码显示、`--addr` 直连兜底、托盘小 bot、可安装 skill、硬件串口钩子
- [ ] v0.3 BLE 外设模式：硬件「碰一下」传码（ESP32 固件已出骨架）
- [ ] v0.4 NFC NDEF 动态写码；WiFi Direct / 热点兜底（无共同局域网时）
- [ ] 跨网段中继服务器（可选，内容仍端到端加密）

## 开发

```bash
cargo test        # 单元 + 端到端测试（真实 TCP 回环）
cargo clippy
```

## 许可证

[MIT](LICENSE) © 2026 m15993185163