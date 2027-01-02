//! Windows backend for Settings Quick Controls
//! (`crate::quick_controls`). Owned by that module's
//! worker thread: COM objects live and die there, so the
//! UI thread never waits on WMI or a monitor's I2C bus.
//!
//! Volume: Core Audio default render endpoint
//! (`IAudioEndpointVolume`), the same endpoint the system
//! peek poller reads in `system.rs`, here with setters.
//!
//! Brightness, in order:
//! 1. WMI `WmiMonitorBrightness` /
//!    `WmiMonitorBrightnessMethods` (ROOT\WMI) — internal
//!    laptop panels, the display the Windows slider drives.
//! 2. DDC/CI via Dxva2 (`Get/SetMonitorBrightness`) —
//!    external monitors, same path the brightness peek
//!    reads. First monitor that answers wins.
//!
//! Neither answering (VM, CI runner, display without
//! brightness control) is `None`, rendered as a disabled
//! slider with a note. Nothing here polls: reads happen
//! on Settings open and once after a change settles.

use crate::quick_controls::{
    clamp_percent, ddc_percent, ddc_raw, percent_to_scalar, percent_to_wmi, scalar_to_percent,
    wmi_percent,
};
use windows::core::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::*;
use windows::Win32::System::Wmi::*;

// Rpc.h values the windows crate does not export under
// these names; CoSetProxyBlanket wants them as raw u32s.
const RPC_C_AUTHN_WINNT: u32 = 10;
const RPC_C_AUTHZ_NONE: u32 = 0;

enum BrightnessKind {
    Unknown,
    /// WMI methods instance path (`__PATH`) to ExecMethod on.
    Wmi(String),
    Ddc,
    Unsupported,
}

pub struct QuickBackend {
    endpoint: Option<IAudioEndpointVolume>,
    wmi: Option<IWbemServices>,
    brightness_kind: BrightnessKind,
}

impl QuickBackend {
    pub fn new() -> Self {
        unsafe {
            // This worker thread is the COM apartment for
            // every object below. CoInitializeSecurity is
            // process-wide and only the first call counts;
            // if another part of Brim (or a too-late call)
            // already settled it, the per-proxy blanket in
            // `wmi_services` still applies.
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            static SECURITY: std::sync::Once = std::sync::Once::new();
            SECURITY.call_once(|| {
                let _ = CoInitializeSecurity(
                    None,
                    -1,
                    None,
                    None,
                    RPC_C_AUTHN_LEVEL_DEFAULT,
                    RPC_C_IMP_LEVEL_IMPERSONATE,
                    None,
                    EOAC_NONE,
                    None,
                );
            });
        }
        Self {
            endpoint: None,
            wmi: None,
            brightness_kind: BrightnessKind::Unknown,
        }
    }

    // ---- Volume (Core Audio) ----

    fn activate_endpoint(&mut self) -> Option<&IAudioEndpointVolume> {
        use windows::Win32::Media::Audio::*;
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let device = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .ok()?;
            self.endpoint = device
                .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                .ok();
        }
        self.endpoint.as_ref()
    }

    /// Fresh activation on every read: the default output
    /// device may have changed since Settings last opened
    /// (headphones plugged in, etc.).
    pub fn read_volume(&mut self) -> Option<(f32, bool)> {
        let endpoint = self.activate_endpoint()?.clone();
        unsafe {
            let level = endpoint.GetMasterVolumeLevelScalar().ok()?;
            let muted = endpoint.GetMute().ok()?.as_bool();
            Some((scalar_to_percent(level), muted))
        }
    }

    pub fn set_volume(&mut self, percent: f32) -> bool {
        let percent = clamp_percent(percent);
        // Cached endpoint first (drag steps stay cheap);
        // one re-activation retry if it went stale.
        for attempt in 0..2 {
            let endpoint = if attempt == 0 {
                match self.endpoint.clone() {
                    Some(endpoint) => Some(endpoint),
                    None => self.activate_endpoint().cloned(),
                }
            } else {
                self.activate_endpoint().cloned()
            };
            let Some(endpoint) = endpoint else {
                return false;
            };
            let applied = unsafe {
                endpoint
                    .SetMasterVolumeLevelScalar(percent_to_scalar(percent), std::ptr::null())
                    .is_ok()
                    // Dragging/scrolling above 0 means the
                    // user wants sound: clear mute, which
                    // SetMasterVolumeLevelScalar alone does
                    // not do.
                    && (percent <= 0.0
                        || endpoint.SetMute(false, std::ptr::null()).is_ok())
            };
            if applied {
                return true;
            }
            self.endpoint = None;
        }
        false
    }

    // ---- Brightness (WMI, then DDC/CI) ----

    /// Rediscover on every read (Settings open / confirm):
    /// displays come and go between opens, and the kind
    /// cached here is what the following sets use.
    pub fn read_brightness(&mut self) -> Option<f32> {
        if let Some((percent, path)) = self.wmi_read() {
            self.brightness_kind = BrightnessKind::Wmi(path);
            return Some(percent);
        }
        if let Some(percent) = ddc_read() {
            self.brightness_kind = BrightnessKind::Ddc;
            return Some(percent);
        }
        self.brightness_kind = BrightnessKind::Unsupported;
        None
    }

    pub fn set_brightness(&mut self, percent: f32) -> bool {
        let percent = clamp_percent(percent);
        match &self.brightness_kind {
            BrightnessKind::Wmi(path) => {
                let path = path.clone();
                if self.wmi_set(&path, percent) {
                    return true;
                }
                // Panel/driver stopped answering WMI: an
                // external monitor may still take DDC/CI.
                if ddc_set(percent) {
                    self.brightness_kind = BrightnessKind::Ddc;
                    return true;
                }
                false
            }
            BrightnessKind::Ddc => {
                if ddc_set(percent) {
                    return true;
                }
                // Monitor swapped: rediscover once.
                match self.read_brightness() {
                    Some(_) => self.set_brightness_retry(percent),
                    None => false,
                }
            }
            BrightnessKind::Unknown | BrightnessKind::Unsupported => {
                // Set without a prior successful read (should
                // not happen through the UI, which disables
                // unsupported sliders): discover, then apply.
                match self.read_brightness() {
                    Some(_) => self.set_brightness_retry(percent),
                    None => false,
                }
            }
        }
    }

    fn set_brightness_retry(&mut self, percent: f32) -> bool {
        match &self.brightness_kind {
            BrightnessKind::Wmi(path) => {
                let path = path.clone();
                self.wmi_set(&path, percent)
            }
            BrightnessKind::Ddc => ddc_set(percent),
            _ => false,
        }
    }

    fn wmi_services(&mut self) -> Option<IWbemServices> {
        if let Some(services) = &self.wmi {
            return Some(services.clone());
        }
        unsafe {
            let locator: IWbemLocator =
                CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
            let services = locator
                .ConnectServer(
                    &BSTR::from("ROOT\\WMI"),
                    &BSTR::default(),
                    &BSTR::default(),
                    &BSTR::default(),
                    0,
                    &BSTR::default(),
                    None,
                )
                .ok()?;
            // WMI requires impersonation on the proxy;
            // without the blanket, queries fail with
            // access-denied on many machines.
            let _ = CoSetProxyBlanket(
                &services,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                PCWSTR::null(),
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );
            self.wmi = Some(services.clone());
            Some(services)
        }
    }

    fn wmi_query(&mut self, wql: &str) -> Vec<IWbemClassObject> {
        let Some(services) = self.wmi_services() else {
            return Vec::new();
        };
        let mut objects = Vec::new();
        unsafe {
            let Ok(enumerator) = services.ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from(wql),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            ) else {
                // Stale connection (WMI service restarted):
                // drop it so the next read reconnects.
                self.wmi = None;
                return Vec::new();
            };
            loop {
                let mut batch: [Option<IWbemClassObject>; 1] = [None];
                let mut returned = 0u32;
                // Bounded wait: a wedged WMI provider must
                // not pin this worker (and the slider in its
                // loading state) forever.
                let hr = enumerator.Next(5000, &mut batch, &mut returned);
                if returned == 0 || hr.is_err() {
                    break;
                }
                if let Some(object) = batch.into_iter().next().flatten() {
                    objects.push(object);
                }
                if objects.len() >= 16 {
                    break;
                }
            }
        }
        objects
    }

    /// Current WMI brightness plus the matching methods
    /// instance path. Instances are paired by InstanceName
    /// (multi-display laptops expose one pair per panel);
    /// the Active panel wins.
    fn wmi_read(&mut self) -> Option<(f32, String)> {
        let panels = self.wmi_query("SELECT * FROM WmiMonitorBrightness");
        if panels.is_empty() {
            return None;
        }
        let mut chosen: Option<(f32, String)> = None;
        for panel in &panels {
            let Some(level) = variant_u32(panel, "CurrentBrightness") else {
                continue;
            };
            let instance = variant_string(panel, "InstanceName").unwrap_or_default();
            let active = variant_bool(panel, "Active").unwrap_or(false);
            let candidate = (wmi_percent(level.min(255) as u8), instance);
            if active {
                chosen = Some(candidate);
                break;
            }
            if chosen.is_none() {
                chosen = Some(candidate);
            }
        }
        let (percent, instance) = chosen?;
        // The setter lives on the sibling methods class;
        // without its instance this panel is read-only for
        // us, so report unsupported and let DDC/CI try.
        let methods = self.wmi_query("SELECT * FROM WmiMonitorBrightnessMethods");
        for method in &methods {
            if variant_string(method, "InstanceName").as_deref() == Some(instance.as_str()) {
                if let Some(path) = variant_string(method, "__PATH") {
                    return Some((percent, path));
                }
            }
        }
        None
    }

    fn wmi_set(&mut self, instance_path: &str, percent: f32) -> bool {
        let Some(services) = self.wmi_services() else {
            return false;
        };
        unsafe {
            // In-params signature from the class definition,
            // spawned into a concrete parameter object.
            let mut class: Option<IWbemClassObject> = None;
            if services
                .GetObject(
                    &BSTR::from("WmiMonitorBrightnessMethods"),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None,
                    Some(&mut class),
                    None,
                )
                .is_err()
            {
                self.wmi = None;
                return false;
            }
            let Some(class) = class else {
                return false;
            };
            let mut in_signature: Option<IWbemClassObject> = None;
            if class
                .GetMethod(
                    w!("WmiSetBrightness"),
                    0,
                    &mut in_signature,
                    std::ptr::null_mut(),
                )
                .is_err()
            {
                return false;
            }
            let Some(in_signature) = in_signature else {
                return false;
            };
            let Ok(params) = in_signature.SpawnInstance(0) else {
                return false;
            };
            // Timeout: seconds the driver may take; 0 is
            // what Windows' own slider passes. Brightness
            // is a uint8 percent.
            if !variant_put_i32(&params, "Timeout", 0)
                || !variant_put_u8(&params, "Brightness", percent_to_wmi(percent))
            {
                return false;
            }
            let mut out_params: Option<IWbemClassObject> = None;
            services
                .ExecMethod(
                    &BSTR::from(instance_path),
                    &BSTR::from("WmiSetBrightness"),
                    WBEM_GENERIC_FLAG_TYPE(0),
                    None,
                    &params,
                    Some(&mut out_params),
                    None,
                )
                .is_ok()
        }
    }
}

// ---- VARIANT helpers ----

fn variant_get(object: &IWbemClassObject, name: &str) -> Option<VARIANT> {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut value = VARIANT::default();
    unsafe {
        object
            .Get(PCWSTR(wide.as_ptr()), 0, &mut value, None, None)
            .ok()?;
    }
    Some(value)
}

fn variant_u32(object: &IWbemClassObject, name: &str) -> Option<u32> {
    let mut value = variant_get(object, name)?;
    let out = unsafe {
        let inner = &value.Anonymous.Anonymous;
        match inner.vt {
            VT_UI1 => Some(inner.Anonymous.bVal as u32),
            VT_UI2 => Some(inner.Anonymous.uiVal as u32),
            VT_UI4 => Some(inner.Anonymous.ulVal),
            VT_I2 => u32::try_from(inner.Anonymous.iVal).ok(),
            VT_I4 => u32::try_from(inner.Anonymous.lVal).ok(),
            _ => None,
        }
    };
    unsafe {
        let _ = VariantClear(&mut value);
    }
    out
}

fn variant_bool(object: &IWbemClassObject, name: &str) -> Option<bool> {
    let mut value = variant_get(object, name)?;
    let out = unsafe {
        let inner = &value.Anonymous.Anonymous;
        (inner.vt == VT_BOOL).then(|| inner.Anonymous.boolVal.as_bool())
    };
    unsafe {
        let _ = VariantClear(&mut value);
    }
    out
}

fn variant_string(object: &IWbemClassObject, name: &str) -> Option<String> {
    let mut value = variant_get(object, name)?;
    let out = unsafe {
        let inner = &value.Anonymous.Anonymous;
        (inner.vt == VT_BSTR).then(|| inner.Anonymous.bstrVal.to_string())
    };
    unsafe {
        let _ = VariantClear(&mut value);
    }
    out
}

fn variant_put_i32(object: &IWbemClassObject, name: &str, raw: i32) -> bool {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut value = VARIANT::default();
    unsafe {
        (*value.Anonymous.Anonymous).vt = VT_I4;
        (*value.Anonymous.Anonymous).Anonymous.lVal = raw;
        object.Put(PCWSTR(wide.as_ptr()), 0, &value, 0).is_ok()
    }
}

fn variant_put_u8(object: &IWbemClassObject, name: &str, raw: u8) -> bool {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut value = VARIANT::default();
    unsafe {
        (*value.Anonymous.Anonymous).vt = VT_UI1;
        (*value.Anonymous.Anonymous).Anonymous.bVal = raw;
        object.Put(PCWSTR(wide.as_ptr()), 0, &value, 0).is_ok()
    }
}

// ---- DDC/CI (Dxva2) ----

/// First physical monitor whose brightness answers, as
/// (min, current, max). Enumeration is fresh per call:
/// physical-monitor handles do not survive display
/// reconfiguration, and this runs on open/confirm/set,
/// never in a poll loop.
fn ddc_first() -> Option<(u32, u32, u32)> {
    use windows::Win32::Devices::Display::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;

    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let out = &mut *(data.0 as *mut Option<(u32, u32, u32)>);
        if out.is_some() {
            return BOOL(0);
        }
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return BOOL(1);
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_ok() {
            for monitor in &monitors {
                let (mut min, mut current, mut max) = (0u32, 0u32, 0u32);
                if GetMonitorBrightness(monitor.hPhysicalMonitor, &mut min, &mut current, &mut max)
                    != 0
                    && ddc_percent(min, current, max).is_some()
                {
                    *out = Some((min, current, max));
                    break;
                }
            }
            let _ = DestroyPhysicalMonitors(&monitors);
        }
        BOOL(1)
    }

    let mut result: Option<(u32, u32, u32)> = None;
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_proc),
            LPARAM(&mut result as *mut _ as isize),
        );
    }
    result
}

fn ddc_read() -> Option<f32> {
    let (min, current, max) = ddc_first()?;
    ddc_percent(min, current, max)
}

fn ddc_set(percent: f32) -> bool {
    use windows::Win32::Devices::Display::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;

    // Set on the same first-answering monitor ddc_read
    // reports, mapping percent through its own min/max.
    struct Job {
        percent: f32,
        done: bool,
    }
    unsafe extern "system" fn enum_proc(
        hmon: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        let job = &mut *(data.0 as *mut Job);
        if job.done {
            return BOOL(0);
        }
        let mut count = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_err() || count == 0 {
            return BOOL(1);
        }
        let mut monitors = vec![PHYSICAL_MONITOR::default(); count as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut monitors).is_ok() {
            for monitor in &monitors {
                let (mut min, mut current, mut max) = (0u32, 0u32, 0u32);
                if GetMonitorBrightness(monitor.hPhysicalMonitor, &mut min, &mut current, &mut max)
                    != 0
                    && ddc_percent(min, current, max).is_some()
                {
                    job.done = SetMonitorBrightness(
                        monitor.hPhysicalMonitor,
                        ddc_raw(min, max, job.percent),
                    ) != 0;
                    break;
                }
            }
            let _ = DestroyPhysicalMonitors(&monitors);
        }
        BOOL(1)
    }

    let mut job = Job {
        percent: clamp_percent(percent),
        done: false,
    };
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_proc),
            LPARAM(&mut job as *mut _ as isize),
        );
    }
    job.done
}
