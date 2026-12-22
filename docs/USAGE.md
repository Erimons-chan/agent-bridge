# agent-bridge 使用操作手册

照着敲就能用。全文以两台电脑 A（发送方）/ B（接收方）为例；本机跨工具时，A、B 就是同一台电脑上的两个终端。

## 1. 安装

**方式一：下载预编译二进制（推荐，无需 Rust）**

到 [Releases](https://github.com/Erimons-chan/agent-bridge/releases) 下载对应平台产物：

| 平台 | 文件 | 说明 |
|---|---|---|
| macOS (Apple Silicon) | `agent-bridge-macos-arm64.tar.gz` | 含 `agent-bridge` + `agent-bridge-tray` |
| Windows x64 | `agent-bridge-windows-x86_64.zip` | 两个 exe，解压即用 |
| Linux x64 | `agent-bridge-linux-x86_64.tar.gz` 或 `.deb` | Debian/Ubuntu 直接 `sudo dpkg -i agent-bridge-linux-x86_64.deb` |

解压后把二进制放进 PATH（macOS/Linux 例如 `~/.local/bin`）：

```bash
tar xzf agent-bridge-macos-arm64.tar.gz
mkdir -p ~/.local/bin && mv agent-bridge agent-bridge-tray ~/.local/bin/
agent-bridge --version    # 验证：应输出 agent-bridge 0.4.0
```

**方式二：cargo install（已发布到 crates.io，需 Rust）**

```bash
cargo install agent-bridge-cli                                # 核心：本机/局域网/中继/广播
cargo install agent-bridge-cli --features tray,hardware,ble   # 全功能：+ 菜单栏 bot、dongle、碰一下
```

包名是 `agent-bridge-cli`，装好的命令仍是 `agent-bridge`（全功能版另有 `agent-bridge-tray`），自动进入 `~/.cargo/bin`（确保它在 PATH 里）。

**方式三：源码一键安装（macOS/Linux）**

```bash
git clone https://github.com/Erimons-chan/agent-bridge.git
cd agent-bridge
./install.sh    # 编译 + 装到 ~/.local/bin + 安装 AI skill + 打包 macOS 菜单栏 .app
```

**方式四：cargo 构建**

```bash
cargo build --release                          # 基础版（本机/局域网/中继/广播）
cargo build --release --features ble           # + 碰一下（send --tap / recv --ble）
cargo build --release --features tray,hardware,ble   # 全功能（含菜单栏 bot、dongle 串口）
```

产物在 `target/release/`。Windows 上 `--exec` 走 `cmd /C`，其余用法完全一致。

## 2. 第一次传输（剪贴板 → 剪贴板）

最常用场景：A 上 AI 工具的输出，送到 B 上另一个 AI 工具。

**第 1 步 · B 开接收**（任意终端）：

```bash
agent-bridge recv --clipboard
```

B 显示：

```
  配对码:  42-amber-fox

  有效期 300 秒 · 一次性 · 本机 + 局域网 · 等待接收…
  发送方执行: agent-bridge send --code 42-amber-fox
```

**第 2 步 · 把码告诉 A**：聊天消息、口头、手机扫码（`recv --qr`）都行。码只有 5 分钟寿命且用一次即废，不用紧张。

**第 3 步 · A 发送**（先复制好要传的内容，然后）：

```bash
agent-bridge send --code 42-amber-fox --clipboard
# 输出：发送完成
```

**第 4 步 · B 粘贴**：B 显示 `已接收 1234 字节（text）→ clipboard`，内容已在 B 的系统剪贴板，去目标工具 Ctrl/Cmd+V 即可。

> 不想动剪贴板？A 直接发文本：`agent-bridge send --code 42-amber-fox --text "要传的内容"`；或管道：`cat 输出.md | agent-bridge send --code 42-amber-fox`。

## 3. 分场景操作

### 3.1 传文件（不限大小，流式）

```bash
agent-bridge recv --out ./incoming/report.pdf    # B：指定落盘路径
agent-bridge send --code 42-amber-fox --file report.pdf   # A
```

B 显示 `已接收 … → ./incoming/report.pdf`。

### 3.2 传整个目录（自动打包/解包）

```bash
agent-bridge recv --out ./incoming               # B：指定解包目录
agent-bridge send --code 42-amber-fox --dir ./src         # A：自动 tar
```

B 的 `./incoming/src/…` 就是完整目录树。

### 3.3 收到的内容直接进下一个程序（自动化）

```bash
agent-bridge recv --exec "jq .action"            # B：内容 pipe 给命令 stdin
agent-bridge send --code 42-amber-fox --file result.json  # A
```

Unix 走 `sh -c`，Windows 走 `cmd /C`。命令退出码非 0 会报错。

### 3.4 局域网同事互传

同一 WiFi/网段下，第 2 节的命令原样可用——mDNS 自动发现，无需 IP。B 加了 `--no-lan` 则只能本机收。

### 3.5 公司网络禁 mDNS：直连

```bash
agent-bridge recv --clipboard --port 51234       # B：固定端口，把自己的 IP 告诉 A
agent-bridge send --code 42-amber-fox --clipboard --addr 10.0.0.5:51234   # A
```

Tailscale/ZeroTier 虚拟局域网同样适用（addr 填虚拟网 IP）。

### 3.6 跨互联网：自建中继

在双方都能访问的主机（VPS / 家用服务器 / Tailscale 节点）上：

```bash
agent-bridge relay --port 9000                   # 中继主机，槽位 300 秒过期
```

然后两端都加 `--relay`：

```bash
agent-bridge recv --clipboard --relay 主机IP:9000            # B
agent-bridge send --code 42-amber-fox --text "..." --relay 主机IP:9000   # A
```

中继只经手码的指纹和密文，端到端加密不变——中继被攻破也读不了内容。

### 3.7 一对多广播

三个同事各自 `recv` 拿到三个码，A 一条命令全发：

```bash
agent-bridge send --code "42-amber-fox,7-bold-owl,19-calm-elk" --file report.pdf
```

逐个投递，每个接收方独立加密通道；某个失败会报是第几个。

### 3.8 手机扫码取码

```bash
agent-bridge recv --clipboard --qr               # B：终端渲染二维码
```

手机扫码得到配对码，在任何能跑 agent-bridge 的设备上 `send --code 扫到的码`。

### 3.9 碰一下（零硬件，需 ble feature 构建）

```bash
agent-bridge recv --ble --clipboard              # B：本机蓝牙广播（首次会弹蓝牙权限）
agent-bridge send --tap --clipboard              # A：靠近 B 约 10-20cm，自动读码发送
```

广播里只有名字 `agent-bridge`，码本身要 GATT 连接后才读得到。信号太弱会提示再靠近些；`--rssi -60` 可放宽阈值。同一台电脑自发自收不行（系统蓝牙栈过滤自身广播），需要两台设备。

### 3.10 安全确认 / 团队轮流 / 历史记录

```bash
agent-bridge recv --clipboard --confirm          # B：每笔传输先显示来源+摘要，y 才接受
agent-bridge recv --out ./inbox --count 5        # B：连续 5 轮，每轮新码
agent-bridge recv --clipboard --log              # B：记元数据历史
agent-bridge send --code 42-amber-fox --text "..." --log   # A：同上
agent-bridge history                             # 任意端：最近 20 条（-n 50 更多）
```

历史只记时间/方向/指纹/类型/大小/对端/SHA-256/结果，**绝不记码和内容**。

## 4. 故障排查

| 报错 | 原因 | 解决 |
|---|---|---|
| 本机没有找到该配对码… | 码输错 / 已过期 / 接收方不在本机 | 核对码；B 重新 `recv` 拿新码 |
| 局域网内没有找到该配对码… | 不同网段 / mDNS 被禁 / B 加了 `--no-lan` | 用 3.5 直连或 3.6 中继 |
| 配对码已过期（300 秒内无人发送） | 超时 | B 重新 `recv`；`--ttl 600` 延长 |
| 配对码错误：接收方拒绝了本次连接 | 码不匹配 | 重新核对；注意大小写/空格已自动容忍，但词必须完全一致 |
| 连续 5 次配对码错误，已中止接收 | 防暴力破解 | B 重新 `recv` |
| SHA-256 校验失败 | 数据损坏 | 重发 |
| --tap 需要 ble feature | 构建没开 feature | `cargo build --release --features ble` |
| 没有扫描到 agent-bridge | B 没开 `recv --ble` / 距离太远 | B 先开广播；靠近到 10-20cm |
| 蓝牙不可用（状态 …） | 系统蓝牙关了 / 权限被拒 | 开蓝牙；macOS 系统设置 → 隐私与安全性 → 蓝牙 里允许终端 |
| 剪贴板里没有文本 | A 剪贴板为空或非文本 | 先复制文本，或改用 `--text/--file` |

## 5. 安全须知

- 码一次性 + 5 分钟过期 + 错 5 次中止；SPAKE2 协商，码不上网，抓包无可爆破材料。
- 码可以通过聊天工具传给同事（这正是设计用途），但不要公开发到群里/issue 里——有效期内谁拿到码谁能投递。
- 不信任的发送方场景加 `--confirm`，看清来源和摘要再接受。
- 内容全程 ChaCha20-Poly1305 加密 + SHA-256 校验；中继/路由器只能看到密文。