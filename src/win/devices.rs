//! Connected Bluetooth devices + battery (SetupAPI, WinRT, GATT).
#![allow(unused_imports)]
#[cfg(windows)]
use super::common::*;
use crate::state::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
#[cfg(windows)]
use std::time::Duration;
use std::time::Instant;
#[cfg(windows)]
use windows::core::*;
#[cfg(windows)]
use windows::Win32::Foundation::*;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------- Connected devices + battery ----------
// v7 bug: battery was read as "System.Devices.BatteryLife" from
// the Bluetooth association endpoint, where Windows does not
// publish it, and polling was every 20s — so devices appeared
// late and battery never showed. The level Windows Settings
// shows for classic Bluetooth (headphones via Hands-Free) is
// DEVPKEY_Bluetooth_Battery {104EA319-6EE2-4701-BD47-
// 8DDBF425BBE5} pid 2, published on a PnP service node
// (e.g. "<name> Hands-Free AG"), joined to the physical device
// by ContainerId. v8 routes, merged:
//  1. SetupAPI sweep of present PnP nodes: battery property +
//     container + friendly name (classic BT headphones etc.)
//  2. WinRT connected classic + BLE association endpoints
//     (names/kind, container id, BatteryLife/BatteryLifePercent
//     if present)
//  3. BLE GATT Battery Service 0x180F / level 0x2A19 for BLE
//     devices still missing a level (single bounded worker,
//     cached, failure backoff — audit H7)
// Refresh: immediately on page open, every 2.5s while the
// Devices page is visible, every 15s in background.
// Disabled Devices page = no work (audit): app.rs mirrors
// cfg.show_devices here (same gate pattern as
// win/system.rs; the battery peek is fed by the system
// poller, not this worker). While disabled: no SetupAPI /
// WinRT / GATT fetches and no snapshots. Default off so
// nothing polls before app.rs applies the saved config.
static DEVICES_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_devices_enabled(enabled: bool) {
    DEVICES_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn spawn_devices(tx: SyncSender<Vec<DeviceItem>>, rx: Receiver<DeviceCmd>) {
    crate::log::info("devices worker starting");
    std::thread::spawn(move || {
        let reason = devices_worker(tx, rx);
        crate::log::warn(&format!("devices worker exiting: {reason}"));
    });
}

fn devices_worker(tx: SyncSender<Vec<DeviceItem>>, rx: Receiver<DeviceCmd>) -> &'static str {
    // WinRT calls (DeviceInformation/Bluetooth) need an
    // initialized apartment on this thread; without it
    // FindAllAsync can fail silently and the list stays
    // empty (suspected contributor to the v9 empty list).
    unsafe {
        let _ = windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        );
    }
    let mut fast = false;
    let mut was_enabled = false;
    // Single bounded GATT worker + battery cache (H7),
    // owned by this worker for its whole life.
    let mut gatt = GattService::new();
    let mut last_count: Option<usize> = None;
    loop {
        if !DEVICES_ENABLED.load(Ordering::Relaxed) {
            if was_enabled {
                was_enabled = false;
                crate::log::info("devices worker disabled; polling stopped");
            }
            // Park until re-enabled. SetFast is still
            // tracked; Refresh is ignored (enabling
            // triggers a fetch on the next loop). app.rs
            // also sends Refresh on enable to wake the
            // long background wait below immediately.
            match rx.recv_timeout(Duration::from_millis(500)) {
                Ok(DeviceCmd::SetFast(f)) => fast = f,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return "command channel closed";
                }
                _ => {}
            }
            continue;
        }
        if !was_enabled {
            was_enabled = true;
            crate::log::info("devices worker enabled");
        }
        let fetch_start = Instant::now();
        let items = fetch_devices(&mut gatt);
        // Worker health (H9): log count changes and slow
        // sweeps only, never every poll.
        if last_count != Some(items.len()) {
            crate::log::info(&format!(
                "devices snapshot: {} connected (fetch {}ms)",
                items.len(),
                fetch_start.elapsed().as_millis()
            ));
            last_count = Some(items.len());
        } else if fetch_start.elapsed() > Duration::from_secs(5) {
            crate::log::warn(&format!(
                "devices fetch slow: {}ms",
                fetch_start.elapsed().as_millis()
            ));
        }
        if !send_latest(&tx, items) {
            return "snapshot channel closed";
        }
        let wait = if fast { 2500 } else { 15000 };
        match rx.recv_timeout(Duration::from_millis(wait)) {
            Ok(DeviceCmd::Refresh) => {}
            Ok(DeviceCmd::SetFast(f)) => fast = f,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return "command channel closed";
            }
            Err(_) => {}
        }
        // Drain queued control messages without extra fetches.
        while let Ok(cmd) = rx.try_recv() {
            if let DeviceCmd::SetFast(f) = cmd {
                fast = f;
            }
        }
    }
}

struct RawDevice {
    name: String,
    kind: String,
    battery: Option<u8>,
    container: Option<String>,
    ble_id: Option<String>,
}

fn fetch_devices(gatt: &mut GattService) -> Vec<DeviceItem> {
    // v10: connected-only, but NOT via one selector. v9 made
    // the WinRT connected-status selectors the sole source
    // and they returned nothing on the user's PC while his
    // headphones were connected ("No connected Bluetooth
    // devices"). Now several independent routes, each device
    // admitted only with a positive connected signal:
    //  1. WinRT connected + paired selectors (classic & LE),
    //     per-device IsConnected / ConnectionStatus check.
    //  2. Classic Bluetooth API BluetoothFindFirstDevice
    //     with fReturnConnected (fConnected flag per device).
    //  3. SetupAPI PnP nodes (battery DEVPKEY etc.) admitted
    //     only if the name matches a connected classic
    //     device, the container matches a WinRT-connected
    //     device, or it has a battery value AND an active
    //     audio endpoint of the same name (headphones that
    //     are actually in use). Paired-but-disconnected
    //     devices have none of these signals and stay out.
    let mut merged = winrt_devices();
    let classic = classic_connected_names();
    for name in &classic {
        let key = clean_device_name(name).to_lowercase();
        if !merged
            .iter()
            .any(|d| clean_device_name(&d.name).to_lowercase() == key)
        {
            merged.push(RawDevice {
                name: name.clone(),
                kind: "Bluetooth".into(),
                battery: None,
                container: None,
                ble_id: None,
            });
        }
    }
    let audio = active_audio_names();
    let pnp = setupapi_devices();
    for cand in &pnp {
        let cand_key = clean_device_name(&cand.name).to_lowercase();
        if cand_key.is_empty() {
            continue;
        }
        let matches_connected = classic
            .iter()
            .any(|n| clean_device_name(n).to_lowercase() == cand_key)
            || merged.iter().any(|d| {
                device_key(d) == device_key(cand)
                    || clean_device_name(&d.name).to_lowercase() == cand_key
            });
        let in_use_audio = cand.battery.is_some()
            && audio.iter().any(|a| {
                let a = a.to_lowercase();
                a.contains(&cand_key) || cand_key.contains(&a)
            });
        if !matches_connected && !in_use_audio {
            continue;
        }
        // Join battery onto the connected entry, or admit the
        // PnP node itself when it carries the connected
        // signal (classic-name / active-audio match).
        if let Some(existing) = merged.iter_mut().find(|d| {
            device_key(d) == device_key(cand)
                || clean_device_name(&d.name).to_lowercase() == cand_key
        }) {
            if existing.battery.is_none() {
                existing.battery = cand.battery;
            }
            if existing.container.is_none() {
                existing.container = cand.container.clone();
            }
        } else {
            merged.push(RawDevice {
                name: cand.name.clone(),
                kind: cand.kind.clone(),
                battery: cand.battery,
                container: cand.container.clone(),
                ble_id: None,
            });
        }
    }
    // Dedupe connected endpoints (classic + LE views of the
    // same physical device), keeping any battery value.
    let mut deduped_raw: Vec<RawDevice> = Vec::new();
    for d in merged {
        let key = device_key(&d);
        if let Some(existing) = deduped_raw.iter_mut().find(|e| device_key(e) == key) {
            if existing.battery.is_none() {
                existing.battery = d.battery;
            }
            if existing.ble_id.is_none() {
                existing.ble_id = d.ble_id;
            }
        } else {
            deduped_raw.push(d);
        }
    }
    // GATT battery for connected BLE devices still missing
    // one, via the single bounded worker/cache (H7).
    gatt.apply(&mut deduped_raw);
    let mut out: Vec<DeviceItem> = deduped_raw
        .into_iter()
        .map(|d| DeviceItem {
            name: clean_device_name(&d.name),
            kind: d.kind,
            battery: d.battery.filter(|b| *b <= 100),
        })
        .filter(|d| !d.name.is_empty() && !is_generic_bt_node(&d.name))
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    let mut deduped: Vec<DeviceItem> = Vec::new();
    for d in out {
        if let Some(existing) = deduped
            .iter_mut()
            .find(|e: &&mut DeviceItem| e.name.eq_ignore_ascii_case(&d.name))
        {
            if existing.battery.is_none() {
                existing.battery = d.battery;
            }
        } else {
            deduped.push(d);
        }
    }
    deduped
}

/// Classic Bluetooth connected devices via bluetoothapis:
/// BluetoothFindFirstDevice with fReturnConnected, checking
/// fConnected per device. Independent of WinRT selectors.
fn classic_connected_names() -> Vec<String> {
    use windows::Win32::Devices::Bluetooth::*;
    let mut out = Vec::new();
    unsafe {
        let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
            fReturnAuthenticated: true.into(),
            fReturnRemembered: true.into(),
            fReturnUnknown: false.into(),
            fReturnConnected: true.into(),
            fIssueInquiry: false.into(),
            cTimeoutMultiplier: 0,
            hRadio: HANDLE::default(),
        };
        let mut info = BLUETOOTH_DEVICE_INFO {
            dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        let Ok(find) = BluetoothFindFirstDevice(&params, &mut info) else {
            return out;
        };
        loop {
            if info.fConnected.as_bool() {
                let end = info
                    .szName
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szName.len());
                let name = String::from_utf16_lossy(&info.szName[..end])
                    .trim()
                    .to_string();
                if !name.is_empty() && !out.contains(&name) {
                    out.push(name);
                }
            }
            info = BLUETOOTH_DEVICE_INFO {
                dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
                ..Default::default()
            };
            if BluetoothFindNextDevice(find, &mut info).is_err() {
                break;
            }
        }
        let _ = BluetoothFindDeviceClose(find);
    }
    out
}

/// Names of ACTIVE audio endpoints (render + capture), e.g.
/// "Headphones (WH-1000XM5)". A Bluetooth PnP node with a
/// battery value whose name appears here is connected and
/// in use, even if every Bluetooth selector missed it.
fn active_audio_names() -> Vec<String> {
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Media::Devices::MediaDevice;
    let mut out = Vec::new();
    for selector in [
        MediaDevice::GetAudioRenderSelector(),
        MediaDevice::GetAudioCaptureSelector(),
    ] {
        let Ok(selector) = selector else { continue };
        let list = DeviceInformation::FindAllAsyncAqsFilter(&selector)
            .map_err(|e| format!("{e}"))
            .and_then(|op| wait_async(&op, Duration::from_secs(3)));
        let list = match list {
            Ok(list) => list,
            Err(e) => {
                log_route_failure("audio endpoint enumeration", &e);
                continue;
            }
        };
        for dev in list {
            if let Ok(name) = dev.Name() {
                let name = name.to_string();
                if !name.is_empty() && !out.contains(&name) {
                    out.push(name);
                }
            }
        }
    }
    out
}

fn device_key(d: &RawDevice) -> String {
    if let Some(c) = &d.container {
        if !c.is_empty() && c != "{00000000-0000-0000-0000-000000000000}" {
            return format!("c:{}", c.to_lowercase());
        }
    }
    format!("n:{}", clean_device_name(&d.name).to_lowercase())
}

fn clean_device_name(name: &str) -> String {
    let mut n = name.trim().to_string();
    for suffix in [
        " Hands-Free AG",
        " Hands-Free",
        " Stereo",
        " AVRCP",
        " A2DP",
        " LE",
    ] {
        if let Some(stripped) = n.strip_suffix(suffix) {
            n = stripped.trim().to_string();
        }
    }
    n
}

fn setupapi_devices() -> Vec<RawDevice> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Devices::Properties::*;
    let mut out = Vec::new();
    unsafe {
        let Ok(set) =
            SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_ALLCLASSES)
        else {
            return out;
        };
        // DEVPKEY_Bluetooth_Battery: {104EA319-6EE2-4701-BD47-8DDBF425BBE5} pid 2
        let battery_key = DEVPROPKEY {
            fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
            pid: 2,
        };
        let mut index = 0u32;
        loop {
            let mut data = SP_DEVINFO_DATA {
                cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInfo(set, index, &mut data).is_err() {
                break;
            }
            index += 1;
            // Instance id decides if this node is Bluetooth-ish.
            let mut id_buf = [0u16; 512];
            let instance =
                if SetupDiGetDeviceInstanceIdW(set, &data, Some(&mut id_buf), None).is_ok() {
                    let end = id_buf.iter().position(|&c| c == 0).unwrap_or(id_buf.len());
                    String::from_utf16_lossy(&id_buf[..end])
                } else {
                    String::new()
                };
            let upper = instance.to_uppercase();
            let is_bt = upper.starts_with("BTHENUM\\")
                || upper.starts_with("BTHLE\\")
                || upper.starts_with("BTHLEDEVICE\\");
            let battery = devprop_byte(set, &data, &battery_key).filter(|b| *b <= 100);
            if !is_bt && battery.is_none() {
                continue;
            }
            let name = devprop_string(set, &data, &DEVPKEY_Device_FriendlyName)
                .or_else(|| devprop_string(set, &data, &DEVPKEY_Device_DeviceDesc))
                .unwrap_or_default();
            if name.is_empty() || is_generic_bt_node(&name) {
                continue;
            }
            let container =
                devprop_guid(set, &data, &DEVPKEY_Device_ContainerId).map(|g| format!("{g:?}"));
            out.push(RawDevice {
                name,
                kind: if upper.starts_with("BTHLE") {
                    "Bluetooth LE".into()
                } else {
                    "Bluetooth".into()
                },
                battery,
                container,
                ble_id: None,
            });
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

fn is_generic_bt_node(name: &str) -> bool {
    let n = name.to_lowercase();
    n.contains("bluetooth device (")
        || n.contains("bluetooth le generic")
        || n.contains("microsoft bluetooth")
        || n.contains("bluetooth radio")
        || n.contains("generic attribute")
        || n.contains("device information service")
        || n.ends_with(" enumerator")
}

unsafe fn devprop_bytes(
    set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    data: &windows::Win32::Devices::DeviceAndDriverInstallation::SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<Vec<u8>> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::SetupDiGetDevicePropertyW;
    use windows::Win32::Devices::Properties::DEVPROPTYPE;
    let mut ty = DEVPROPTYPE::default();
    let mut needed = 0u32;
    let _ = SetupDiGetDevicePropertyW(set, data, key, &mut ty, None, Some(&mut needed), 0);
    if needed == 0 || needed > 8192 {
        return None;
    }
    let mut buf = vec![0u8; needed as usize];
    SetupDiGetDevicePropertyW(
        set,
        data,
        key,
        &mut ty,
        Some(&mut buf),
        Some(&mut needed),
        0,
    )
    .ok()?;
    buf.truncate(needed as usize);
    Some(buf)
}

unsafe fn devprop_byte(
    set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    data: &windows::Win32::Devices::DeviceAndDriverInstallation::SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<u8> {
    devprop_bytes(set, data, key)?.first().copied()
}

unsafe fn devprop_string(
    set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    data: &windows::Win32::Devices::DeviceAndDriverInstallation::SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    let bytes = devprop_bytes(set, data, key)?;
    let wide: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let s = String::from_utf16_lossy(&wide);
    let s = s.trim_end_matches('\0').trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

unsafe fn devprop_guid(
    set: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    data: &windows::Win32::Devices::DeviceAndDriverInstallation::SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<GUID> {
    let bytes = devprop_bytes(set, data, key)?;
    if bytes.len() < 16 {
        return None;
    }
    Some(GUID::from_values(
        u32::from_le_bytes(bytes[0..4].try_into().ok()?),
        u16::from_le_bytes(bytes[4..6].try_into().ok()?),
        u16::from_le_bytes(bytes[6..8].try_into().ok()?),
        bytes[8..16].try_into().ok()?,
    ))
}

fn winrt_devices() -> Vec<RawDevice> {
    use windows::Devices::Bluetooth::*;
    use windows::Devices::Enumeration::*;
    use windows::Foundation::IPropertyValue;
    let mut out = Vec::new();
    // Connected selectors AND paired selectors: on the
    // user's PC the connected selectors alone returned
    // nothing for a connected headset (v9 empty list), so
    // paired devices are enumerated too and each one must
    // prove it is connected (IsConnected property, else
    // BluetoothDevice/BluetoothLEDevice ConnectionStatus).
    // Paired-but-disconnected devices fail that check.
    let selectors: Vec<(Result<HSTRING>, &str, bool, bool)> = vec![
        (
            BluetoothDevice::GetDeviceSelectorFromConnectionStatus(
                BluetoothConnectionStatus::Connected,
            ),
            "Bluetooth",
            false,
            true,
        ),
        (
            BluetoothDevice::GetDeviceSelectorFromPairingState(true),
            "Bluetooth",
            false,
            false,
        ),
        (
            BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(
                BluetoothConnectionStatus::Connected,
            ),
            "Bluetooth LE",
            true,
            true,
        ),
        (
            BluetoothLEDevice::GetDeviceSelectorFromPairingState(true),
            "Bluetooth LE",
            true,
            false,
        ),
    ];
    for (selector, kind, is_ble, from_connected_selector) in selectors {
        let Ok(selector) = selector else { continue };
        let props: windows_collections::IIterable<HSTRING> = vec![
            HSTRING::from("System.Devices.Aep.ContainerId"),
            HSTRING::from("System.Devices.Aep.IsConnected"),
            HSTRING::from("System.Devices.BatteryLife"),
            HSTRING::from("System.Devices.BatteryLifePercent"),
            HSTRING::from("{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2"),
        ]
        .into();
        let list =
            DeviceInformation::FindAllAsyncAqsFilterAndAdditionalProperties(&selector, &props)
                .map_err(|e| format!("{e}"))
                .and_then(|op| wait_async(&op, Duration::from_secs(4)));
        let list = match list {
            Ok(list) => list,
            Err(e) => {
                log_route_failure("Bluetooth device enumeration", &e);
                continue;
            }
        };
        for dev in list {
            let name = dev.Name().map(|s| s.to_string()).unwrap_or_default();
            if name.is_empty() || is_generic_bt_node(&name) {
                continue;
            }
            let id = dev.Id().ok().map(|s| s.to_string());
            let mut battery = None;
            let mut container = None;
            let mut is_connected_prop: Option<bool> = None;
            if let Ok(map) = dev.Properties() {
                if let Ok(value) = map.Lookup(&HSTRING::from("System.Devices.Aep.IsConnected")) {
                    if let Ok(pv) = value.cast::<IPropertyValue>() {
                        is_connected_prop = pv.GetBoolean().ok();
                    }
                }
                for key in [
                    "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2",
                    "System.Devices.BatteryLife",
                    "System.Devices.BatteryLifePercent",
                ] {
                    if battery.is_some() {
                        break;
                    }
                    if let Ok(value) = map.Lookup(&HSTRING::from(key)) {
                        if let Ok(pv) = value.cast::<IPropertyValue>() {
                            battery = pv.GetUInt8().ok().filter(|b| *b <= 100).or_else(|| {
                                pv.GetInt32()
                                    .ok()
                                    .filter(|v| (0..=100).contains(v))
                                    .map(|v| v as u8)
                            });
                        }
                    }
                }
                if let Ok(value) = map.Lookup(&HSTRING::from("System.Devices.Aep.ContainerId")) {
                    if let Ok(pv) = value.cast::<IPropertyValue>() {
                        if let Ok(g) = pv.GetGuid() {
                            container = Some(format!("{g:?}"));
                        }
                    }
                }
            }
            // Connected proof, strongest first.
            let connected = match is_connected_prop {
                Some(v) => v,
                None if from_connected_selector => true,
                None => match (&id, is_ble) {
                    (Some(id), false) => BluetoothDevice::FromIdAsync(&HSTRING::from(id))
                        .ok()
                        .and_then(|op| wait_async(&op, Duration::from_secs(3)).ok())
                        .map(|d| {
                            let connected = d
                                .ConnectionStatus()
                                .map(|st| st == BluetoothConnectionStatus::Connected)
                                .unwrap_or(false);
                            let _ = d.Close();
                            connected
                        })
                        .unwrap_or(false),
                    (Some(id), true) => BluetoothLEDevice::FromIdAsync(&HSTRING::from(id))
                        .ok()
                        .and_then(|op| wait_async(&op, Duration::from_secs(3)).ok())
                        .map(|d| {
                            let connected = d
                                .ConnectionStatus()
                                .map(|st| st == BluetoothConnectionStatus::Connected)
                                .unwrap_or(false);
                            let _ = d.Close();
                            connected
                        })
                        .unwrap_or(false),
                    _ => false,
                },
            };
            if !connected {
                continue;
            }
            // Skip duplicates from the paired selector when
            // the connected selector already found this one.
            let dup = out.iter().any(|e: &RawDevice| {
                clean_device_name(&e.name).eq_ignore_ascii_case(&clean_device_name(&name))
                    && e.kind == kind
            });
            if dup {
                continue;
            }
            out.push(RawDevice {
                name,
                kind: kind.to_string(),
                battery,
                container,
                ble_id: if is_ble { id } else { None },
            });
        }
    }
    out
}

/// Throttled health log for enumeration-route failures
/// (H9): a failing WinRT route is visible in the log
/// instead of silently yielding an empty list, without a
/// line (and file flush) on every sweep.
fn log_route_failure(what: &str, err: &str) {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    if let Ok(mut last) = LAST.lock() {
        if log_due(&mut last, Duration::from_secs(60)) {
            crate::log::warn(&format!("devices: {what} failed: {err}"));
        }
    }
}

// ---------- BLE GATT battery (audit H7) ----------
// One bounded worker thread for the whole process, a
// per-device result cache, and failure backoff. The old
// code spawned a thread per device per fetch with an
// unbounded wait inside: a hung device leaked a thread
// plus a BLE connection attempt on every poll, forever,
// and device/service objects were never closed.

enum GattOutcome {
    /// Read completed; None = no battery service / failed.
    Level(Option<u8>),
    /// Devices page disabled before the read started; not
    /// a failure, retry on the next enabled fetch.
    Skipped,
}

struct GattEntry {
    level: Option<u8>,
    failures: u32,
    next_attempt: Instant,
    in_flight_since: Option<Instant>,
    last_seen: Instant,
}

struct GattService {
    /// Bounded request queue (8). None once the worker is
    /// gone; GATT then stays off (cached levels still show)
    /// instead of respawning threads.
    requests: Option<SyncSender<String>>,
    results: Option<Receiver<(String, GattOutcome)>>,
    /// True once the worker died; never respawn (H7: no
    /// thread churn), cached levels still show.
    worker_dead: bool,
    cache: HashMap<String, GattEntry>,
    queue_log: Option<Instant>,
    failure_log: Option<Instant>,
}

impl GattService {
    fn new() -> Self {
        // Worker spawns lazily on the first due read, so a
        // disabled Devices page owns no thread at all.
        Self {
            requests: None,
            results: None,
            worker_dead: false,
            cache: HashMap::new(),
            queue_log: None,
            failure_log: None,
        }
    }

    fn ensure_worker(&mut self) {
        if self.requests.is_some() || self.worker_dead {
            return;
        }
        let (req_tx, req_rx) = std::sync::mpsc::sync_channel::<String>(8);
        let (res_tx, res_rx) = std::sync::mpsc::sync_channel::<(String, GattOutcome)>(32);
        std::thread::spawn(move || {
            crate::log::info("GATT battery worker starting");
            ro_init_mta();
            while let Ok(id) = req_rx.recv() {
                // Disabled page = no GATT work, even for
                // requests queued just before disabling.
                let outcome = if DEVICES_ENABLED.load(Ordering::Relaxed) {
                    GattOutcome::Level(gatt_battery_inner(&id))
                } else {
                    GattOutcome::Skipped
                };
                match res_tx.try_send((id, outcome)) {
                    Ok(()) | Err(TrySendError::Full(_)) => {}
                    Err(TrySendError::Disconnected(_)) => break,
                }
            }
            crate::log::warn("GATT battery worker exiting: request channel closed");
        });
        self.requests = Some(req_tx);
        self.results = Some(res_rx);
    }

    fn record(&mut self, id: String, outcome: GattOutcome, now: Instant) {
        let Some(entry) = self.cache.get_mut(&id) else {
            return;
        };
        entry.in_flight_since = None;
        match outcome {
            GattOutcome::Skipped => {
                entry.next_attempt = now;
            }
            GattOutcome::Level(Some(level)) => {
                entry.level = Some(level);
                entry.failures = 0;
                entry.next_attempt = now + Duration::from_secs(GATT_BATTERY_TTL_SECS);
            }
            GattOutcome::Level(None) => {
                entry.failures = entry.failures.saturating_add(1);
                let backoff = gatt_failure_backoff_secs(entry.failures);
                entry.next_attempt = now + Duration::from_secs(backoff);
                // No device id in the log (it embeds the
                // Bluetooth address).
                if log_due(&mut self.failure_log, Duration::from_secs(60)) {
                    crate::log::warn(&format!("GATT battery read failed; backing off {backoff}s"));
                }
            }
        }
    }

    fn drain_results(&mut self, now: Instant) {
        loop {
            let msg = match self.results.as_ref() {
                Some(rx) => rx.try_recv(),
                None => return,
            };
            match msg {
                Ok((id, outcome)) => self.record(id, outcome, now),
                Err(_) => return,
            }
        }
    }

    /// Fill missing BLE battery levels from cache, queue
    /// due reads on the single worker, then wait briefly
    /// (3 s total, not per device) so a first fetch can
    /// still show a level; anything slower lands in the
    /// cache for the next fetch instead of stalling.
    fn apply(&mut self, devices: &mut [RawDevice]) {
        let now = Instant::now();
        self.drain_results(now);
        // A request in flight far beyond every bounded
        // wait means its result was lost; clear it with
        // backoff instead of suppressing the device forever.
        for entry in self.cache.values_mut() {
            if entry
                .in_flight_since
                // Queue worst case: 8 queued + 1 running,
                // each read bounded at ~18s of waits.
                .is_some_and(|t| now.duration_since(t) > Duration::from_secs(240))
            {
                entry.in_flight_since = None;
                entry.failures = entry.failures.saturating_add(1);
                entry.next_attempt =
                    now + Duration::from_secs(gatt_failure_backoff_secs(entry.failures));
                crate::log::warn("GATT battery request lost; backing off");
            }
        }
        if devices
            .iter()
            .any(|d| d.battery.is_none() && d.ble_id.is_some())
        {
            self.ensure_worker();
        }
        let mut requested = false;
        for d in devices.iter_mut() {
            if d.battery.is_some() {
                continue;
            }
            let Some(id) = d.ble_id.clone() else {
                continue;
            };
            let entry = self.cache.entry(id.clone()).or_insert(GattEntry {
                level: None,
                failures: 0,
                next_attempt: now,
                in_flight_since: None,
                last_seen: now,
            });
            entry.last_seen = now;
            // Fresh cache, failure backoff, or already in
            // flight: show the last known level (if any)
            // and do not touch the device.
            if entry.in_flight_since.is_some() || now < entry.next_attempt {
                d.battery = entry.level;
                continue;
            }
            let Some(tx) = self.requests.as_ref() else {
                d.battery = entry.level;
                continue;
            };
            match tx.try_send(id) {
                Ok(()) => {
                    entry.in_flight_since = Some(now);
                    requested = true;
                    d.battery = entry.level;
                }
                Err(TrySendError::Full(_)) => {
                    entry.next_attempt = now + Duration::from_secs(15);
                    d.battery = entry.level;
                    if log_due(&mut self.queue_log, Duration::from_secs(60)) {
                        crate::log::warn("GATT battery queue full; deferring reads");
                    }
                }
                Err(TrySendError::Disconnected(_)) => {
                    crate::log::error("GATT battery worker gone; BLE battery reads disabled");
                    self.requests = None;
                    self.worker_dead = true;
                    d.battery = entry.level;
                }
            }
        }
        // Bound the cache: evict least-recently-seen idle
        // entries beyond 64 devices.
        while self.cache.len() > 64 {
            let victim = self
                .cache
                .iter()
                .filter(|(_, e)| e.in_flight_since.is_none())
                .min_by_key(|(_, e)| e.last_seen)
                .map(|(id, _)| id.clone());
            match victim {
                Some(id) => {
                    self.cache.remove(&id);
                }
                None => break,
            }
        }
        if !requested {
            return;
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let msg = match self.results.as_ref() {
                Some(rx) => rx.recv_timeout(remaining),
                None => break,
            };
            match msg {
                Ok((id, outcome)) => self.record(id, outcome, Instant::now()),
                Err(_) => break,
            }
            if !self.cache.values().any(|e| e.in_flight_since.is_some()) {
                break;
            }
        }
        for d in devices.iter_mut() {
            if d.battery.is_none() {
                if let Some(id) = &d.ble_id {
                    if let Some(entry) = self.cache.get(id) {
                        d.battery = entry.level;
                    }
                }
            }
        }
    }
}

/// BLE GATT Battery Service (0x180F) level (0x2A19).
/// Every wait is bounded via `wait_async` (H5-H7) and the
/// device/service objects are closed on every path.
fn gatt_battery_inner(device_id: &str) -> Option<u8> {
    use windows::Devices::Bluetooth::BluetoothLEDevice;
    let device = BluetoothLEDevice::FromIdAsync(&HSTRING::from(device_id))
        .ok()
        .and_then(|op| wait_async(&op, Duration::from_secs(5)).ok())?;
    let level = gatt_battery_level(&device);
    let _ = device.Close();
    level
}

fn gatt_battery_level(device: &windows::Devices::Bluetooth::BluetoothLEDevice) -> Option<u8> {
    use windows::Storage::Streams::DataReader;
    let service_uuid = GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
    let services = device
        .GetGattServicesForUuidAsync(service_uuid)
        .ok()
        .and_then(|op| wait_async(&op, Duration::from_secs(5)).ok())?
        .Services()
        .ok()?;
    let service = services.into_iter().next()?;
    let level = (|| {
        let char_uuid = GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);
        let chars = service
            .GetCharacteristicsForUuidAsync(char_uuid)
            .ok()
            .and_then(|op| wait_async(&op, Duration::from_secs(5)).ok())?
            .Characteristics()
            .ok()?;
        let characteristic = chars.into_iter().next()?;
        let result = characteristic
            .ReadValueAsync()
            .ok()
            .and_then(|op| wait_async(&op, Duration::from_secs(3)).ok())?;
        let buffer = result.Value().ok()?;
        let reader = DataReader::FromBuffer(&buffer).ok()?;
        reader.ReadByte().ok().filter(|level| *level <= 100)
    })();
    let _ = service.Close();
    level
}
