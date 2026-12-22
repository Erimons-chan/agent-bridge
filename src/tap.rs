// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! BLE "tap to transfer": scan for a nearby agent-bridge dongle, pick the
//! strongest RSSI above a proximity threshold, read the pairing code from
//! its GATT characteristic, then hand it to the normal transfer pipeline.
//! Requires the `ble` feature and a dongle running firmware/esp32-bridge.

use anyhow::{bail, Context, Result};
use btleplug::api::{Central, Manager as _, Peripheral as _, ScanFilter};
use btleplug::platform::{Manager, Peripheral};
use std::time::{Duration, Instant};
use uuid::Uuid;

const CODE_CHAR: &str = "7e400002-b5a3-f393-e0a9-e50e24dcca9e";
const DEVICE_NAME: &str = "agent-bridge";

pub fn read_code(rssi_threshold: i16, timeout: Duration) -> Result<String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async move {
        let manager = Manager::new().await.context("无法初始化 BLE")?;
        let adapter = manager
            .adapters()
            .await?
            .into_iter()
            .next()
            .context("本机没有可用的蓝牙适配器")?;
        adapter
            .start_scan(ScanFilter::default())
            .await
            .context("启动 BLE 扫描失败（检查系统蓝牙权限）")?;

        let deadline = Instant::now() + timeout;
        let scan_start = Instant::now();
        let mut best: Option<(Peripheral, i16)> = None;
        while Instant::now() < deadline {
            for p in adapter.peripherals().await? {
                let Some(props) = p.properties().await? else {
                    continue;
                };
                if props.local_name.as_deref() != Some(DEVICE_NAME) {
                    continue;
                }
                let Some(rssi) = props.rssi else { continue };
                if best.as_ref().map(|(_, r)| rssi > *r).unwrap_or(true) {
                    best = Some((p, rssi));
                }
            }
            // Give nearby devices ~1.5s to be discovered, then commit to the
            // strongest one above the proximity threshold.
            if let Some((_, r)) = &best {
                if *r >= rssi_threshold && scan_start.elapsed() >= Duration::from_millis(1500) {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        let _ = adapter.stop_scan().await;

        let Some((peripheral, rssi)) = best else {
            bail!(
                "没有扫描到 agent-bridge（确认接收方已 recv --ble，或 dongle 已 recv --serial 且刷好固件）"
            );
        };
        if rssi < rssi_threshold {
            bail!(
                "检测到 agent-bridge 但信号太弱 (RSSI {} < {})：把两台设备再靠近一些（约 10-20cm）",
                rssi,
                rssi_threshold
            );
        }

        peripheral.connect().await.context("连接 dongle 失败")?;
        peripheral.discover_services().await?;
        let target = Uuid::parse_str(CODE_CHAR)?;
        let ch = peripheral
            .characteristics()
            .into_iter()
            .find(|c| c.uuid == target)
            .context("dongle 上没有 code 特征（固件版本不匹配？）")?;
        let value = peripheral.read(&ch).await.context("读取配对码失败")?;
        let _ = peripheral.disconnect().await;
        let code = String::from_utf8(value).context("配对码不是有效文本")?;
        let code = code.trim().to_string();
        if code.is_empty() {
            bail!("dongle 当前没有活跃的配对码（接收方可能已结束接收）");
        }
        eprintln!("碰一下成功：从 dongle 读到配对码 {} (RSSI {})", code, rssi);
        Ok(code)
    })
}
