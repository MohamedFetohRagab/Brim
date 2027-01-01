//! Capsule platform layer (Windows): visible-window capture,
//! monitor enumeration, app/file launch, layout restore and
//! the asynchronous restore engine. Non-Windows stubs keep
//! Linux `cargo check` working; the feature is Windows-only
//! in practice and the UI says so when capture is empty.

use crate::capsule::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct CaptureResult {
    pub apps: Vec<AppEntry>,
    pub browser_sessions: Vec<BrowserSession>,
    /// Chrome present but tabs unavailable (partial).
    pub chrome_partial: bool,
}

#[derive(Clone, Debug)]
pub enum RestoreEvent {
    Step(usize, StepState, String),
    Done(RestoreReport),
}

/// Capture the current desktop. `chrome_cdp_enabled` is the
/// user's explicit consent from Settings/Capsule UI; without
/// it we never read DevToolsActivePort or talk CDP.
pub fn capture_desktop(chrome_cdp_enabled: bool) -> CaptureResult {
    let windows = imp::visible_windows();
    let mut apps = group_windows(windows);
    let mut sessions = Vec::new();
    let mut chrome_partial = false;
    // Browser apps: try CDP (consented) to attach tabs; the
    // OS windows stay as geometry. Without CDP the browser
    // remains a normal app entry marked partial.
    let browser_idx: Vec<usize> = apps
        .iter()
        .enumerate()
        .filter(|(_, a)| a.is_browser())
        .map(|(i, _)| i)
        .collect();
    if !browser_idx.is_empty() {
        let endpoint = if chrome_cdp_enabled {
            chrome::detect_endpoint()
        } else {
            None
        };
        match endpoint {
            Some(ep) => {
                // Attach to the first browser app (CDP is per
                // browser profile; multi-browser tab capture
                // would need per-browser endpoints).
                let i = browser_idx[0];
                if let Some(mut session) = chrome::capture_session(&ep, &apps[i].exe_path.clone()) {
                    // Associate OS window geometry by order.
                    let os_windows = apps[i].windows.clone();
                    for (bw, ow) in session.windows.iter_mut().zip(os_windows.iter()) {
                        bw.window = Some(ow.clone());
                    }
                    if session.windows.len() < os_windows.len() {
                        for ow in &os_windows[session.windows.len()..] {
                            session.windows.push(BrowserWindow {
                                tabs: Vec::new(),
                                window: Some(ow.clone()),
                            });
                        }
                    }
                    sessions.push(session);
                    apps.remove(i);
                } else {
                    chrome_partial = true;
                }
            }
            None => chrome_partial = true,
        }
    }
    CaptureResult {
        apps,
        browser_sessions: sessions,
        chrome_partial,
    }
}

/// Start restore on a background thread; progress + final
/// report arrive on `tx`. Cancel via the returned flag —
/// cancellation stops between items, never mid-launch, and
/// never force-closes anything.
pub fn spawn_restore(
    capsule: Capsule,
    mode: RestoreMode,
    selected_apps: Vec<String>,
    chrome_cdp_enabled: bool,
    tx: SyncSender<RestoreEvent>,
) -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    std::thread::spawn(move || {
        let report = imp::restore(
            &capsule,
            mode,
            &selected_apps,
            chrome_cdp_enabled,
            &tx,
            &flag,
        );
        let _ = tx.send(RestoreEvent::Done(report));
    });
    cancel
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    pub fn visible_windows() -> Vec<(String, String, WindowEntry)> {
        Vec::new()
    }
    pub fn restore(
        _c: &Capsule,
        _m: RestoreMode,
        _s: &[String],
        _cdp: bool,
        _tx: &SyncSender<RestoreEvent>,
        _cancel: &AtomicBool,
    ) -> RestoreReport {
        RestoreReport {
            entries: vec![ReportEntry::new(
                ReportStatus::Warning,
                "Capsule",
                Some("restore needs Windows".into()),
            )],
            warning_count: 1,
            ..Default::default()
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::*;

    const SHELL_HOSTS: &[&str] = &[
        "searchhost.exe",
        "startmenuexperiencehost.exe",
        "shellexperiencehost.exe",
        "textinputhost.exe",
        "lockapp.exe",
        "applicationframehost.exe",
        "systemsettings.exe",
        "runtimebroker.exe",
        "dwm.exe",
        "ctfmon.exe",
        "conhost.exe",
        "brim.exe",
    ];

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn window_title(hwnd: HWND) -> String {
        unsafe {
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 || len > 4096 {
                return String::new();
            }
            let mut buf = vec![0u16; len as usize + 1];
            let n = GetWindowTextW(hwnd, &mut buf);
            if n <= 0 {
                return String::new();
            }
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }

    fn window_class(hwnd: HWND) -> String {
        unsafe {
            let mut buf = [0u16; 128];
            let n = GetClassNameW(hwnd, &mut buf);
            if n <= 0 {
                return String::new();
            }
            String::from_utf16_lossy(&buf[..n as usize])
        }
    }

    fn process_exe(pid: u32) -> Option<String> {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = vec![0u16; 1024];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
            .is_ok();
            let _ = CloseHandle(handle);
            if ok && size > 0 {
                Some(String::from_utf16_lossy(&buf[..size as usize]))
            } else {
                None
            }
        }
    }

    pub fn monitors() -> Vec<MonitorInfo> {
        let mut out: Vec<MonitorInfo> = Vec::new();
        unsafe extern "system" fn cb(
            hmon: HMONITOR,
            _hdc: HDC,
            _rect: *mut RECT,
            data: LPARAM,
        ) -> BOOL {
            let out = &mut *(data.0 as *mut Vec<MonitorInfo>);
            let mut info = MONITORINFOEXW {
                monitorInfo: MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
                    ..Default::default()
                },
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut info.monitorInfo).as_bool() {
                let device = String::from_utf16_lossy(
                    &info.szDevice[..info
                        .szDevice
                        .iter()
                        .position(|c| *c == 0)
                        .unwrap_or(info.szDevice.len())],
                );
                let r = info.monitorInfo.rcMonitor;
                let w = info.monitorInfo.rcWork;
                out.push(MonitorInfo {
                    device,
                    rect: [r.left, r.top, r.right, r.bottom],
                    work_rect: [w.left, w.top, w.right, w.bottom],
                    dpi_scale: 1.0,
                });
            }
            TRUE
        }
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&mut out as *mut _ as isize));
        }
        // Primary first (origin 0,0) so clamp fallback is sane.
        out.sort_by_key(|m| (m.rect[0] != 0 || m.rect[1] != 0) as u8);
        out
    }

    fn monitor_for(hwnd: HWND, monitors: &[MonitorInfo]) -> MonitorInfo {
        unsafe {
            let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFOEXW {
                monitorInfo: MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
                    ..Default::default()
                },
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut info.monitorInfo).as_bool() {
                let device = String::from_utf16_lossy(
                    &info.szDevice[..info
                        .szDevice
                        .iter()
                        .position(|c| *c == 0)
                        .unwrap_or(info.szDevice.len())],
                );
                if let Some(m) = monitors.iter().find(|m| m.device == device) {
                    let mut m = m.clone();
                    m.dpi_scale = dpi_for(hwnd);
                    return m;
                }
            }
        }
        monitors.first().cloned().unwrap_or_default()
    }

    fn dpi_for(hwnd: HWND) -> f32 {
        // GetDpiForWindow needs Win32_UI_HiDpi; declared here
        // directly to avoid a feature dependency shuffle.
        #[link(name = "user32")]
        extern "system" {
            fn GetDpiForWindow(hwnd: HWND) -> u32;
        }
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }

    struct Found {
        hwnd: HWND,
        pid: u32,
    }

    pub fn visible_windows() -> Vec<(String, String, WindowEntry)> {
        let mut found: Vec<Found> = Vec::new();
        unsafe extern "system" fn cb(hwnd: HWND, data: LPARAM) -> BOOL {
            let out = &mut *(data.0 as *mut Vec<Found>);
            if out.len() >= 256 {
                return FALSE;
            }
            unsafe {
                if !IsWindowVisible(hwnd).as_bool() {
                    return TRUE;
                }
                // Skip tool windows and owned popups; keep
                // real top-level app windows (incl. minimized).
                let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                if ex & WS_EX_TOOLWINDOW.0 != 0 {
                    return TRUE;
                }
                if GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
                    return TRUE;
                }
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, Some(&mut pid));
                if pid == 0 || pid == std::process::id() {
                    return TRUE;
                }
                out.push(Found { hwnd, pid });
            }
            TRUE
        }
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut _ as isize));
        }
        let mons = monitors();
        let mut out = Vec::new();
        for f in found {
            let title = window_title(f.hwnd);
            if title.trim().is_empty() {
                continue;
            }
            let class = window_class(f.hwnd);
            if matches!(
                class.as_str(),
                "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Progman"
                    | "WorkerW"
                    | "NotifyIconOverflowWindow"
                    | "Windows.UI.Core.CoreWindow"
            ) {
                continue;
            }
            let Some(exe) = process_exe(f.pid) else {
                continue;
            };
            let file = std::path::Path::new(&exe)
                .file_name()
                .map(|s| s.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if SHELL_HOSTS.contains(&file.as_str()) {
                continue;
            }
            let (rect, state) = unsafe {
                let mut placement = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                let mut r = RECT::default();
                let _ = GetWindowRect(f.hwnd, &mut r);
                let state = if GetWindowPlacement(f.hwnd, &mut placement).is_ok() {
                    match placement.showCmd {
                        x if x == SW_SHOWMAXIMIZED.0 as u32 => WindowState::Maximized,
                        x if x == SW_SHOWMINIMIZED.0 as u32 => WindowState::Minimized,
                        _ => WindowState::Normal,
                    }
                } else {
                    WindowState::Normal
                };
                let normal = placement.rcNormalPosition;
                // Prefer the normal rect (where it returns on
                // un-maximize); fall back to the live rect.
                let rect = if normal.right > normal.left && normal.bottom > normal.top {
                    [normal.left, normal.top, normal.right, normal.bottom]
                } else {
                    [r.left, r.top, r.right, r.bottom]
                };
                (rect, state)
            };
            if rect[2] - rect[0] < 80 || rect[3] - rect[1] < 40 {
                continue;
            }
            let app_name = std::path::Path::new(&exe)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| file.clone());
            out.push((
                exe,
                app_name,
                WindowEntry {
                    title,
                    rect,
                    state,
                    monitor: monitor_for(f.hwnd, &mons),
                    hwnd: f.hwnd.0 as isize,
                    pid: f.pid,
                },
            ));
        }
        out
    }

    fn shell_open(path: &str, args: Option<&str>) -> std::result::Result<(), std::io::Error> {
        let file = wide(path);
        let params = args.map(wide);
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(file.as_ptr()),
                params
                    .as_ref()
                    .map(|p| PCWSTR(p.as_ptr()))
                    .unwrap_or(PCWSTR::null()),
                None,
                SW_SHOWNORMAL,
            )
        };
        // ShellExecuteW returns >32 on success.
        if result.0 as isize > 32 {
            Ok(())
        } else {
            Err(std::io::Error::from_raw_os_error(result.0 as i32))
        }
    }

    fn apply_layout(hwnd: HWND, entry: &WindowEntry, mons: &[MonitorInfo]) {
        let rect = clamp_rect(entry.rect, &entry.monitor, mons);
        unsafe {
            match entry.state {
                WindowState::Maximized => {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rect[0],
                        rect[1],
                        rect[2] - rect[0],
                        rect[3] - rect[1],
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    let _ = ShowWindow(hwnd, SW_SHOWMAXIMIZED);
                }
                WindowState::Minimized => {
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rect[0],
                        rect[1],
                        rect[2] - rect[0],
                        rect[3] - rect[1],
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    let _ = ShowWindow(hwnd, SW_SHOWMINIMIZED);
                }
                WindowState::Normal => {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        rect[0],
                        rect[1],
                        rect[2] - rect[0],
                        rect[3] - rect[1],
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
        }
    }

    /// Current windows as (exe, title, hwnd).
    fn current_windows() -> Vec<(String, String, HWND)> {
        visible_windows()
            .into_iter()
            .map(|(exe, _name, w)| (exe, w.title, HWND(w.hwnd as *mut _)))
            .collect()
    }

    fn wait_for_window(
        exe: &str,
        before: &std::collections::HashSet<isize>,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Option<HWND> {
        let deadline = Instant::now() + timeout;
        loop {
            for (e, _t, hwnd) in current_windows() {
                if e.eq_ignore_ascii_case(exe) && !before.contains(&(hwnd.0 as isize)) {
                    return Some(hwnd);
                }
            }
            if Instant::now() >= deadline || cancel.load(Ordering::Relaxed) {
                return None;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    pub fn restore(
        capsule: &Capsule,
        mode: RestoreMode,
        selected: &[String],
        chrome_cdp_enabled: bool,
        tx: &SyncSender<RestoreEvent>,
        cancel: &AtomicBool,
    ) -> RestoreReport {
        let mut report = RestoreReport::default();
        let mons = monitors();
        let mut step = 0usize;
        let emit = |step: usize, state: StepState, label: &str| {
            let _ = tx.send(RestoreEvent::Step(step, state, label.to_string()));
        };

        // Clean mode: WM_CLOSE matching existing windows.
        // Confirmation happened in the UI; here we never
        // terminate, and unsaved-document prompts simply
        // keep the window open (reported as a warning).
        if mode == RestoreMode::Clean {
            emit(step, StepState::Running, "Closing current windows");
            let wanted: Vec<String> = capsule
                .apps
                .iter()
                .map(|a| a.exe_path.to_ascii_lowercase())
                .collect();
            let mut closed = 0;
            for (exe, _t, hwnd) in current_windows() {
                if wanted.contains(&exe.to_ascii_lowercase()) {
                    unsafe {
                        let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                    closed += 1;
                }
            }
            std::thread::sleep(Duration::from_millis(1200));
            let still = current_windows()
                .iter()
                .filter(|(e, _, _)| wanted.contains(&e.to_ascii_lowercase()))
                .count();
            if still > 0 {
                report.warning_count += 1;
                report.push(
                    ReportStatus::Warning,
                    "Current windows",
                    Some(format!("{still} stayed open — nothing forced")),
                );
            }
            emit(
                step,
                if still > 0 {
                    StepState::Warning
                } else {
                    StepState::Done
                },
                &format!("Closed {closed} window(s)"),
            );
            step += 1;
        }

        for app in &capsule.apps {
            if cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                return report;
            }
            if mode == RestoreMode::Selected && !selected.contains(&app.id) {
                report.push(ReportStatus::Skipped, app.app_name.clone(), None);
                emit(step, StepState::Skipped, &app.app_name);
                step += 1;
                continue;
            }
            emit(
                step,
                StepState::Running,
                &format!("Starting {}", app.app_name),
            );
            let current = current_windows();
            let existing: Vec<HWND> = current
                .iter()
                .filter(|(e, _, _)| e.eq_ignore_ascii_case(&app.exe_path))
                .map(|(_, _, h)| *h)
                .collect();
            if mode == RestoreMode::MissingOnly && !existing.is_empty() {
                // Already open: just fix layout, no duplicate.
                for (hwnd, entry) in existing.iter().zip(app.windows.iter()) {
                    apply_layout(*hwnd, entry, &mons);
                }
                report.push(
                    ReportStatus::Restored,
                    app.app_name.clone(),
                    Some("already open".into()),
                );
                emit(step, StepState::Done, &app.app_name);
                step += 1;
                continue;
            }
            if !launchable_exe(&app.exe_path) || !std::path::Path::new(&app.exe_path).exists() {
                report.push(
                    ReportStatus::Failed,
                    app.app_name.clone(),
                    Some("couldn't open — still installed?".into()),
                );
                emit(step, StepState::Failed, &app.app_name);
                step += 1;
                continue;
            }
            let before: std::collections::HashSet<isize> =
                current.iter().map(|(_, _, h)| h.0 as isize).collect();
            // Documents first (default app opens them); if no
            // files, launch the app itself.
            let mut launched = false;
            let mut file_warnings = 0;
            let mut notes: Vec<String> = Vec::new();
            for f in &app.files {
                if !std::path::Path::new(&f.path).exists() {
                    report.warning_count += 1;
                    notes.push(format!("{} not found", f.name));
                    file_warnings += 1;
                    continue;
                }
                let already = current.iter().any(|(_, t, _)| t.contains(&f.name));
                if already && mode == RestoreMode::MissingOnly {
                    continue;
                }
                match shell_open(&f.path, None) {
                    Ok(()) => launched = true,
                    Err(e) => {
                        crate::log::warn(&format!("capsule file open failed: {e}"));
                        report.warning_count += 1;
                        notes.push(format!("{}: {}", f.name, short_error_note(&e)));
                        file_warnings += 1;
                    }
                }
            }
            if !launched {
                match shell_open(&app.exe_path, None) {
                    Ok(()) => launched = true,
                    Err(e) => {
                        crate::log::warn(&format!("capsule launch failed: {e}"));
                        notes.push(short_error_note(&e));
                    }
                }
            }
            if launched {
                // Bounded wait for the real window, then layout.
                if let Some(hwnd) =
                    wait_for_window(&app.exe_path, &before, Duration::from_secs(8), cancel)
                {
                    if let Some(entry) = app.windows.first() {
                        apply_layout(hwnd, entry, &mons);
                    }
                    // Additional windows of the same app.
                    let now = current_windows();
                    let extra: Vec<HWND> = now
                        .iter()
                        .filter(|(e, _, h)| e.eq_ignore_ascii_case(&app.exe_path) && *h != hwnd)
                        .map(|(_, _, h)| *h)
                        .collect();
                    for (hwnd, entry) in extra.iter().zip(app.windows.iter().skip(1)) {
                        apply_layout(*hwnd, entry, &mons);
                    }
                } else if !cancel.load(Ordering::Relaxed) {
                    report.warning_count += 1;
                    notes.push("started, window not arranged".into());
                }
                report.push(
                    ReportStatus::Restored,
                    app.app_name.clone(),
                    (!notes.is_empty()).then(|| notes.join("; ")),
                );
                emit(
                    step,
                    if file_warnings > 0 {
                        StepState::Warning
                    } else {
                        StepState::Done
                    },
                    &app.app_name,
                );
            } else {
                report.push(
                    ReportStatus::Failed,
                    app.app_name.clone(),
                    (!notes.is_empty()).then(|| notes.join("; ")),
                );
                emit(step, StepState::Failed, &app.app_name);
            }
            step += 1;
        }

        for session in &capsule.browser_sessions {
            if cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                return report;
            }
            let label = format!("{} tabs", session.browser);
            emit(step, StepState::Running, &label);
            let urls: Vec<String> = session
                .windows
                .iter()
                .flat_map(|w| w.tabs.iter().map(|t| t.url.clone()))
                .filter(|u| restorable_url(u))
                .collect();
            if urls.is_empty() {
                report.push(
                    ReportStatus::Skipped,
                    session.browser.clone(),
                    Some("no restorable tabs".into()),
                );
                emit(step, StepState::Skipped, &label);
                step += 1;
                continue;
            }
            let endpoint = if chrome_cdp_enabled {
                chrome::detect_endpoint()
            } else {
                None
            };
            let mut opened = 0usize;
            let mut dupes = 0usize;
            let mut session_failed = false;
            match endpoint {
                Some(ep) => {
                    let existing = chrome::open_urls(&ep);
                    for url in &urls {
                        if mode == RestoreMode::MissingOnly && existing.contains(url) {
                            dupes += 1;
                            continue;
                        }
                        if chrome::open_tab(&ep, url) {
                            opened += 1;
                        }
                    }
                }
                None => {
                    // No CDP: launch the browser normally with
                    // the URLs as arguments. No debugging
                    // flags, existing profile untouched; tabs
                    // open in the running browser if present.
                    if launchable_exe(&session.exe_path)
                        && std::path::Path::new(&session.exe_path).exists()
                    {
                        let args = urls
                            .iter()
                            .map(|u| format!("\"{}\"", u.replace('"', "")))
                            .collect::<Vec<_>>()
                            .join(" ");
                        match shell_open(&session.exe_path, Some(&args)) {
                            Ok(()) => opened = urls.len(),
                            Err(e) => {
                                crate::log::warn(&format!("capsule browser launch failed: {e}"));
                                session_failed = true;
                                report.push(
                                    ReportStatus::Failed,
                                    session.browser.clone(),
                                    Some(short_error_note(&e)),
                                );
                            }
                        }
                    } else {
                        // Last resort: default browser per URL.
                        for url in &urls {
                            if shell_open(url, None).is_ok() {
                                opened += 1;
                            }
                        }
                    }
                }
            }
            if opened > 0 || dupes > 0 {
                report.push(
                    ReportStatus::Restored,
                    session.browser.clone(),
                    Some(format!(
                        "{opened} tab(s) opened{}",
                        if dupes > 0 {
                            format!(", {dupes} already open")
                        } else {
                            String::new()
                        }
                    )),
                );
                emit(step, StepState::Done, &label);
            } else {
                if !session_failed {
                    report.warning_count += 1;
                    report.push(
                        ReportStatus::Warning,
                        session.browser.clone(),
                        Some("session unavailable".into()),
                    );
                }
                emit(step, StepState::Warning, &label);
            }
            // Browser window geometry where associated.
            let current = current_windows();
            let browser_windows: Vec<HWND> = current
                .iter()
                .filter(|(e, _, _)| e.eq_ignore_ascii_case(&session.exe_path))
                .map(|(_, _, h)| *h)
                .collect();
            for (hwnd, bw) in browser_windows.iter().zip(session.windows.iter()) {
                if let Some(entry) = &bw.window {
                    apply_layout(*hwnd, entry, &mons);
                }
            }
            step += 1;
        }
        report
    }
}
