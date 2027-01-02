//! Context Engine, Phase B: Windows event sources.
//!
//! Two opt-in, event-driven sources feeding one channel:
//!
//! 1. Selection: low-level mouse/keyboard hooks notice a
//!    likely text selection (drag-select, double-click,
//!    Shift+navigation, Ctrl+A) and, after a debounce, a
//!    dedicated UI Automation worker thread reads the
//!    focused element's TextPattern selection. Hooks never
//!    query UIA themselves (a slow target app must not stall
//!    the hook chain) and nothing ever synthesizes Ctrl+C.
//! 2. Clipboard: a message-only window registered with
//!    AddClipboardFormatListener. Only a `ClipboardChanged`
//!    notification is emitted (deduplicated by clipboard
//!    sequence number); content stays with the existing
//!    clipboard system, which reads it under its own
//!    opt-out/privacy rules. Note clipboard.rs already runs
//!    its own listener for the Clipboard page; this is a
//!    second, notify-only listener because that one is tied
//!    to the page's enabled state and capture pipeline and
//!    cannot be reused without changing its spawn contract.
//!    Windows supports multiple listeners; this one reads
//!    no clipboard content at all.
//!
//! Privacy/performance rules:
//! - Disabled = not started: `start(false, false, ..)`
//!   returns None and spawns nothing; dropping the worker
//!   removes hooks/listener and stops both threads.
//! - No polling anywhere: hooks + WM_CLIPBOARDUPDATE +
//!   blocking channel receives only.
//! - Selection text is never logged. Password fields
//!   (UIA IsPassword, fail-closed), excluded apps, and
//!   Brim's own process never produce an event.
//! - The event channel is bounded; if the consumer falls
//!   behind, new events are dropped instead of queueing
//!   selection text in memory.
//!
//! Known limits: apps without a UIA TextPattern (some
//! canvas/terminal/game surfaces, elevated windows when
//! Brim is not elevated) yield no selection event. There
//! is no fallback copy trick by design.

use std::sync::mpsc::Receiver;

/// Selections shorter than this (after trimming) are
/// ignored as accidental.
pub const MIN_SELECTION_CHARS: usize = 2;
/// Hard cap on emitted selection length; a Ctrl+A in a
/// huge document must not hand the consumer megabytes.
pub const MAX_SELECTION_CHARS: usize = 8_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextEvent {
    Selection {
        text: String,
        /// Foreground process image basename, e.g.
        /// "chrome.exe". None when it could not be read
        /// (only possible when no exclusions are set;
        /// with exclusions configured, unknown = blocked).
        source_app: Option<String>,
    },
    ClipboardChanged,
    /// A previously emitted selection is now empty
    /// (click elsewhere, Esc, caret moved): dismiss
    /// contextual actions immediately, clock returns.
    SelectionCleared,
}

/// Running context worker. Dropping it shuts everything
/// down: hooks unhooked, clipboard listener removed, COM
/// released on the UIA thread. Only one worker may run at
/// a time (the hook callbacks address it through a static);
/// `start` returns None while another is alive.
pub struct ContextWorker {
    pub receiver: Receiver<ContextEvent>,
    #[cfg(windows)]
    inner: Option<imp::WorkerInner>,
}

impl ContextWorker {
    /// Start the requested sources. Returns None when both
    /// are disabled, another worker is running, or every
    /// requested source failed to initialize. If only one
    /// of two requested sources initializes, the worker
    /// runs with that one (failure is logged, no content).
    ///
    /// `debounce_ms` is clamped to 50..=2000.
    /// `excluded_apps` matches process image basenames,
    /// case-insensitive, with or without ".exe".
    pub fn start(
        enable_selection: bool,
        enable_clipboard: bool,
        debounce_ms: u64,
        excluded_apps: Vec<String>,
    ) -> Option<Self> {
        #[cfg(windows)]
        {
            imp::start(
                enable_selection,
                enable_clipboard,
                debounce_ms,
                excluded_apps,
            )
        }
        #[cfg(not(windows))]
        {
            let _ = (
                enable_selection,
                enable_clipboard,
                debounce_ms,
                excluded_apps,
            );
            None
        }
    }
}

impl Drop for ContextWorker {
    fn drop(&mut self) {
        #[cfg(windows)]
        if let Some(inner) = self.inner.take() {
            imp::shutdown(inner);
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::{ContextEvent, ContextWorker, MAX_SELECTION_CHARS, MIN_SELECTION_CHARS};
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
    use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    /// Bounded so selection text never queues unboundedly
    /// behind a stalled consumer; overflow drops events.
    const EVENT_CHANNEL_CAP: usize = 32;
    /// Drag distance (px) before a press counts as a
    /// possible drag-select rather than a click.
    const DRAG_THRESHOLD_PX: i32 = 5;

    enum Trigger {
        /// Appearance query: full debounce so actions never
        /// flicker while the user is still selecting.
        Query(u64),
        /// Disappearance check: fast (60ms) so clearing a
        /// selection dismisses actions almost immediately.
        CheckCleared(u64),
        Stop,
    }

    struct Shared {
        tx: SyncSender<ContextEvent>,
        trigger_tx: Sender<Trigger>,
        /// Bumped on every trigger and on shutdown; a UIA
        /// result whose generation is no longer current is
        /// stale and discarded.
        generation: AtomicU64,
        stop: AtomicBool,
        /// Last clipboard sequence we notified for; 0 =
        /// unknown (Windows uses 0 for "cannot tell").
        last_clip_seq: AtomicU32,
    }

    /// The one running worker, addressed by the hook and
    /// window callbacks (which receive no user pointer we
    /// control for low-level hooks).
    static SHARED: Mutex<Option<Arc<Shared>>> = Mutex::new(None);
    static ACTIVE: AtomicBool = AtomicBool::new(false);

    // Input state touched by hook callbacks. Plain statics
    // so the per-mouse-move path takes no lock and does no
    // allocation; reset on start and shutdown.
    static MOUSE_DOWN: AtomicBool = AtomicBool::new(false);
    static DRAG_MOVED: AtomicBool = AtomicBool::new(false);
    static DOWN_X: AtomicI32 = AtomicI32::new(0);
    static DOWN_Y: AtomicI32 = AtomicI32::new(0);
    static SHIFT_DOWN: AtomicBool = AtomicBool::new(false);
    static CTRL_DOWN: AtomicBool = AtomicBool::new(false);

    pub(super) struct WorkerInner {
        shared: Arc<Shared>,
        event_tid: Arc<AtomicU32>,
        event_thread: Option<std::thread::JoinHandle<()>>,
        uia_thread: Option<std::thread::JoinHandle<()>>,
    }

    fn shared() -> Option<Arc<Shared>> {
        SHARED.lock().ok().and_then(|guard| guard.clone())
    }

    fn reset_input_state() {
        MOUSE_DOWN.store(false, Ordering::Relaxed);
        DRAG_MOVED.store(false, Ordering::Relaxed);
        SHIFT_DOWN.store(false, Ordering::Relaxed);
        CTRL_DOWN.store(false, Ordering::Relaxed);
    }

    /// Ask the UIA thread to (re)check the selection after
    /// the debounce. Cheap: one atomic bump + channel send.
    fn trigger_selection() {
        trigger(false);
    }

    fn trigger_cleared_check() {
        trigger(true);
    }

    fn trigger(fast: bool) {
        if let Some(shared) = shared() {
            if shared.stop.load(Ordering::Relaxed) {
                return;
            }
            let generation = shared.generation.fetch_add(1, Ordering::Relaxed) + 1;
            let msg = if fast {
                Trigger::CheckCleared(generation)
            } else {
                Trigger::Query(generation)
            };
            let _ = shared.trigger_tx.send(msg);
        }
    }

    pub(super) fn start(
        enable_selection: bool,
        enable_clipboard: bool,
        debounce_ms: u64,
        excluded_apps: Vec<String>,
    ) -> Option<ContextWorker> {
        if !enable_selection && !enable_clipboard {
            return None;
        }
        if ACTIVE
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            crate::log::warn("context worker: already running, start ignored");
            return None;
        }
        let debounce = Duration::from_millis(debounce_ms.clamp(50, 2_000));
        let excluded: Vec<String> = excluded_apps
            .iter()
            .map(|app| normalize_app_name(app))
            .filter(|app| !app.is_empty())
            .collect();

        let (tx, receiver) = sync_channel::<ContextEvent>(EVENT_CHANNEL_CAP);
        let (trigger_tx, trigger_rx) = channel::<Trigger>();
        let shared = Arc::new(Shared {
            tx,
            trigger_tx,
            generation: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            last_clip_seq: AtomicU32::new(0),
        });
        reset_input_state();
        match SHARED.lock() {
            Ok(mut guard) => *guard = Some(shared.clone()),
            Err(_) => {
                ACTIVE.store(false, Ordering::SeqCst);
                return None;
            }
        }

        let mut inner = WorkerInner {
            shared: shared.clone(),
            event_tid: Arc::new(AtomicU32::new(0)),
            event_thread: None,
            uia_thread: None,
        };

        // UIA thread first: hooks are only installed if it
        // initialized, so a COM failure cannot leave hooks
        // firing into a dead channel.
        let mut selection_ready = false;
        if enable_selection {
            let (ready_tx, ready_rx) = channel::<bool>();
            let thread_shared = shared.clone();
            match std::thread::Builder::new()
                .name("brim-context-uia".into())
                .spawn(move || uia_thread(thread_shared, trigger_rx, debounce, excluded, ready_tx))
            {
                Ok(handle) => {
                    inner.uia_thread = Some(handle);
                    selection_ready =
                        matches!(ready_rx.recv_timeout(Duration::from_secs(3)), Ok(true));
                    if !selection_ready {
                        crate::log::warn(
                            "context worker: UI Automation unavailable, selection disabled",
                        );
                    }
                }
                Err(e) => {
                    crate::log::warn(&format!("context worker: UIA thread spawn failed: {e}"));
                }
            }
        } else {
            drop(trigger_rx);
        }

        // Event thread: hooks (selection) + clipboard
        // listener window, one blocking message pump.
        let (ready_tx, ready_rx) = channel::<(bool, bool)>();
        let thread_shared = shared.clone();
        let thread_tid = inner.event_tid.clone();
        let want_hooks = enable_selection && selection_ready;
        match std::thread::Builder::new()
            .name("brim-context-events".into())
            .spawn(move || {
                event_thread(
                    thread_shared,
                    thread_tid,
                    want_hooks,
                    enable_clipboard,
                    ready_tx,
                )
            }) {
            Ok(handle) => inner.event_thread = Some(handle),
            Err(e) => {
                crate::log::warn(&format!("context worker: event thread spawn failed: {e}"));
                shutdown(inner);
                return None;
            }
        }
        let (hooks_ok, clipboard_ok) = ready_rx
            .recv_timeout(Duration::from_secs(3))
            .unwrap_or((false, false));
        let any_running = (want_hooks && hooks_ok) || (enable_clipboard && clipboard_ok);
        if !any_running {
            crate::log::warn("context worker: no source initialized, not starting");
            shutdown(inner);
            return None;
        }
        if want_hooks && !hooks_ok {
            crate::log::warn("context worker: input hooks failed, selection disabled");
        }
        if enable_clipboard && !clipboard_ok {
            crate::log::warn("context worker: clipboard listener failed");
        }
        Some(ContextWorker {
            receiver,
            inner: Some(inner),
        })
    }

    pub(super) fn shutdown(mut inner: WorkerInner) {
        inner.shared.stop.store(true, Ordering::Relaxed);
        // Invalidate any in-flight UIA result.
        inner.shared.generation.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut guard) = SHARED.lock() {
            if guard
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &inner.shared))
            {
                *guard = None;
            }
        }
        let _ = inner.shared.trigger_tx.send(Trigger::Stop);
        let tid = inner.event_tid.load(Ordering::Relaxed);
        if tid != 0 {
            unsafe {
                use windows::Win32::Foundation::{LPARAM, WPARAM};
                use windows::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(handle) = inner.event_thread.take() {
            join_bounded(handle, "events");
        }
        if let Some(handle) = inner.uia_thread.take() {
            join_bounded(handle, "uia");
        }
        reset_input_state();
        ACTIVE.store(false, Ordering::SeqCst);
    }

    /// Join, but never hang the dropping thread (likely the
    /// UI thread disabling the feature) on a target app
    /// that stalls a cross-process UIA call. A detached
    /// thread still observes `stop`, sends nothing, and
    /// releases COM when its call eventually returns.
    fn join_bounded(handle: std::thread::JoinHandle<()>, name: &str) {
        let deadline = std::time::Instant::now() + Duration::from_millis(500);
        while !handle.is_finished() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        if handle.is_finished() {
            let _ = handle.join();
        } else {
            crate::log::warn(&format!(
                "context worker: {name} thread slow to stop, detaching"
            ));
        }
    }

    // ---- Event thread: hooks + clipboard listener ----

    fn event_thread(
        shared: Arc<Shared>,
        tid_out: Arc<AtomicU32>,
        want_hooks: bool,
        want_clipboard: bool,
        ready_tx: Sender<(bool, bool)>,
    ) {
        use windows::Win32::System::Threading::GetCurrentThreadId;
        use windows::Win32::UI::WindowsAndMessaging::*;

        tid_out.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);

        let mut clipboard_window = windows::Win32::Foundation::HWND::default();
        let mut clipboard_ok = false;
        if want_clipboard {
            // Seed before registering: whatever is already
            // on the clipboard predates enable and must not
            // produce an event.
            shared.last_clip_seq.store(
                unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() },
                Ordering::Relaxed,
            );
            clipboard_window = unsafe { create_clipboard_window() };
            clipboard_ok = !clipboard_window.is_invalid();
        }

        let mut mouse_hook = HHOOK::default();
        let mut keyboard_hook = HHOOK::default();
        let mut hooks_ok = false;
        if want_hooks {
            let hinstance = unsafe {
                windows::Win32::System::LibraryLoader::GetModuleHandleW(None)
                    .map(|module| windows::Win32::Foundation::HINSTANCE(module.0))
                    .ok()
            };
            if let Some(hinstance) = hinstance {
                mouse_hook = unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), Some(hinstance), 0)
                        .unwrap_or_default()
                };
                keyboard_hook = unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), Some(hinstance), 0)
                        .unwrap_or_default()
                };
            }
            hooks_ok = !mouse_hook.is_invalid() && !keyboard_hook.is_invalid();
            if !hooks_ok {
                // Half-installed hooks would give a silently
                // partial feature; remove what did install.
                unsafe {
                    if !mouse_hook.is_invalid() {
                        let _ = UnhookWindowsHookEx(mouse_hook);
                    }
                    if !keyboard_hook.is_invalid() {
                        let _ = UnhookWindowsHookEx(keyboard_hook);
                    }
                }
                mouse_hook = HHOOK::default();
                keyboard_hook = HHOOK::default();
            }
        }

        let _ = ready_tx.send((hooks_ok, clipboard_ok));
        if !hooks_ok && !clipboard_ok {
            cleanup_event_thread(clipboard_window, mouse_hook, keyboard_hook);
            return;
        }

        // Blocking pump: hook callbacks and
        // WM_CLIPBOARDUPDATE are delivered here. WM_QUIT
        // (posted by shutdown) ends the loop. No polling.
        unsafe {
            let mut msg = MSG::default();
            loop {
                let result = GetMessageW(&mut msg, None, 0, 0).0;
                if result <= 0 {
                    break; // WM_QUIT (0) or error (-1)
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        cleanup_event_thread(clipboard_window, mouse_hook, keyboard_hook);
    }

    fn cleanup_event_thread(
        clipboard_window: windows::Win32::Foundation::HWND,
        mouse_hook: windows::Win32::UI::WindowsAndMessaging::HHOOK,
        keyboard_hook: windows::Win32::UI::WindowsAndMessaging::HHOOK,
    ) {
        unsafe {
            use windows::Win32::System::DataExchange::RemoveClipboardFormatListener;
            use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, UnhookWindowsHookEx};
            if !mouse_hook.is_invalid() {
                let _ = UnhookWindowsHookEx(mouse_hook);
            }
            if !keyboard_hook.is_invalid() {
                let _ = UnhookWindowsHookEx(keyboard_hook);
            }
            if !clipboard_window.is_invalid() {
                let _ = RemoveClipboardFormatListener(clipboard_window);
                let _ = DestroyWindow(clipboard_window);
            }
        }
        reset_input_state();
    }

    unsafe fn create_clipboard_window() -> windows::Win32::Foundation::HWND {
        use windows::core::w;
        use windows::Win32::Foundation::{HINSTANCE, HWND};
        use windows::Win32::System::DataExchange::AddClipboardFormatListener;
        use windows::Win32::UI::WindowsAndMessaging::*;

        let Ok(module) = windows::Win32::System::LibraryLoader::GetModuleHandleW(None) else {
            return HWND::default();
        };
        let hinstance = HINSTANCE(module.0);
        let class_name = w!("BrimContextClipboardListener");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(clipboard_wndproc),
            hInstance: hinstance,
            lpszClassName: class_name,
            ..Default::default()
        };
        // May already exist from a previous worker run with
        // the same wndproc; that is fine.
        let _ = RegisterClassW(&wc);
        match CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            w!("Brim Context Clipboard"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(hinstance),
            None,
        ) {
            Ok(hwnd) => match AddClipboardFormatListener(hwnd) {
                Ok(()) => hwnd,
                Err(e) => {
                    crate::log::warn(&format!("context clipboard listener failed: {e}"));
                    let _ = DestroyWindow(hwnd);
                    HWND::default()
                }
            },
            Err(e) => {
                crate::log::warn(&format!("context clipboard window failed: {e}"));
                HWND::default()
            }
        }
    }

    unsafe extern "system" fn clipboard_wndproc(
        hwnd: windows::Win32::Foundation::HWND,
        msg: u32,
        wparam: windows::Win32::Foundation::WPARAM,
        lparam: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        use windows::Win32::Foundation::LRESULT;
        use windows::Win32::UI::WindowsAndMessaging::{DefWindowProcW, WM_CLIPBOARDUPDATE};
        if msg == WM_CLIPBOARDUPDATE {
            if let Some(shared) = shared() {
                if !shared.stop.load(Ordering::Relaxed) {
                    let sequence =
                        windows::Win32::System::DataExchange::GetClipboardSequenceNumber();
                    // Dedupe repeat notifications for the
                    // same clipboard state. Sequence 0 means
                    // Windows cannot tell; notify anyway.
                    let previous = shared.last_clip_seq.swap(sequence, Ordering::Relaxed);
                    if sequence == 0 || sequence != previous {
                        let _ = shared.tx.try_send(ContextEvent::ClipboardChanged);
                    }
                }
            }
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    unsafe extern "system" fn mouse_hook_proc(
        code: i32,
        wparam: windows::Win32::Foundation::WPARAM,
        lparam: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        use windows::Win32::UI::WindowsAndMessaging::*;
        if code >= 0 {
            let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            // Ignore synthesized input: only the user's own
            // drags count as selection intent.
            if info.flags & 0x0000_0001 == 0 {
                match wparam.0 as u32 {
                    WM_LBUTTONDOWN => {
                        MOUSE_DOWN.store(true, Ordering::Relaxed);
                        DRAG_MOVED.store(false, Ordering::Relaxed);
                        DOWN_X.store(info.pt.x, Ordering::Relaxed);
                        DOWN_Y.store(info.pt.y, Ordering::Relaxed);
                    }
                    WM_MOUSEMOVE => {
                        if MOUSE_DOWN.load(Ordering::Relaxed) && !DRAG_MOVED.load(Ordering::Relaxed)
                        {
                            let dx = info.pt.x - DOWN_X.load(Ordering::Relaxed);
                            let dy = info.pt.y - DOWN_Y.load(Ordering::Relaxed);
                            if dx * dx + dy * dy > DRAG_THRESHOLD_PX * DRAG_THRESHOLD_PX {
                                DRAG_MOVED.store(true, Ordering::Relaxed);
                            }
                        }
                    }
                    WM_LBUTTONUP => {
                        let was_drag = MOUSE_DOWN.load(Ordering::Relaxed)
                            && DRAG_MOVED.load(Ordering::Relaxed);
                        MOUSE_DOWN.store(false, Ordering::Relaxed);
                        DRAG_MOVED.store(false, Ordering::Relaxed);
                        if was_drag {
                            trigger_selection();
                        } else {
                            // Plain click: selection likely
                            // cleared (click elsewhere).
                            trigger_cleared_check();
                        }
                    }
                    // Double-click selects a word in most apps.
                    WM_LBUTTONDBLCLK => trigger_selection(),
                    _ => {}
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    unsafe extern "system" fn keyboard_hook_proc(
        code: i32,
        wparam: windows::Win32::Foundation::WPARAM,
        lparam: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        use windows::Win32::UI::WindowsAndMessaging::*;
        if code >= 0 {
            let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            // LLKHF_INJECTED: synthesized keys are not the
            // user's selection intent.
            if info.flags.0 & 0x10 == 0 {
                let vk = info.vkCode;
                let is_shift =
                    vk == VK_SHIFT.0 as u32 || vk == VK_LSHIFT.0 as u32 || vk == VK_RSHIFT.0 as u32;
                let is_ctrl = vk == VK_CONTROL.0 as u32
                    || vk == VK_LCONTROL.0 as u32
                    || vk == VK_RCONTROL.0 as u32;
                match wparam.0 as u32 {
                    WM_KEYDOWN | WM_SYSKEYDOWN => {
                        if is_shift {
                            SHIFT_DOWN.store(true, Ordering::Relaxed);
                        } else if is_ctrl {
                            CTRL_DOWN.store(true, Ordering::Relaxed);
                        } else if !SHIFT_DOWN.load(Ordering::Relaxed)
                            && matches!(
                                vk,
                                x if x == VK_ESCAPE.0 as u32
                                    || x == VK_LEFT.0 as u32
                                    || x == VK_RIGHT.0 as u32
                                    || x == VK_UP.0 as u32
                                    || x == VK_DOWN.0 as u32
                                    || x == VK_HOME.0 as u32
                                    || x == VK_END.0 as u32
                                    || x == VK_BACK.0 as u32
                                    || x == VK_DELETE.0 as u32
                            )
                        {
                            // Caret move / Esc / edit: selection
                            // likely cleared.
                            trigger_cleared_check();
                        } else if SHIFT_DOWN.load(Ordering::Relaxed)
                            && matches!(
                                vk,
                                x if x == VK_LEFT.0 as u32
                                    || x == VK_RIGHT.0 as u32
                                    || x == VK_UP.0 as u32
                                    || x == VK_DOWN.0 as u32
                                    || x == VK_HOME.0 as u32
                                    || x == VK_END.0 as u32
                                    || x == VK_PRIOR.0 as u32
                                    || x == VK_NEXT.0 as u32
                            )
                        {
                            trigger_selection();
                        } else if CTRL_DOWN.load(Ordering::Relaxed) && vk == 0x41 {
                            // Ctrl+A (VK 'A'). Key repeat just
                            // re-triggers; debounce coalesces.
                            trigger_selection();
                        }
                    }
                    WM_KEYUP | WM_SYSKEYUP => {
                        if is_shift {
                            SHIFT_DOWN.store(false, Ordering::Relaxed);
                        } else if is_ctrl {
                            CTRL_DOWN.store(false, Ordering::Relaxed);
                        }
                    }
                    _ => {}
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }

    // ---- UIA thread: debounced selection queries ----

    fn uia_thread(
        shared: Arc<Shared>,
        trigger_rx: Receiver<Trigger>,
        debounce: Duration,
        excluded: Vec<String>,
        ready_tx: Sender<bool>,
    ) {
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        };
        use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation};

        // MTA: queries are cross-process and this thread
        // has no window; no message pump needed.
        if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
            let _ = ready_tx.send(false);
            return;
        }
        let automation: IUIAutomation =
            match unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) } {
                Ok(automation) => automation,
                Err(e) => {
                    crate::log::warn(&format!("context UIA init failed: {e}"));
                    let _ = ready_tx.send(false);
                    unsafe { CoUninitialize() };
                    return;
                }
            };
        let _ = ready_tx.send(true);

        let mut last_sent: Option<String> = None;
        while let Ok(first) = trigger_rx.recv() {
            let (mut generation, mut fast) = match first {
                Trigger::Query(g) => (g, false),
                Trigger::CheckCleared(g) => (g, true),
                Trigger::Stop => break,
            };
            // Debounce: keep waiting while newer triggers
            // arrive (drag still settling, Shift+arrow held
            // with key repeat). Only the latest generation
            // is queried.
            let mut stopped = false;
            loop {
                let wait = if fast {
                    Duration::from_millis(60)
                } else {
                    debounce
                };
                match trigger_rx.recv_timeout(wait) {
                    Ok(Trigger::Query(newer)) => {
                        generation = newer;
                        fast = false;
                    }
                    Ok(Trigger::CheckCleared(newer)) => {
                        generation = newer;
                        fast = true;
                    }
                    Ok(Trigger::Stop) => {
                        stopped = true;
                        break;
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                        stopped = true;
                        break;
                    }
                }
            }
            if stopped {
                break;
            }
            if shared.stop.load(Ordering::Relaxed)
                || generation != shared.generation.load(Ordering::Relaxed)
            {
                continue;
            }
            match unsafe { query_selection(&automation, &excluded) } {
                QueryOutcome::Selection { text, source_app } => {
                    // Re-check staleness: a newer trigger or
                    // shutdown during the cross-process
                    // query makes this result unwanted.
                    if shared.stop.load(Ordering::Relaxed)
                        || generation != shared.generation.load(Ordering::Relaxed)
                    {
                        continue;
                    }
                    if last_sent.as_deref() == Some(text.as_str()) {
                        continue; // identical consecutive selection
                    }
                    match shared.tx.try_send(ContextEvent::Selection {
                        text: text.clone(),
                        source_app,
                    }) {
                        Ok(()) => last_sent = Some(text),
                        Err(std::sync::mpsc::TrySendError::Full(_)) => {
                            // Consumer behind; drop rather
                            // than queue text. Not recorded
                            // as sent, so re-selecting the
                            // same text can emit later.
                        }
                        Err(std::sync::mpsc::TrySendError::Disconnected(_)) => break,
                    }
                }
                QueryOutcome::Empty => {
                    // Selection cleared: dismiss actions
                    // immediately (clock returns). Only emit
                    // if we had shown a selection, so plain
                    // clicks elsewhere stay silent. Blocked
                    // (password/excluded/own process, e.g.
                    // clicking the notch action itself) never
                    // emits, avoiding a dismiss race.
                    if last_sent.take().is_some() {
                        let _ = shared.tx.try_send(ContextEvent::SelectionCleared);
                    }
                }
                QueryOutcome::Blocked => {}
            }
        }
        drop(automation);
        unsafe { CoUninitialize() };
    }

    enum QueryOutcome {
        Selection {
            text: String,
            source_app: Option<String>,
        },
        /// No focused element / no TextPattern / empty or
        /// too-short selection.
        Empty,
        /// Password field, excluded app, own process, or
        /// unverifiable source while exclusions are set.
        Blocked,
    }

    unsafe fn query_selection(
        automation: &windows::Win32::UI::Accessibility::IUIAutomation,
        excluded: &[String],
    ) -> QueryOutcome {
        use windows::Win32::UI::Accessibility::*;

        let Ok(element) = automation.GetFocusedElement() else {
            return QueryOutcome::Empty;
        };
        // Fail closed: only an explicit "not a password"
        // lets us read the selection.
        match element.CurrentIsPassword() {
            Ok(is_password) if !is_password.as_bool() => {}
            _ => return QueryOutcome::Blocked,
        }
        let pid = element.CurrentProcessId().unwrap_or(0);
        if pid > 0 && pid as u32 == windows::Win32::System::Threading::GetCurrentProcessId() {
            return QueryOutcome::Blocked;
        }
        let source_app = if pid > 0 {
            process_basename(pid as u32)
        } else {
            None
        };
        match &source_app {
            Some(app) if excluded.iter().any(|name| name == &normalize_app_name(app)) => {
                return QueryOutcome::Blocked;
            }
            None if !excluded.is_empty() => return QueryOutcome::Blocked,
            _ => {}
        }

        // TextPattern first, TextPattern2 as coverage
        // fallback; both expose GetSelection ranges.
        let text = if let Ok(pattern) =
            element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        {
            pattern
                .GetSelection()
                .ok()
                .and_then(|ranges| ranges_text(&ranges))
        } else if let Ok(pattern) =
            element.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
        {
            pattern
                .GetSelection()
                .ok()
                .and_then(|ranges| ranges_text(&ranges))
        } else {
            None
        };
        let Some(text) = text else {
            return QueryOutcome::Empty;
        };
        let trimmed = text.trim();
        if trimmed.chars().count() < MIN_SELECTION_CHARS {
            return QueryOutcome::Empty;
        }
        let capped: String = trimmed.chars().take(MAX_SELECTION_CHARS).collect();
        QueryOutcome::Selection {
            text: capped,
            source_app,
        }
    }

    unsafe fn ranges_text(
        ranges: &windows::Win32::UI::Accessibility::IUIAutomationTextRangeArray,
    ) -> Option<String> {
        let count = ranges.Length().ok()?.clamp(0, 16);
        let mut parts: Vec<String> = Vec::new();
        let mut budget = MAX_SELECTION_CHARS;
        for index in 0..count {
            if budget == 0 {
                break;
            }
            let Ok(range) = ranges.GetElement(index) else {
                continue;
            };
            // Cap at the source: GetText(maxLength) avoids
            // materializing a whole-document selection.
            let Ok(text) = range.GetText(budget as i32) else {
                continue;
            };
            let text = text.to_string();
            budget = budget.saturating_sub(text.chars().count());
            if !text.is_empty() {
                parts.push(text);
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("\n"))
        }
    }

    unsafe fn process_basename(pid: u32) -> Option<String> {
        use windows::core::PWSTR;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        };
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
        if !ok || size == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..size as usize]);
        let base = path.rsplit('\\').next().unwrap_or(&path).trim();
        if base.is_empty() {
            None
        } else {
            Some(base.to_string())
        }
    }

    /// "Chrome.EXE" / "chrome" / " chrome.exe " all compare
    /// equal.
    fn normalize_app_name(name: &str) -> String {
        let base = name.rsplit(['\\', '/']).next().unwrap_or(name).trim();
        let lower = base.to_lowercase();
        lower.strip_suffix(".exe").unwrap_or(&lower).to_string()
    }
}
