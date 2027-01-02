//! Window management: screen/DPI, taskbar hiding, click-through region, hit-test subclass, cursor/idle.
#![allow(unused_imports)]
#[cfg(windows)]
use super::common::*;
use crate::state::*;
use std::sync::mpsc::{Receiver, Sender};
#[cfg(windows)]
use std::time::Duration;
#[cfg(windows)]
use windows::core::*;
#[cfg(windows)]
use windows::Win32::Foundation::*;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn screen_width() -> i32 {
    unsafe { GetSystemMetrics(SM_CXSCREEN) }
}
pub fn screen_height() -> i32 {
    unsafe { GetSystemMetrics(SM_CYSCREEN) }
}

pub fn beep() {
    unsafe {
        let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(MB_OK);
    }
}

/// Soft alarm chime for note reminders: a generated gentle
/// two-note sine chime (E5 -> A5, decaying, ~1.4s, modest
/// volume) played from memory — pleasant, not a harsh beep.
pub fn play_alarm_chime() {
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    // Keep the buffer alive while async playback runs.
    static CHIME: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    let wav = CHIME.get_or_init(crate::state::alarm_chime_wav);
    unsafe {
        let _ = PlaySoundW(
            windows::core::PCWSTR(wav.as_ptr() as *const u16),
            None,
            SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
        );
    }
}

pub fn already_running() -> bool {
    use windows::Win32::System::Threading::CreateMutexW;
    unsafe {
        match CreateMutexW(None, false, w!("Local\\BrimSingleInstance")) {
            Ok(_h) => GetLastError() == ERROR_ALREADY_EXISTS,
            Err(_) => false,
        }
    }
}

/// Background-only: no taskbar button, no Alt-Tab. Window starts
/// hidden, style applied before first show, re-checked every frame.
pub fn hide_from_taskbar(hwnd_raw: isize) -> bool {
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if hwnd.0.is_null() {
            return false;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let want = (ex | WS_EX_TOOLWINDOW.0 as isize) & !(WS_EX_APPWINDOW.0 as isize);
        if want != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
            if IsWindowVisible(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = ShowWindow(hwnd, SW_SHOWNA);
            }
            delete_taskbar_tab(hwnd);
            let now = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            return now & WS_EX_TOOLWINDOW.0 as isize != 0 && now & WS_EX_APPWINDOW.0 as isize == 0;
        }
        true
    }
}

unsafe fn delete_taskbar_tab(hwnd: HWND) {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    if let Ok(list) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
    {
        let _ = list.HrInit();
        let _ = list.DeleteTab(hwnd);
    }
}

pub fn dpi_scale() -> f32 {
    use windows::Win32::Graphics::Gdi::{GetDC, GetDeviceCaps, ReleaseDC, LOGPIXELSX};
    unsafe {
        let dc = GetDC(None);
        let dpi = GetDeviceCaps(Some(dc), LOGPIXELSX) as f32;
        let _ = ReleaseDC(None, dc);
        if dpi > 0.0 {
            (dpi / 96.0).clamp(1.0, 3.0)
        } else {
            1.0
        }
    }
}

// Fixed-window click-through: WS_EX_LAYERED|WS_EX_TRANSPARENT
// toggled by cursor poll + pill-shaped window region.
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU64, Ordering};
static PILL_L: AtomicI32 = AtomicI32::new(0);
static PILL_T: AtomicI32 = AtomicI32::new(0);
static PILL_R: AtomicI32 = AtomicI32::new(0);
static PILL_B: AtomicI32 = AtomicI32::new(0);
static ORIG_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static HIT_TEST_INSTALLED: AtomicBool = AtomicBool::new(false);
static CLICK_THROUGH: AtomicI32 = AtomicI32::new(-1);
static REGION_KEY: AtomicIsize = AtomicIsize::new(0);

pub fn set_pill_hit_rect(l: i32, t: i32, r: i32, b: i32) {
    PILL_L.store(l, Ordering::Relaxed);
    PILL_T.store(t, Ordering::Relaxed);
    PILL_R.store(r, Ordering::Relaxed);
    PILL_B.store(b, Ordering::Relaxed);
}

#[allow(clippy::too_many_arguments)]
pub fn update_click_through(
    hwnd_raw: isize,
    inside: bool,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
    radius: i32,
    shoulder: i32,
) {
    if hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        let want_through = if inside { 0 } else { 1 };
        if CLICK_THROUGH.load(Ordering::Relaxed) != want_through {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let mut new_ex = ex | WS_EX_LAYERED.0 as isize;
            if inside {
                new_ex &= !(WS_EX_TRANSPARENT.0 as isize);
            } else {
                new_ex |= WS_EX_TRANSPARENT.0 as isize;
            }
            if new_ex != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
            }
            CLICK_THROUGH.store(want_through, Ordering::Relaxed);
        }
        let key = ((l as isize) << 48)
            ^ ((t.max(0) as isize) << 36)
            ^ ((r as isize) << 24)
            ^ ((b as isize) << 12)
            ^ ((radius as isize) << 6)
            ^ (shoulder as isize);
        if REGION_KEY.load(Ordering::Relaxed) != key && r > l && b > t.max(0) {
            use windows::Win32::Graphics::Gdi::*;
            // Region is aliased by nature: outset it 2px beyond
            // the pill so the painter's anti-aliased fringe
            // shows instead of stair-stepping at the region
            // edge (pixelated corners/shoulders). Clicks in
            // that 2px fringe still pass through whenever the
            // cursor is outside the pill, via the
            // WS_EX_TRANSPARENT toggle above.
            let (l, r, b, radius, shoulder) = (l - 2, r + 2, b + 2, radius + 2, shoulder + 2);
            let top = t.max(0);
            let rad = radius.clamp(0, ((b - top) / 2).max(0));
            let body = CreateRoundRectRgn(l, top, r + 1, b + 1, rad * 2, rad * 2);
            if !body.0.is_null() {
                if rad > 0 {
                    let strip = CreateRectRgn(l, top, r + 1, top + rad + 1);
                    if !strip.0.is_null() {
                        CombineRgn(Some(body), Some(body), Some(strip), RGN_OR);
                        let _ = DeleteObject(strip.into());
                    }
                }
                let s = shoulder.max(0);
                if s > 0 && t >= 0 {
                    for side in [-1i32, 1] {
                        let cx = if side < 0 { l } else { r };
                        let mut pts: Vec<POINT> = Vec::new();
                        pts.push(POINT { x: cx, y: top });
                        pts.push(POINT {
                            x: cx + side * s,
                            y: top,
                        });
                        for i in 0..=24 {
                            let tt = i as f32 / 24.0;
                            let ang = tt * std::f32::consts::FRAC_PI_2;
                            pts.push(POINT {
                                x: cx + (side as f32 * s as f32 * (1.0 - ang.sin())).round() as i32,
                                y: top + (s as f32 * (1.0 - ang.cos())).round() as i32,
                            });
                        }
                        pts.push(POINT { x: cx, y: top + s });
                        let poly = CreatePolygonRgn(&pts, WINDING);
                        if !poly.0.is_null() {
                            CombineRgn(Some(body), Some(body), Some(poly), RGN_OR);
                            let _ = DeleteObject(poly.into());
                        }
                    }
                }
                if SetWindowRgn(hwnd, Some(body), false) == 0 {
                    let _ = DeleteObject(body.into());
                } else {
                    REGION_KEY.store(key, Ordering::Relaxed);
                }
            }
        }
    }
}

pub fn install_hit_test(hwnd_raw: isize) {
    if HIT_TEST_INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if hwnd.0.is_null() {
            HIT_TEST_INSTALLED.store(false, Ordering::SeqCst);
            return;
        }
        let orig = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, notch_wndproc as *const () as isize);
        if orig == 0 {
            HIT_TEST_INSTALLED.store(false, Ordering::SeqCst);
        } else {
            ORIG_WNDPROC.store(orig, Ordering::SeqCst);
        }
    }
}

unsafe extern "system" fn notch_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_RBUTTONDOWN {
        // Right-click hides the notch. Record it here, at the
        // window-proc level: egui's secondary-button event can
        // be eaten by activation changes (keyboard-focus fix,
        // 1 Jan 2027) and the hide silently stopped working.
        RIGHT_CLICK_PENDING.store(true, Ordering::SeqCst);
    }
    if msg == WM_MOUSEACTIVATE {
        // Normally never steal focus (MA_NOACTIVATE) — but while
        // a text field wants the keyboard (notes editor), the
        // click MUST activate us or keystrokes go to the app
        // underneath and typing silently does nothing (the
        // 1 Jan 2027 notes bug).
        return if KEYBOARD_WANTED.load(Ordering::SeqCst) {
            LRESULT(1) // MA_ACTIVATE
        } else {
            LRESULT(3) // MA_NOACTIVATE
        };
    }
    if msg == WM_DISPLAYCHANGE || msg == WM_DPICHANGED {
        // Audit W-1/W-2: resolution/DPI/monitor topology
        // changed. Bump the generation; the cursor watcher
        // wakes the UI and app.rs re-centers the window on
        // the (possibly new) primary display. Forwarding to
        // the original proc below lets winit apply its own
        // DPI resize first.
        DISPLAY_GEN.fetch_add(1, Ordering::SeqCst);
    }
    let orig = ORIG_WNDPROC.load(Ordering::SeqCst);
    if orig != 0 {
        let proc: WNDPROC = std::mem::transmute(orig);
        CallWindowProcW(proc, hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// Real Windows acrylic backdrop for the Acrylic style
/// (v15 revision). Two routes, both dynamically loaded so
/// older Windows simply no-ops:
/// 1. Win11: DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE
///    =38, DWMSBT_TRANSIENTWINDOW=3 acrylic / DWMSBT_NONE=1).
/// 2. Win10 fallback: SetWindowCompositionAttribute with
///    ACCENT_ENABLE_ACRYLICBLURBEHIND + dark tint; disabled
///    via ACCENT_DISABLED.
///
/// Cached: only touches DWM when the style actually flips.
/// The pill fill is translucent in this style, and the
/// pill-shaped window region clips the backdrop to the pill.
pub fn set_acrylic(hwnd_raw: isize, enabled: bool) {
    use std::sync::atomic::{AtomicI32, Ordering};
    static STATE: AtomicI32 = AtomicI32::new(-1);
    let want = if enabled { 1 } else { 0 };
    if hwnd_raw == 0 || STATE.load(Ordering::Relaxed) == want {
        return;
    }
    STATE.store(want, Ordering::Relaxed);
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        // Route 1: DWM system backdrop (Windows 11 22H2+).
        if let Ok(dwm) = LoadLibraryW(w!("dwmapi.dll")) {
            if let Some(proc) = GetProcAddress(dwm, windows::core::s!("DwmSetWindowAttribute")) {
                type DwmSet =
                    unsafe extern "system" fn(HWND, u32, *const core::ffi::c_void, u32) -> i32;
                let f: DwmSet = std::mem::transmute(proc);
                let backdrop: i32 = if enabled { 3 } else { 1 }; // TRANSIENTWINDOW : NONE
                let hr = f(
                    hwnd,
                    38,
                    &backdrop as *const i32 as *const core::ffi::c_void,
                    4,
                );
                if hr >= 0 && enabled {
                    return;
                }
                if hr >= 0 && !enabled {
                    // Also clear any composition accent below.
                }
            }
        }
        // Route 2: undocumented composition attribute (Win10+).
        #[repr(C)]
        struct AccentPolicy {
            state: u32,
            flags: u32,
            gradient: u32,
            anim: u32,
        }
        #[repr(C)]
        struct CompAttrData {
            attr: u32,
            data: *mut core::ffi::c_void,
            size: usize,
        }
        if let Ok(user32) = LoadLibraryW(w!("user32.dll")) {
            if let Some(proc) =
                GetProcAddress(user32, windows::core::s!("SetWindowCompositionAttribute"))
            {
                type SetComp = unsafe extern "system" fn(HWND, *mut CompAttrData) -> i32;
                let f: SetComp = std::mem::transmute(proc);
                let mut policy = AccentPolicy {
                    // 4 = ACCENT_ENABLE_ACRYLICBLURBEHIND, 0 = DISABLED
                    state: if enabled { 4 } else { 0 },
                    flags: 2, // draw all borders
                    // ABGR tint: dark blue-gray, alpha ~0x99
                    gradient: if enabled { 0x99241C14 } else { 0 },
                    anim: 0,
                };
                let mut data = CompAttrData {
                    attr: 19, // WCA_ACCENT_POLICY
                    data: &mut policy as *mut AccentPolicy as *mut core::ffi::c_void,
                    size: std::mem::size_of::<AccentPolicy>(),
                };
                let _ = f(hwnd, &mut data);
            }
        }
    }
}

pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p).ok()? }
    Some((p.x, p.y))
}

pub fn idle_secs() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if GetLastInputInfo(&mut info).as_bool() {
            return (GetTickCount().wrapping_sub(info.dwTime) / 1000) as u64;
        }
    }
    0
}

// ---------- Display-change robustness + cursor watcher ----------
// Audit W-1/W-2/P-2. The window is positioned once at startup
// on the primary display; these helpers keep it centered at
// the top edge when resolution, scaling, or monitor topology
// changes, and let the UI sleep between 1s clock ticks while
// collapsed instead of repainting every 50ms just to poll the
// cursor through click-through.

static DISPLAY_GEN: AtomicU64 = AtomicU64::new(0);
static WATCHER_STARTED: AtomicBool = AtomicBool::new(false);

/// Monotonic counter bumped on WM_DISPLAYCHANGE /
/// WM_DPICHANGED and when the watcher sees the primary
/// display metrics change. app.rs compares it against the
/// generation it last handled and re-centers on change.
pub fn display_generation() -> u64 {
    DISPLAY_GEN.load(Ordering::SeqCst)
}

/// Re-center the fixed window at the top edge of the primary
/// display using its CURRENT physical size (winit owns DPI
/// resizing; this only fixes position). No-op when already
/// centered, so it is safe to call on every display change.
/// Returns true when the window actually moved.
pub fn recenter_top(hwnd_raw: isize) -> bool {
    if hwnd_raw == 0 {
        return false;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return false;
        }
        let width = rect.right - rect.left;
        if width <= 0 {
            return false;
        }
        let x = (screen_width() - width) / 2;
        if (rect.left - x).abs() <= 1 && rect.top.abs() <= 1 {
            return false;
        }
        SetWindowPos(
            hwnd,
            None,
            x,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .is_ok()
    }
}

/// Background cursor/display watcher (audit P-2). Polls the
/// global cursor every 40ms — two cheap Win32 reads, no
/// painting — and wakes egui only when the cursor enters or
/// leaves a generous zone around the pill (hover/reveal
/// intent), or when display metrics change. This is what
/// allows collapsed idle repaint to drop from 50ms to a 1s
/// clock tick without adding hover latency: approach wakes
/// the UI, then app.rs polls at 50ms only while near.
/// Started once; dies with the process like other workers.
pub fn spawn_cursor_watcher(hwnd_raw: isize, ctx: eframe::egui::Context) {
    if hwnd_raw == 0 || WATCHER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        // Zone margin (physical px) around the pill rect.
        // app.rs uses a larger point margin for its near-poll,
        // so a wake here always lands inside that margin at
        // any DPI >= 100%.
        const MARGIN: i32 = 48;
        let mut was_near = false;
        let mut woken_gen = display_generation();
        let mut sig = (screen_width(), screen_height(), dpi_scale().to_bits());
        let mut tick: u64 = 0;
        loop {
            std::thread::sleep(Duration::from_millis(40));
            tick += 1;
            // Display metrics ~1x/s as a fallback for changes
            // that deliver no WM_DISPLAYCHANGE to this window
            // (e.g. while hidden).
            if tick.is_multiple_of(25) {
                let now_sig = (screen_width(), screen_height(), dpi_scale().to_bits());
                if now_sig != sig {
                    sig = now_sig;
                    DISPLAY_GEN.fetch_add(1, Ordering::SeqCst);
                }
            }
            let gen = display_generation();
            if gen != woken_gen {
                woken_gen = gen;
                ctx.request_repaint();
            }
            let (l, t, r, b) = (
                PILL_L.load(Ordering::Relaxed),
                PILL_T.load(Ordering::Relaxed),
                PILL_R.load(Ordering::Relaxed),
                PILL_B.load(Ordering::Relaxed),
            );
            if r <= l || b <= 0 {
                continue;
            }
            let near = unsafe {
                let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
                let mut rect = RECT::default();
                let mut p = POINT::default();
                if GetWindowRect(hwnd, &mut rect).is_err() || GetCursorPos(&mut p).is_err() {
                    continue;
                }
                let (lx, ly) = (p.x - rect.left, p.y - rect.top);
                lx >= l - MARGIN && lx <= r + MARGIN && ly >= t.min(0) - MARGIN && ly <= b + MARGIN
            };
            if near != was_near {
                was_near = near;
                ctx.request_repaint();
            }
        }
    });
}

static KEYBOARD_WANTED: AtomicBool = AtomicBool::new(false);
static RIGHT_CLICK_PENDING: AtomicBool = AtomicBool::new(false);

/// True once per right-click on the notch window.
pub fn take_right_click() -> bool {
    RIGHT_CLICK_PENDING.swap(false, Ordering::SeqCst)
}

/// Is the primary mouse button currently held anywhere?
/// Context Engine click-elsewhere dismissal: the notch is
/// click-through outside the pill, so egui never sees
/// clicks in other apps. Only sampled while a contextual
/// card is visible (bounded, ~8s), never as a poll loop.
pub fn primary_mouse_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000 != 0 }
}

/// Text-entry mode: while wanted, mouse clicks activate the
/// notch window and we take foreground+focus once on the
/// rising edge so WM_CHAR reaches egui's TextEdit. Called
/// every frame from app.rs with editor-open || egui
/// wants_keyboard_input; only the transition acts, so we
/// never fight the user for focus afterwards.
pub fn set_keyboard_wanted(wanted: bool, hwnd_raw: isize) {
    let was = KEYBOARD_WANTED.swap(wanted, Ordering::SeqCst);
    if !wanted || was || hwnd_raw == 0 {
        return;
    }
    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        if GetForegroundWindow() == hwnd {
            return;
        }
        // AttachThreadInput lets SetForegroundWindow succeed
        // despite the foreground lock (we just received the
        // click that opened/focused the editor).
        use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
        use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
        let fg = GetForegroundWindow();
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let my_thread = GetCurrentThreadId();
        let attached = fg_thread != 0
            && fg_thread != my_thread
            && AttachThreadInput(my_thread, fg_thread, true).as_bool();
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(Some(hwnd));
        if attached {
            let _ = AttachThreadInput(my_thread, fg_thread, false);
        }
    }
}
