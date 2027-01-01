//! System tray icon + menu thread.
#![allow(unused_imports)]
#[cfg(windows)]
use super::common::*;
use crate::state::*;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
#[cfg(windows)]
use std::time::Duration;
#[cfg(windows)]
use windows::core::*;
#[cfg(windows)]
use windows::Win32::Foundation::*;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------- System tray ----------
// Hidden message window + Shell_NotifyIcon on its own thread, so the
// notch is a real background program: tray menu can open Settings,
// show/hide the notch, or quit.
const WM_TRAY: u32 = WM_APP + 1;
const ID_OPEN_SETTINGS: usize = 1001;
const ID_TOGGLE: usize = 1002;
const ID_QUIT: usize = 1003;

struct TrayState {
    tx: SyncSender<TrayCmd>,
}

pub fn spawn_tray(tx: SyncSender<TrayCmd>) {
    std::thread::spawn(move || unsafe {
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::Shell::*;
        let Ok(hmodule) = GetModuleHandleW(None) else {
            crate::log::error("tray worker exiting: GetModuleHandleW failed");
            return;
        };
        let hinstance: HINSTANCE = hmodule.into();
        let class_name = w!("BrimTray");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wndproc),
            hInstance: hinstance,
            lpszClassName: class_name,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            crate::log::error("tray worker exiting: RegisterClassW failed");
            return;
        }
        let state = Box::new(TrayState { tx });
        let state_ptr = Box::into_raw(state);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name,
            w!("Brim"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinstance),
            Some(state_ptr as *const core::ffi::c_void),
        ) else {
            // Reclaim the state box; the window never took it.
            drop(Box::from_raw(state_ptr));
            crate::log::error("tray worker exiting: CreateWindowExW failed");
            return;
        };
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: make_tray_icon(),
            ..Default::default()
        };
        let tip: Vec<u16> = "Brim".encode_utf16().collect();
        nid.szTip[..tip.len()].copy_from_slice(&tip);
        if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            crate::log::warn("tray icon add failed");
        }
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            RegisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
        };
        // Ctrl+Alt+B opens the notch.
        if RegisterHotKey(Some(hwnd), 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x42).is_err() {
            crate::log::warn("Ctrl+Alt+B is already taken");
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        let _ = DestroyWindow(hwnd);
        drop(Box::from_raw(state_ptr));
        crate::log::warn("tray worker exiting: message loop ended");
    });
}

/// Bounded command channel: a full queue means the UI has
/// not drained 32 tray commands, so dropping (loudly) beats
/// growing without bound. Never drop silently.
unsafe fn send_tray_cmd(state: *const TrayState, cmd: TrayCmd) {
    if state.is_null() {
        return;
    }
    match (*state).tx.try_send(cmd) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) => {
            crate::log::warn("tray command channel full; dropping tray command");
        }
        Err(TrySendError::Disconnected(_)) => {
            crate::log::warn("tray command channel closed; dropping tray command");
        }
    }
}

/// Build a 32x32 HICON from the embedded app icon PNG.
unsafe fn make_tray_icon() -> HICON {
    use windows::Win32::Graphics::Gdi::*;
    let fallback = || LoadIconW(None, IDI_APPLICATION).unwrap_or_default();
    let Ok(img) = image::load_from_memory(include_bytes!("../../assets/icon/icon-64.png")) else {
        return fallback();
    };
    let img = img
        .resize_exact(32, 32, image::imageops::FilterType::Triangle)
        .to_rgba8();
    // BGRA pixel buffer for a 32bpp DIB section.
    let mut bgra = Vec::with_capacity(32 * 32 * 4);
    for px in img.pixels() {
        bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 32,
            biHeight: -32,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
    let Ok(color) = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
        return fallback();
    };
    std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
    let mask = CreateBitmap(32, 32, 1, 1, None);
    let info = ICONINFO {
        fIcon: BOOL(1),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: color,
    };
    let icon = CreateIconIndirect(&info).unwrap_or_else(|_| fallback());
    let _ = DeleteObject(color.into());
    let _ = DeleteObject(mask.into());
    icon
}

unsafe extern "system" fn tray_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let create = lparam.0 as *const CREATESTRUCTW;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).lpCreateParams as isize);
            LRESULT(0)
        }
        WM_TRAY => {
            let event = lparam.0 as u32 & 0xffff;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP {
                show_tray_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayState;
            send_tray_cmd(state, TrayCmd::Open);
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xffff;
            let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const TrayState;
            if !state.is_null() {
                let cmd = match id {
                    ID_OPEN_SETTINGS => Some(TrayCmd::OpenSettings),
                    ID_TOGGLE => Some(TrayCmd::ToggleVisible),
                    ID_QUIT => Some(TrayCmd::Quit),
                    _ => None,
                };
                if let Some(cmd) = cmd {
                    send_tray_cmd(state, cmd);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_SETTINGS, w!("Open Settings"));
    let _ = AppendMenuW(menu, MF_STRING, ID_TOGGLE, w!("Show / Hide Notch"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
    let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quit Brim"));
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    // Required so the menu dismisses when clicking elsewhere.
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, Some(0), hwnd, None);
    let _ = DestroyMenu(menu);
}
