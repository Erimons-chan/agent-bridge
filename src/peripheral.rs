// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! Built-in BLE peripheral mode: the receiving computer acts as the dongle.
//! It advertises the name `agent-bridge` and serves the pairing code through
//! the same GATT characteristic the ESP32 firmware exposes, so `send --tap`
//! works with no extra hardware. Requires the `ble` feature.
//!
//! The code itself is never advertised — only readable via a GATT connection,
//! exactly like the dongle. Advertising carries just the device name, which
//! is what tap.rs scans for.

use anyhow::Result;

pub const SERVICE_UUID: &str = "7e400001-b5a3-f393-e0a9-e50e24dcca9e";
pub const CODE_UUID: &str = "7e400002-b5a3-f393-e0a9-e50e24dcca9e";
const DEVICE_NAME: &str = "agent-bridge";

/// RAII handle: advertising + GATT service run until dropped.
pub struct PeripheralGuard(#[allow(dead_code)] imp::PeripheralGuard);

impl PeripheralGuard {
    pub fn start(code: &str) -> Result<Self> {
        Ok(Self(imp::start(code)?))
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::{CODE_UUID, DEVICE_NAME, SERVICE_UUID};
    use anyhow::{anyhow, bail, Result};
    use dispatch2::DispatchQueue;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, ProtocolObject};
    use objc2::{define_class, msg_send, AnyThread, DefinedClass};
    use objc2_core_bluetooth::{
        CBATTError, CBATTRequest, CBAdvertisementDataLocalNameKey, CBAttributePermissions,
        CBCharacteristic, CBCharacteristicProperties, CBManagerState, CBMutableCharacteristic,
        CBMutableService, CBPeripheralManager, CBPeripheralManagerDelegate, CBService, CBUUID,
    };
    use objc2_foundation::{
        NSArray, NSData, NSDictionary, NSError, NSObject, NSObjectProtocol, NSString,
    };
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopRunInMode(
            mode: *const c_void,
            seconds: f64,
            return_after_source_handled: bool,
        ) -> i32;
    }

    struct Ivars {
        code: Arc<Mutex<String>>,
        ready: Mutex<Option<mpsc::Sender<Result<()>>>>,
    }

    impl Ivars {
        fn signal(&self, r: Result<()>) {
            if let Some(tx) = self.ready.lock().unwrap().take() {
                let _ = tx.send(r);
            }
        }
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "AgentBridgePeripheralDelegate"]
        #[ivars = Ivars]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl CBPeripheralManagerDelegate for Delegate {
            #[unsafe(method(peripheralManagerDidUpdateState:))]
            fn did_update_state(&self, manager: &CBPeripheralManager) {
                let state = unsafe { manager.state() };
                if state != CBManagerState::PoweredOn {
                    if matches!(
                        state,
                        CBManagerState::PoweredOff
                            | CBManagerState::Unauthorized
                            | CBManagerState::Unsupported
                    ) {
                        self.ivars().signal(Err(anyhow!(
                            "蓝牙不可用（状态 {}）：请开启系统蓝牙，并在弹窗中允许蓝牙权限",
                            state.0
                        )));
                    }
                    return;
                }
                unsafe {
                    let service_uuid = CBUUID::UUIDWithString(&NSString::from_str(SERVICE_UUID));
                    let char_uuid = CBUUID::UUIDWithString(&NSString::from_str(CODE_UUID));
                    // value: None forces reads through didReceiveReadRequest,
                    // so each round serves the current code.
                    let ch = CBMutableCharacteristic::initWithType_properties_value_permissions(
                        CBMutableCharacteristic::alloc(),
                        &char_uuid,
                        CBCharacteristicProperties::Read,
                        None,
                        CBAttributePermissions::Readable,
                    );
                    let service = CBMutableService::initWithType_primary(
                        CBMutableService::alloc(),
                        &service_uuid,
                        true,
                    );
                    let chars: Retained<NSArray<CBCharacteristic>> =
                        NSArray::from_retained_slice(&[ch.into_super()]);
                    service.setCharacteristics(Some(&chars));
                    manager.addService(&service);
                }
            }

            #[unsafe(method(peripheralManager:didAddService:error:))]
            fn did_add_service(
                &self,
                manager: &CBPeripheralManager,
                _service: &CBService,
                error: Option<&NSError>,
            ) {
                if let Some(e) = error {
                    self.ivars().signal(Err(anyhow!(
                        "添加 BLE 服务失败: {}",
                        e.localizedDescription()
                    )));
                    return;
                }
                let adv = unsafe {
                    NSDictionary::<NSString, AnyObject>::from_slices(
                        &[CBAdvertisementDataLocalNameKey],
                        &[&NSString::from_str(DEVICE_NAME)],
                    )
                };
                unsafe {
                    manager.startAdvertising(Some(&adv));
                }
            }

            #[unsafe(method(peripheralManagerDidStartAdvertising:error:))]
            fn did_start_advertising(
                &self,
                _manager: &CBPeripheralManager,
                error: Option<&NSError>,
            ) {
                match error {
                    Some(e) => self.ivars().signal(Err(anyhow!(
                        "BLE 广播启动失败: {}",
                        e.localizedDescription()
                    ))),
                    None => self.ivars().signal(Ok(())),
                }
            }

            #[unsafe(method(peripheralManager:didReceiveReadRequest:))]
            fn did_receive_read(&self, manager: &CBPeripheralManager, request: &CBATTRequest) {
                let code = self.ivars().code.lock().unwrap().clone();
                unsafe {
                    request.setValue(Some(&NSData::from_vec(code.into_bytes())));
                    manager.respondToRequest_withResult(request, CBATTError::Success);
                }
            }
        }
    );

    impl Delegate {
        fn new(ivars: Ivars) -> Retained<Self> {
            let this = Self::alloc().set_ivars(ivars);
            unsafe { msg_send![super(this), init] }
        }
    }

    pub struct PeripheralGuard {
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    pub fn start(code: &str) -> Result<PeripheralGuard> {
        let code = Arc::new(Mutex::new(code.to_string()));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Result<()>>();
        let ivars = Ivars {
            code,
            ready: Mutex::new(Some(tx)),
        };
        let stop_thread = stop.clone();
        let thread = thread::spawn(move || {
            let queue = DispatchQueue::new("agent-bridge-peripheral", None);
            let delegate = Delegate::new(ivars);
            // CBPeripheralManager's delegate is unretained; keep it alive here.
            let manager = unsafe {
                CBPeripheralManager::initWithDelegate_queue(
                    CBPeripheralManager::alloc(),
                    Some(ProtocolObject::from_ref(&*delegate)),
                    Some(&queue),
                )
            };
            while !stop_thread.load(Ordering::Relaxed) {
                unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.2, false) };
            }
            unsafe {
                manager.stopAdvertising();
                manager.removeAllServices();
            }
            drop(manager);
            drop(delegate);
        });
        finish(rx, stop, thread)
    }

    fn finish(
        rx: mpsc::Receiver<Result<()>>,
        stop: Arc<AtomicBool>,
        thread: JoinHandle<()>,
    ) -> Result<PeripheralGuard> {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => Ok(PeripheralGuard {
                stop,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                stop.store(true, Ordering::Relaxed);
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                let _ = thread.join();
                bail!("BLE 外设初始化超时（10 秒）：检查系统蓝牙是否开启、是否已授权蓝牙权限")
            }
        }
    }

    impl Drop for PeripheralGuard {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::{CODE_UUID, DEVICE_NAME, SERVICE_UUID};
    use anyhow::{bail, Context, Result};
    use std::sync::{Arc, Mutex};
    use windows::core::{GUID, HSTRING};
    use windows::Devices::Bluetooth::Advertisement::BluetoothLEAdvertisementPublisher;
    use windows::Devices::Bluetooth::BluetoothError;
    use windows::Devices::Bluetooth::GenericAttributeProfile::{
        GattCharacteristicProperties, GattLocalCharacteristic, GattLocalCharacteristicParameters,
        GattProtectionLevel, GattReadRequestedEventArgs, GattServiceProvider,
        GattServiceProviderAdvertisingParameters,
    };
    use windows::Foundation::TypedEventHandler;
    use windows::Storage::Streams::DataWriter;

    pub struct PeripheralGuard {
        provider: GattServiceProvider,
        characteristic: GattLocalCharacteristic,
        read_token: i64,
        publisher: BluetoothLEAdvertisementPublisher,
    }

    fn guid(s: &str) -> Result<GUID> {
        let hex: String = s.chars().filter(|c| *c != '-').collect();
        Ok(GUID::from_u128(
            u128::from_str_radix(&hex, 16).context("UUID 格式错误")?,
        ))
    }

    pub fn start(code: &str) -> Result<PeripheralGuard> {
        let code = Arc::new(Mutex::new(code.to_string()));
        let service_uuid = guid(SERVICE_UUID)?;
        let char_uuid = guid(CODE_UUID)?;

        let result = GattServiceProvider::CreateAsync(service_uuid)
            .context("创建 GATT 服务失败（需要支持外设角色的蓝牙适配器）")?
            .get()
            .context("等待 GATT 服务创建失败")?;
        if result.Error()? != BluetoothError::Success {
            bail!("创建 GATT 服务失败（BluetoothError {:?}）", result.Error()?);
        }
        let provider = result.ServiceProvider()?;

        let params = GattLocalCharacteristicParameters::new()?;
        params.SetCharacteristicProperties(GattCharacteristicProperties::Read)?;
        params.SetReadProtectionLevel(GattProtectionLevel::Plain)?;
        let chr_result = provider
            .Service()?
            .CreateCharacteristicAsync(char_uuid, &params)?
            .get()?;
        if chr_result.Error()? != BluetoothError::Success {
            bail!("创建 code 特征失败");
        }
        let characteristic = chr_result.Characteristic()?;

        let handler = TypedEventHandler::<GattLocalCharacteristic, GattReadRequestedEventArgs>::new(
            move |_sender, args| {
                let Some(args) = args.as_ref() else {
                    return Ok(());
                };
                let deferral = args.GetDeferral()?;
                let request = args.GetRequestAsync()?.get()?;
                let current = code.lock().unwrap().clone();
                let writer = DataWriter::new()?;
                writer.WriteBytes(current.as_bytes())?;
                request.RespondWithValue(&writer.DetachBuffer()?)?;
                deferral.Complete()?;
                Ok(())
            },
        );
        let read_token = characteristic.ReadRequested(&handler)?;

        let adv_params = GattServiceProviderAdvertisingParameters::new()?;
        adv_params.SetIsConnectable(true)?;
        adv_params.SetIsDiscoverable(true)?;
        provider.StartAdvertisingWithParameters(&adv_params)?;

        // GattServiceProvider advertises the system device name; a second
        // publisher contributes the `agent-bridge` local name tap.rs matches.
        let publisher = BluetoothLEAdvertisementPublisher::new()?;
        publisher
            .Advertisement()?
            .SetLocalName(&HSTRING::from(DEVICE_NAME))?;
        publisher.Start()?;

        Ok(PeripheralGuard {
            provider,
            characteristic,
            read_token,
            publisher,
        })
    }

    impl Drop for PeripheralGuard {
        fn drop(&mut self) {
            let _ = self.characteristic.RemoveReadRequested(self.read_token);
            let _ = self.provider.StopAdvertising();
            let _ = self.publisher.Stop();
        }
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{CODE_UUID, DEVICE_NAME, SERVICE_UUID};
    use anyhow::{anyhow, bail, Context, Result};
    use dbus::arg::{Append, Arg, ArgType, IterAppend, PropMap, RefArg, Variant};
    use dbus::blocking::Connection;
    use dbus::channel::{MatchingReceiver, Sender};
    use dbus::message::MatchRule;
    use dbus::strings::{ErrorName, Path, Signature};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc, Mutex};
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    const APP_PATH: &str = "/com/agentbridge/peripheral";
    const SERVICE_PATH: &str = "/com/agentbridge/peripheral/service0";
    const CHAR_PATH: &str = "/com/agentbridge/peripheral/service0/char0";
    const ADV_PATH: &str = "/com/agentbridge/peripheral/adv0";
    const BLUEZ: &str = "org.bluez";
    const ADAPTER: &str = "/org/bluez/hci0";

    fn service_props() -> PropMap {
        let mut m = PropMap::new();
        m.insert("UUID".into(), Variant(Box::new(SERVICE_UUID.to_string())));
        m.insert("Primary".into(), Variant(Box::new(true)));
        m
    }

    fn char_props() -> PropMap {
        let mut m = PropMap::new();
        m.insert("UUID".into(), Variant(Box::new(CODE_UUID.to_string())));
        m.insert(
            "Service".into(),
            Variant(Box::new(Path::from(SERVICE_PATH))),
        );
        m.insert("Flags".into(), Variant(Box::new(vec!["read".to_string()])));
        m
    }

    fn adv_props() -> PropMap {
        let mut m = PropMap::new();
        m.insert("Type".into(), Variant(Box::new("peripheral".to_string())));
        m.insert(
            "LocalName".into(),
            Variant(Box::new(DEVICE_NAME.to_string())),
        );
        m.insert(
            "ServiceUUIDs".into(),
            Variant(Box::new(vec![SERVICE_UUID.to_string()])),
        );
        m
    }

    fn props_for(path: &str, iface: &str) -> Option<PropMap> {
        match (path, iface) {
            (SERVICE_PATH, "org.bluez.GattService1") => Some(service_props()),
            (CHAR_PATH, "org.bluez.GattCharacteristic1") => Some(char_props()),
            (ADV_PATH, "org.bluez.LEAdvertisement1") => Some(adv_props()),
            _ => None,
        }
    }

    // BlueZ requires GetManagedObjects on the application root. Path has no
    // DictKey impl, so build a{oa{sa{sv}}} manually with IterAppend.
    struct ManagedObjects;

    impl Arg for ManagedObjects {
        const ARG_TYPE: ArgType = ArgType::Array;
        fn signature() -> Signature<'static> {
            Signature::from("a{oa{sa{sv}}}")
        }
    }

    impl Append for ManagedObjects {
        fn append_by_ref(&self, ia: &mut IterAppend) {
            ia.append_array(&Signature::from("{oa{sa{sv}}}"), |ia| {
                for (path, iface, props) in [
                    (SERVICE_PATH, "org.bluez.GattService1", service_props()),
                    (CHAR_PATH, "org.bluez.GattCharacteristic1", char_props()),
                    (ADV_PATH, "org.bluez.LEAdvertisement1", adv_props()),
                ] {
                    ia.append_dict_entry(|ia| {
                        ia.append(Path::from(path));
                        ia.append_array(&Signature::from("{sa{sv}}"), |ia| {
                            ia.append_dict_entry(|ia| {
                                ia.append(iface);
                                ia.append(props);
                            });
                        });
                    });
                }
            });
        }
    }

    fn handle(msg: &dbus::message::Message, conn: &Connection, code: &Arc<Mutex<String>>) -> bool {
        let path = msg.path().map(|p| p.to_string()).unwrap_or_default();
        let iface = msg.interface().map(|i| i.to_string()).unwrap_or_default();
        let member = msg.member().map(|m| m.to_string()).unwrap_or_default();
        let reply = match (path.as_str(), iface.as_str(), member.as_str()) {
            (APP_PATH, "org.freedesktop.DBus.ObjectManager", "GetManagedObjects") => {
                msg.method_return().append1(ManagedObjects)
            }
            (CHAR_PATH, "org.bluez.GattCharacteristic1", "ReadValue") => {
                let current = code.lock().unwrap().clone();
                msg.method_return().append1(current.into_bytes())
            }
            (ADV_PATH, "org.bluez.LEAdvertisement1", "Release") => msg.method_return(),
            (p, "org.freedesktop.DBus.Properties", "Get") => {
                let (iface_name, prop_name) = msg.get2::<String, String>();
                let value = iface_name.zip(prop_name).and_then(|(i, n)| {
                    props_for(p, &i).and_then(|m| m.get(&n).map(|v| v.0.box_clone()))
                });
                match value {
                    Some(v) => msg.method_return().append1(Variant(v)),
                    None => msg.error(
                        &ErrorName::from("org.freedesktop.DBus.Error.InvalidArgs"),
                        c"unknown property",
                    ),
                }
            }
            (p, "org.freedesktop.DBus.Properties", "GetAll") => {
                let iface_name = msg.get1::<String>().unwrap_or_default();
                msg.method_return()
                    .append1(props_for(p, &iface_name).unwrap_or_default())
            }
            _ => msg.error(
                &ErrorName::from("org.freedesktop.DBus.Error.UnknownMethod"),
                c"unknown method",
            ),
        };
        let _ = conn.send(reply);
        true
    }

    pub struct PeripheralGuard {
        stop: Arc<AtomicBool>,
        thread: Option<JoinHandle<()>>,
    }

    pub fn start(code: &str) -> Result<PeripheralGuard> {
        let code = Arc::new(Mutex::new(code.to_string()));
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<Result<()>>();
        let code_thread = code.clone();
        let stop_thread = stop.clone();
        let thread = thread::spawn(move || {
            let conn = match Connection::new_system() {
                Ok(c) => c,
                Err(e) => {
                    let _ = tx.send(Err(anyhow!("无法连接系统 D-Bus: {}", e)));
                    return;
                }
            };
            let code_handler = code_thread.clone();
            conn.start_receive(
                MatchRule::new_method_call(),
                Box::new(move |msg, c| handle(&msg, c, &code_handler)),
            );
            let proxy = conn.with_proxy(BLUEZ, ADAPTER, Duration::from_secs(5));
            let reg = (|| -> Result<()> {
                proxy
                    .method_call::<(), _, _, _>(
                        "org.bluez.GattManager1",
                        "RegisterApplication",
                        (Path::from(APP_PATH), PropMap::new()),
                    )
                    .context("注册 GATT 服务失败")?;
                proxy
                    .method_call::<(), _, _, _>(
                        "org.bluez.LEAdvertisingManager1",
                        "RegisterAdvertisement",
                        (Path::from(ADV_PATH), PropMap::new()),
                    )
                    .context("注册 BLE 广播失败")?;
                Ok(())
            })();
            if let Err(e) = reg {
                let _ = tx.send(Err(e.context(
                    "BlueZ 注册失败：确认蓝牙适配器存在（bluetoothctl list）且已开启",
                )));
                return;
            }
            let _ = tx.send(Ok(()));
            while !stop_thread.load(Ordering::Relaxed) {
                if let Err(e) = conn.process(Duration::from_millis(100)) {
                    eprintln!("BLE 外设 D-Bus 错误: {}", e);
                    break;
                }
            }
            let _ = proxy.method_call::<(), _, _, _>(
                "org.bluez.LEAdvertisingManager1",
                "UnregisterAdvertisement",
                (Path::from(ADV_PATH),),
            );
            let _ = proxy.method_call::<(), _, _, _>(
                "org.bluez.GattManager1",
                "UnregisterApplication",
                (Path::from(APP_PATH),),
            );
        });
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => Ok(PeripheralGuard {
                stop,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                stop.store(true, Ordering::Relaxed);
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                stop.store(true, Ordering::Relaxed);
                let _ = thread.join();
                bail!("BLE 外设初始化超时（10 秒）：检查 BlueZ 与蓝牙适配器状态")
            }
        }
    }

    impl Drop for PeripheralGuard {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod imp {
    use anyhow::{bail, Result};

    pub struct PeripheralGuard;

    pub fn start(_code: &str) -> Result<PeripheralGuard> {
        bail!("本平台暂不支持内置 BLE 外设模式（支持 macOS / Windows / Linux）")
    }

    impl Drop for PeripheralGuard {
        fn drop(&mut self) {}
    }
}
