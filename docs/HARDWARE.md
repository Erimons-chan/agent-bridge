# 硬件「碰一下」设计文档（v1 预留）

> 状态：主机侧软件已实现（`recv --serial` 写码、`send --tap` BLE 碰读）；
> dongle 固件为骨架（firmware/esp32-bridge），待上板验证。
> 核心协议（配对码 + SPAKE2 + 加密传输）已落地，硬件只是「码的载体」。

## 核心洞察

**碰一下传的是「码」，不是内容。**

- 配对码只有 ~15 字节（`42-amber-fox`），任何低带宽近场信道都够。
- 大内容（可能几百 MB）走 WiFi / 局域网 TCP，复用现有加密通道。
- 这与 magic-wormhole / Apple AirDrop 的「近场发现 + 高速传输」分层一致。

```
┌─────────────┐   BLE/NFC: 配对码(或码指纹+地址)   ┌─────────────┐
│ 电脑 A       │ ─────────── 碰一下 ───────────▶ │ 电脑 B       │
│ (发送方)     │                                  │ (接收方)     │
│             │ ◀════ WiFi/LAN: 加密大内容 ════▶ │             │
└─────────────┘                                  └─────────────┘
```

## 方案一：BLE（推荐先做）

### 角色

- **接收方电脑**：运行 `agent-bridge recv`，同时作为 BLE Peripheral 广播。
- **发送方电脑**：作为 BLE Central 扫描，「碰一下」= 靠近到 RSSI 阈值内自动选中。

### GATT 设计

```
Service UUID:  自定义 128-bit（建议注册或随机生成后固定）
Characteristic「code」:
  - Read:  返回配对码明文（仅近距离可读；见安全节）
  - Notify: 码更新时推送
Characteristic「meta」:
  - Read:  { "fp": "<码指纹>", "ip": "192.168.1.5", "port": 51234, "v": 1 }
```

广播包（Advertising Data）只放 **码指纹前 4 字节 + 厂商 ID**，不放码本身。

### 「碰一下」判定

- RSSI ≥ -50 dBm（约 10~20 cm）持续 300 ms → 判定为「碰」。
- 多台接收方同时在场时，取 RSSI 最强者；UI 上仍显示码供人工核对。

### 硬件参考

- **ESP32-C3 / ESP32-S3**（~15 元）：USB 插电脑，跑 BLE Peripheral，串口接收 `recv` 进程写入的码。
- 电脑自带 BLE 时可直接用系统 API（macOS CoreBluetooth / Windows WinRT / Linux BlueZ），无需外设。**✅ 已实现：`recv --ble`（v0.4，`ble` feature），三平台外设模式，`send --tap` 直接读码。**
- Rust 侧候选库：`btleplug`（Central，跨平台）、`bluer`（Linux Peripheral）。

### 流程

```
B: agent-bridge recv --ble
   → 生成码 → 写 GATT code 特征 → 开始广播（名字 agent-bridge；dongle 另带指纹厂商数据）
A: agent-bridge send --tap
   → 扫描 → RSSI 判定「碰」→ 读 code 特征 → 走现有 LAN 加密传输
```

## 方案二：NFC 标签（最便宜）

- 接收方用 NFC 读写器（ACR122U，~60 元）或 Android 手机把码写入 **NDEF Text Record**。
- 标签贴在工位 / 笔记本上；发送方用手机或读写器「碰一下」读到码。
- 动态码问题：静态标签只能存固定码。两种解法：
  1. 标签存「接收方固定指纹 + 局域网地址」，发送方连上后再走 SPAKE2（码由接收方屏幕显示或二次确认）。
  2. 用带 NFC 动态模拟的硬件（如 ESP32 + NFC 前端），每次 `recv` 重写 NDEF。
- Rust 侧候选库：`pcsc`（读写器）、Android 端用系统 NFC API。

## 方案三：WiFi 兜底（无共同局域网）

同事电脑不在同一网络时：

1. 接收方开临时热点（或 WiFi Direct / AWDL）。
2. 码载体（BLE/NFC/二维码）里附带 SSID + 临时口令。
3. 发送方加入后走同一 TCP 协议。

此方案功耗与权限成本高，列为 v0.4+。

## 安全考量（硬件层新增）

| 风险 | 对策 |
|---|---|
| BLE 广播被远处嗅探 | 广播只含指纹；码在 GATT 连接后才可读 |
| 远处设备伪装「碰一下」 | RSSI 阈值 + 接收方屏幕显示发送方确认（可选 `--confirm`） |
| GATT 明文读码被中间设备 relay | 可选升级为 BLE LE Secure Connections 配对后再读；或码经 NFC 有线信道 |
| NFC 标签被复制 | 码一次性 + 5 分钟过期，复制标签窗口极小 |
| 恶意接收方钓鱼 | 发送方 UI 显示接收方设备名 + 码，人工核对 |

**不变量：无论码从哪个载体来，SPAKE2 + ChaCha20-Poly1305 通道保证内容安全。**
载体被完全攻破的最坏后果 = 攻击者拿到码并抢先连接，接收方会看到错误来源并拒绝（5 次失败即中止）。

## 软件层预留接口（已在 v1 体现）

- `code.rs`：码的生成 / 规范化 / 指纹 —— 硬件只消费这三个函数。
- `rendezvous.rs`：发现层与传输层解耦，新增 BLE/NFC 发现只需实现「指纹 → SocketAddr」。
- `transfer.rs`：传输层不关心码从哪来。

## 里程碑建议

1. **M1**：`recv --ble` + ESP32-C3 USB 外设（BLE Peripheral 固件，串口协议写码）。
2. **M2**：`send --tap`（btleplug 扫描 + RSSI 判定）。
3. **M3**：NFC NDEF 写码 / 读码。
4. **M4**：WiFi Direct 兜底 + Tauri GUI 托盘。