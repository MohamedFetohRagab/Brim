//! Shared Windows helpers (apartment init, async wait with timeout, clock formatting).
#![allow(unused_imports)]
#[cfg(windows)]
use crate::state::*;
use std::sync::mpsc::{Receiver, Sender, SyncSender, TrySendError};
#[cfg(windows)]
use std::time::Duration;
#[cfg(windows)]
use windows::core::*;
#[cfg(windows)]
use windows::Win32::Foundation::*;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::*;

/// Bounded(1) snapshot channel send (audit: snapshot queues
/// must not grow while the UI is busy/idle). Full means the
/// consumer has not taken the previous snapshot yet: drop the
/// new one, the next poll/frame re-sends fresher state, so
/// the queue never holds more than one snapshot. Returns
/// false only when the consumer is gone (worker should exit).
pub(super) fn send_latest<T>(tx: &SyncSender<T>, value: T) -> bool {
    !matches!(send_latest_outcome(tx, value), SendOutcome::Disconnected)
}

/// Outcome of a latest-wins send, for producers that must
/// know whether this exact snapshot reached the channel
/// (e.g. media album art is sent only on revision change,
/// so a dropped snapshot must be retried, not forgotten).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum SendOutcome {
    Delivered,
    /// Channel full: snapshot dropped, consumer still has
    /// the previous one. Producer stays alive.
    Dropped,
    Disconnected,
}

pub(super) fn send_latest_outcome<T>(tx: &SyncSender<T>, value: T) -> SendOutcome {
    match tx.try_send(value) {
        Ok(()) => SendOutcome::Delivered,
        Err(TrySendError::Full(_)) => SendOutcome::Dropped,
        Err(TrySendError::Disconnected(_)) => SendOutcome::Disconnected,
    }
}

/// Worker-health log throttle (audit H9): returns true at
/// most once per `interval`, so a persistently failing
/// Windows call is visible in the log without flooding it
/// (and flushing the file) on every poll.
pub(super) fn log_due(last: &mut Option<std::time::Instant>, interval: Duration) -> bool {
    let now = std::time::Instant::now();
    if last.is_some_and(|t| now.duration_since(t) < interval) {
        return false;
    }
    *last = Some(now);
    true
}

pub(super) fn format_hm(hour: u16, minute: u16, twelve: bool) -> String {
    if twelve {
        let h12 = match hour % 12 {
            0 => 12,
            h => h,
        };
        format!("{h12}:{minute:02}")
    } else {
        format!("{hour:02}:{minute:02}")
    }
}

pub(super) fn windows_uses_12h() -> bool {
    if let Some(fmt) = read_international_string("sTimeFormat") {
        if fmt.contains('h') || fmt.contains("tt") {
            return true;
        }
        if fmt.contains('H') {
            return false;
        }
    }
    use windows::Win32::Globalization::GetLocaleInfoEx;
    let mut buf = [0u16; 64];
    let n = unsafe { GetLocaleInfoEx(windows::core::PCWSTR::null(), 0x1003, Some(&mut buf)) };
    if n > 1 {
        let fmt = String::from_utf16_lossy(&buf[..(n - 1) as usize]);
        return fmt.contains('h') || fmt.contains("tt");
    }
    true
}

pub(super) fn read_international_string(name: &str) -> Option<String> {
    use windows::Win32::System::Registry::*;
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\International"),
            None,
            KEY_READ,
            &mut key,
        )
        .is_err()
        {
            return None;
        }
        let wname: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let mut buf = [0u16; 128];
        let mut len = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            key,
            PCWSTR(wname.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut len),
        )
        .is_ok();
        let _ = RegCloseKey(key);
        if !ok {
            return None;
        }
        let chars = (len as usize / 2).min(buf.len());
        let s = String::from_utf16_lossy(&buf[..chars]);
        Some(s.trim_end_matches('\0').to_string())
    }
}

/// Devices got this in v10 after silent empty results; media
/// and notifications never did — prime suspect for the v13
/// notifications death (listener creation / RequestAccessAsync
/// failing or hanging with no apartment, thread exiting or
/// blocking before the first poll: no list, no bell, no peek).
pub(super) fn ro_init_mta() {
    unsafe {
        let _ = windows::Win32::System::WinRT::RoInitialize(
            windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
        );
    }
}

pub(super) fn pump_messages() {
    unsafe {
        let mut msg = MSG::default();
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Wait for a WinRT async op with a hard timeout (v15: the
/// old unbounded blocking wait is a prime hang suspect;
/// audit H5-H7: every WinRT wait in media/devices goes
/// through here, none blocks unbounded). Returns
/// Err(message) on timeout/failure instead of blocking.
pub(super) fn wait_async<T>(
    op: &windows_future::IAsyncOperation<T>,
    timeout: Duration,
) -> std::result::Result<T, String>
where
    T: windows::core::RuntimeType,
{
    use windows_future::AsyncStatus;
    let start = std::time::Instant::now();
    loop {
        match op.Status() {
            Ok(AsyncStatus::Completed) => {
                return op.GetResults().map_err(|e| format!("{e}"));
            }
            Ok(AsyncStatus::Error) => {
                // GetResults on a failed op yields the real
                // HRESULT; surface it for the health log.
                return Err(match op.GetResults() {
                    Err(e) => format!("{e}"),
                    Ok(_) => "Windows returned an error".into(),
                });
            }
            Ok(AsyncStatus::Canceled) => return Err("Request canceled".into()),
            _ => {
                if start.elapsed() >= timeout {
                    let _ = op.Cancel();
                    return Err(format!(
                        "Timed out after {}ms waiting for Windows",
                        timeout.as_millis()
                    ));
                }
                pump_messages();
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

/// Wait for a WinRT async action (no result) with timeout.
pub(super) fn wait_action(
    op: &windows_future::IAsyncAction,
    timeout: Duration,
) -> std::result::Result<(), String> {
    use windows_future::AsyncStatus;
    let start = std::time::Instant::now();
    loop {
        match op.Status() {
            Ok(AsyncStatus::Completed) => {
                return op.GetResults().map_err(|e| format!("{e}"));
            }
            Ok(AsyncStatus::Error) => {
                return Err(match op.GetResults() {
                    Err(e) => format!("{e}"),
                    Ok(_) => "Windows returned an error".into(),
                });
            }
            Ok(AsyncStatus::Canceled) => return Err("Request canceled".into()),
            _ => {
                if start.elapsed() >= timeout {
                    let _ = op.Cancel();
                    return Err(format!(
                        "Timed out after {}ms waiting for Windows",
                        timeout.as_millis()
                    ));
                }
                pump_messages();
                std::thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

pub(super) fn read_thumbnail(
    reference: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> Option<Vec<u8>> {
    use windows::Storage::Streams::DataReader;
    // v15 review: these waits were unbounded — a logo
    // stream that never completes would hang the whole
    // notifications thread (no list, no peek, no bell).
    // Hard timeouts, same as every other async wait.
    let stream = wait_async(&reference.OpenReadAsync().ok()?, Duration::from_secs(2)).ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 4_000_000 {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    // v20: LoadAsync may return fewer bytes than requested;
    // keep loading until the whole stream is buffered (or a
    // load makes no progress), then read exactly what is
    // buffered. Reading `size` bytes unconditionally either
    // failed or, worse, could surface a truncated image.
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    loop {
        let buffered = reader.UnconsumedBufferLength().unwrap_or(0);
        if buffered >= size || std::time::Instant::now() >= deadline {
            break;
        }
        let loaded = wait_async(
            &reader.LoadAsync(size - buffered).ok()?,
            Duration::from_millis(700),
        )
        .ok()?;
        if loaded == 0 {
            break;
        }
    }
    let buffered = reader.UnconsumedBufferLength().ok()?;
    if buffered == 0 {
        return None;
    }
    let mut buf = vec![0u8; buffered.min(size) as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}
