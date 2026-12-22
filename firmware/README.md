# 硬件 dongle（M1 骨架）

> 状态：固件骨架已写好，未上板验证。买件后按本文件接线、刷固件、联调。

## 购物清单

| 件 | 型号 | 参考价 | 用途 |
|---|---|---|---|
| 主控 | ESP32-C3-DevKitM-1（或 ESP32-S3） | ~15-25 元 | BLE 外设 + USB 串口，每台电脑一个 |
| NFC 前端（可选） | PN532 模块（I2C 版） | ~15 元 | 动态写 NFC 标签 |
| NFC 标签（可选） | NTAG213 贴纸 | ~0.5 元/张 | 被写入配对码，手机碰读 |
| 替代方案 | ACR122U 读写器 | ~60 元 | 不想焊 PN532 时的成品选择 |
| 零成本方案 | 手机 NFC + `recv --qr` | 0 元 | Android 手机可直接读写 NTAG；二维码扫码取码 |

## 接线（ESP32-C3 + PN532，I2C）

```
PN532 VCC → 3V3    GND → GND
PN532 SDA → GPIO6  SCL → GPIO7
PN532 拨码：I2C 模式（SET0=ON, SET1=OFF，以模块丝印为准）
```

不接 PN532 也能跑：纯 BLE 模式，注释掉 `ENABLE_NFC` 即可。

## 刷固件

```bash
cd firmware/esp32-bridge
pio run -t upload          # PlatformIO
pio device monitor         # 看到 READY 即就绪
```

Arduino IDE 亦可：装 ESP32 core，打开 .ino，选 ESP32C3 Dev Module。

## 主机联调

```bash
# 接收方（刷好固件的 dongle 插在本机）
cargo build --release --features hardware
agent-bridge recv --clipboard --serial /dev/cu.usbmodem*   # macOS
# Linux: /dev/ttyACM0   Windows: COM3

# dongle 收到 "CODE 42-amber-fox" 后：
#  - BLE 广播码指纹（广播名 agent-bridge）
#  - GATT code 特征可读（近距离连接后）
#  - 可选：把码写入 NFC 标签
# 接收结束自动发 STOP，广播停止
```

发送方「碰一下」读取（**主机侧已实现**，`btleplug` 扫描 + RSSI 判定）：

```bash
agent-bridge send --tap                # 扫描 → RSSI≥-55dBm → 读码 → LAN 传输
agent-bridge send --tap --rssi -45     # 更严格：必须贴得更近
```

当前可用替代：手机装 nRF Connect 读 GATT code 特征，或手机 NFC 碰标签，
把读到的码手动/聊天发给发送方 —— 协议层完全一致。

## 串口协议

| 行 | 方向 | 含义 |
|---|---|---|
| `READY` | dongle→主机 | 上电就绪 |
| `CODE <code>` | 主机→dongle | 新配对码，开始广播/写标签 |
| `META <json>` | 主机→dongle | 补充 ip/port 等元数据 |
| `STOP` | 主机→dongle | 接收结束，停广播清码 |
| `OK` | dongle→主机 | 命令确认 |

## 安全提醒

- 广播包只含指纹前 4 字节，不含码。
- GATT code 特征当前为明文读（M1）；M2 升级 LE Secure Connections 配对后读。
- 码一次性 + 5 分钟过期，标签被复制的窗口极小。