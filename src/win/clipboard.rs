//! Clipboard history thread. Two sources, merged:
//!
//! 1. Capture (always works): a message-only window registered
//!    with AddClipboardFormatListener gets WM_CLIPBOARDUPDATE
//!    on EVERY copy anywhere in Windows. We read the offered
//!    formats directly (CF_UNICODETEXT, CF_HDROP files, PNG /
//!    CF_DIB image, HTML Format, Rich Text Format) and keep a
//!    persisted history (clipboard-history.json), pruned by
//!    the retention setting (default 7 days, pinned exempt).
//!    Picking an item sets the real Windows clipboard with
//!    those formats, so Windows records it in Win+V too —
//!    copies sync both ways in practice.
//! 2. WinRT history (when Windows allows it): the same store
//!    Win+V shows, so delete / clear act on Windows' list. On
//!    the user's PC this API returns AccessDenied for
//!    unpackaged apps (31 Dec 2026 test: Win+V on and working,
//!    Brim read nothing) — that is exactly why source 1
//!    exists. When denied we say so honestly: older Win+V
//!    items can't be imported, but copies from now on are
//!    recorded.
//!
//! Privacy (audit H1-H3): copies marked with the standard
//! opt-out formats (ExcludeClipboardContentFromMonitor-
//! Processing, CanIncludeInClipboardHistory DWORD 0,
//! "Clipboard Viewer Ignore") are never captured, stored, or
//! tombstoned. Enabling seeds the clipboard sequence and
//! baselines pre-existing WinRT ids without capturing
//! anything, and refresh never captures the current
//! clipboard — content copied while disabled (or before
//! Brim ran) is not seeded on enable/refresh. Deleted and
//! expired content is tombstoned hash-only, no previews.
//!
//! The pin stays Brim-local (config::ClipboardPins).
//! Disabled page = no background work: listener unregistered,
//! no capture while disabled.
#![allow(unused_imports)]
#[cfg(windows)]
use super::common::*;
use crate::state::*;
use std::sync::mpsc::{Receiver, Sender};
#[cfg(windows)]
use std::time::Duration;

const MAX_ITEMS: usize = 25;
const MAX_PREVIEW_CHARS: usize = 600;

#[cfg(windows)]
static CLIP_UPDATE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
unsafe extern "system" fn listener_wndproc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::*;
    if msg == WM_CLIPBOARDUPDATE {
        CLIP_UPDATE.store(true, std::sync::atomic::Ordering::Relaxed);
        return windows::Win32::Foundation::LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

pub fn spawn_clipboard(tx: Sender<ClipState>, rx: Receiver<ClipCmd>) {
    std::thread::spawn(move || {
        ro_init_mta();
        use std::collections::HashMap;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use windows::ApplicationModel::DataTransfer::*;
        use windows::Foundation::EventHandler;
        use windows::Win32::Foundation::*;
        use windows::Win32::System::DataExchange::*;
        use windows::Win32::UI::WindowsAndMessaging::*;

        let changed = Arc::new(AtomicBool::new(false));
        let mut enabled = false;
        let mut tokens: Vec<i64> = Vec::new();
        let mut live: HashMap<String, ClipboardHistoryItem> = HashMap::new();
        // Load + migrate + prune once at startup even if the
        // page is disabled: legacy tombstone previews are
        // dropped and expired history is removed without
        // waiting for enable. This is file maintenance only —
        // no listener, no capture while disabled.
        let mut captured: Vec<CapturedClip> = crate::config::ClipboardHistory::load();
        // Deleted-content tombstones (1 Jan 2027): delete must
        // stick even when the item is still the current
        // clipboard / still in Win+V and gets re-read.
        let mut tombstones: Vec<ClipTombstone> = crate::config::ClipboardDeleted::load();
        prune_expired_captured(&mut captured, &mut tombstones);
        if !captured.is_empty() {
            // Persist legacy timestamp stamps from load.
            crate::config::ClipboardHistory::save(&captured);
        }
        let mut winrt_items: Vec<ClipItem> = Vec::new();
        let mut winrt_diag: String;
        let mut history_enabled: bool;
        let mut listener: HWND = HWND::default();
        // Audit H3 seeding state: sequence seeded at enable,
        // WinRT ids suppressed as pre-existing/opt-out, and
        // pending suppression bookkeeping for the next
        // successful WinRT fetch.
        let mut last_seen_sequence: Option<u32> = None;
        let mut suppressed_winrt_ids: Vec<String> = Vec::new();
        let mut baseline_pending = false;
        let mut opt_out_previous_ids: Option<Vec<String>> = None;
        let mut capture_retries: u8 = 0;
        let mut last_prune = std::time::Instant::now();
        // Last published signature: identical snapshots are
        // never re-sent (a HistoryChanged burst must not flood
        // the UI channel with multi-MB image clones).
        let mut last_sig: u64 = 0;

        let register = |changed: &Arc<AtomicBool>| -> Vec<i64> {
            let mut out = Vec::new();
            let flag = changed.clone();
            let handler = EventHandler::<ClipboardHistoryChangedEventArgs>::new(move |_, _| {
                flag.store(true, Ordering::Relaxed);
                Ok(())
            });
            if let Ok(t) = Clipboard::HistoryChanged(&handler) {
                out.push(t);
            }
            let flag = changed.clone();
            let handler = EventHandler::<windows::core::IInspectable>::new(move |_, _| {
                flag.store(true, Ordering::Relaxed);
                Ok(())
            });
            if let Ok(t) = Clipboard::HistoryEnabledChanged(&handler) {
                out.push(t);
            }
            out
        };

        // Publish merged state; returns false if UI is gone.
        macro_rules! publish {
            () => {{
                let visible_winrt =
                    clip_filter_suppressed_winrt(&winrt_items, &suppressed_winrt_ids);
                let items = clip_merge_filtered(&captured, &visible_winrt, &tombstones);
                let diagnostic = if !winrt_diag.is_empty() {
                    winrt_diag.clone()
                } else if items.is_empty() {
                    "Nothing copied yet — copy anything in Windows and it will show here and in Win+V.".into()
                } else {
                    String::new()
                };
                let sig = {
                    use std::hash::{Hash, Hasher};
                    let mut h = std::collections::hash_map::DefaultHasher::new();
                    history_enabled.hash(&mut h);
                    diagnostic.hash(&mut h);
                    for i in &items {
                        i.id.hash(&mut h);
                        i.hash.hash(&mut h);
                        i.preview.hash(&mut h);
                    }
                    h.finish()
                };
                if sig == last_sig {
                    true
                } else {
                    last_sig = sig;
                    tx.send(ClipState {
                        loaded: true,
                        history_enabled,
                        items,
                        diagnostic,
                    })
                    .is_ok()
                }
            }};
        }

        loop {
            if !enabled {
                match rx.recv() {
                    Ok(ClipCmd::SetEnabled(true)) => {
                        enabled = true;
                        tokens = register(&changed);
                        captured = crate::config::ClipboardHistory::load();
                        tombstones = crate::config::ClipboardDeleted::load();
                        listener = unsafe { create_listener() };
                        // Audit H3: seed, never capture, whatever
                        // is on the clipboard right now — it may
                        // have been copied while disabled (or be
                        // an opt-out secret). Only sequence
                        // changes after this point are captures,
                        // and pre-existing WinRT ids are
                        // baselined out of the first fetch.
                        CLIP_UPDATE.store(false, Ordering::Relaxed);
                        last_seen_sequence = unsafe { clipboard_sequence() };
                        baseline_pending = true;
                        opt_out_previous_ids = None;
                        suppressed_winrt_ids.clear();
                        capture_retries = 0;
                        prune_expired_captured(&mut captured, &mut tombstones);
                        // Persist legacy timestamp stamps /
                        // pruning from load.
                        crate::config::ClipboardHistory::save(&captured);
                        last_prune = std::time::Instant::now();
                        changed.store(true, Ordering::Relaxed);
                    }
                    Ok(_) => {}
                    Err(_) => return,
                }
                continue;
            }

            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(ClipCmd::SetEnabled(false)) => {
                    enabled = false;
                    for t in tokens.drain(..) {
                        let _ = Clipboard::RemoveHistoryChanged(t);
                        let _ = Clipboard::RemoveHistoryEnabledChanged(t);
                    }
                    if !listener.is_invalid() {
                        unsafe {
                            let _ = RemoveClipboardFormatListener(listener);
                            let _ = DestroyWindow(listener);
                        }
                        listener = HWND::default();
                    }
                    live.clear();
                    // Drop seeding state; re-enable re-seeds and
                    // re-baselines, so copies made while
                    // disabled are not picked up then either.
                    CLIP_UPDATE.store(false, Ordering::Relaxed);
                    last_seen_sequence = None;
                    baseline_pending = false;
                    opt_out_previous_ids = None;
                    suppressed_winrt_ids.clear();
                    capture_retries = 0;
                    continue;
                }
                Ok(ClipCmd::SetEnabled(true)) => {}
                Ok(ClipCmd::Refresh) => {
                    // Refresh never captures the current
                    // clipboard (audit H3); genuine copies are
                    // captured by the listener event below.
                    prune_expired_captured(&mut captured, &mut tombstones);
                    last_prune = std::time::Instant::now();
                    changed.store(true, Ordering::Relaxed);
                }
                Ok(ClipCmd::Use(id)) => {
                    if let Some(hex) = id.strip_prefix("brim:") {
                        if let Some(clip) = captured
                            .iter()
                            .find(|c| format!("{:x}", c.hash()) == hex)
                            .cloned()
                        {
                            // Picking it again un-deletes it.
                            if clip_tombstone_clear_for(&mut tombstones, &clip) {
                                crate::config::ClipboardDeleted::save(&tombstones);
                            }
                            unsafe { restore_clip(&clip, listener) };
                            // Listener will re-capture it; dedupe
                            // moves it to front. Do it now too so
                            // the UI updates even if the update
                            // message is coalesced.
                            clip_capture_insert(&mut captured, clip);
                            crate::config::ClipboardHistory::save(&captured);
                        }
                    } else if let Some(item) = live.get(&id) {
                        let before = tombstones.len();
                        tombstones.retain(|t| {
                            !winrt_items
                                .iter()
                                .find(|i| i.id == id)
                                .is_some_and(|i| t.matches_item(i))
                        });
                        if tombstones.len() != before {
                            crate::config::ClipboardDeleted::save(&tombstones);
                        }
                        match Clipboard::SetHistoryItemAsContent(item) {
                            Ok(SetHistoryItemAsContentStatus::Success) => {}
                            Ok(other) => crate::log::warn(&format!(
                                "clipboard SetHistoryItemAsContent status {}",
                                other.0
                            )),
                            Err(e) => crate::log::warn(&format!("clipboard use failed: {e}")),
                        }
                    }
                    changed.store(true, Ordering::Relaxed);
                }
                Ok(ClipCmd::Delete(id)) => {
                    // Delete must sync to Windows (1 Jan 2027
                    // report: item came back because it was
                    // still in Windows clipboard/history).
                    // 1) Tombstone every identity of the item so
                    //    refresh/merge can never re-add it.
                    // 2) Delete matching WinRT history items
                    //    when the API allows it.
                    // 3) If it is the current clipboard content,
                    //    clear the clipboard so it is not
                    //    re-captured and paste no longer yields it.
                    let mut deleted: Vec<CapturedClip> = Vec::new();
                    if let Some(hex) = id.strip_prefix("brim:") {
                        if let Some(clip) = captured
                            .iter()
                            .find(|c| format!("{:x}", c.hash()) == hex)
                            .cloned()
                        {
                            clip_tombstone_add(&mut tombstones, clip.tombstone());
                            deleted.push(clip);
                        }
                        captured.retain(|c| format!("{:x}", c.hash()) != hex);
                    } else if let Some(item) = winrt_items.iter().find(|i| i.id == id).cloned() {
                        clip_tombstone_add(&mut tombstones, clip_item_tombstone(&item));
                        // Also drop any captured twin.
                        let twins: Vec<CapturedClip> = captured
                            .iter()
                            .filter(|c| {
                                tombstones
                                    .iter()
                                    .any(|t| t.matches_captured(c) && t.matches_item(&item))
                            })
                            .cloned()
                            .collect();
                        for twin in &twins {
                            clip_tombstone_add(&mut tombstones, twin.tombstone());
                        }
                        deleted.extend(twins);
                        captured.retain(|c| !clip_is_tombstoned_captured(&tombstones, c));
                    }
                    // WinRT: delete every live item matching a
                    // tombstone for this content (the captured
                    // twin's Win+V entry included).
                    let doomed: Vec<String> = winrt_items
                        .iter()
                        .filter(|i| clip_is_tombstoned_item(&tombstones, i))
                        .map(|i| i.id.clone())
                        .collect();
                    for wid in doomed {
                        if let Some(item) = live.get(&wid) {
                            if let Err(e) = Clipboard::DeleteItemFromHistory(item) {
                                crate::log::warn(&format!(
                                    "clipboard DeleteItemFromHistory failed (tombstone keeps it out of Brim): {e}"
                                ));
                            }
                        }
                    }
                    // Current clipboard still holding deleted
                    // content? Clear it. An opt-out current
                    // clipboard is never read or touched.
                    if let CaptureOutcome::Captured(current) = unsafe { capture_current(listener) }
                    {
                        let deleted_hashes: Vec<u64> = deleted.iter().map(|d| d.hash()).collect();
                        if clip_should_clear_current(&tombstones, &current, &deleted_hashes) {
                            unsafe { clear_current_clipboard(listener) };
                        }
                    }
                    crate::config::ClipboardHistory::save(&captured);
                    crate::config::ClipboardDeleted::save(&tombstones);
                    changed.store(true, Ordering::Relaxed);
                }
                Ok(ClipCmd::ClearAll) => {
                    // Tombstone everything currently shown so a
                    // refresh/merge cannot resurrect it, clear
                    // Windows history when allowed, and clear
                    // the current clipboard.
                    for clip in &captured {
                        clip_tombstone_add(&mut tombstones, clip.tombstone());
                    }
                    for item in &winrt_items {
                        clip_tombstone_add(&mut tombstones, clip_item_tombstone(item));
                    }
                    captured.clear();
                    crate::config::ClipboardHistory::save(&captured);
                    crate::config::ClipboardDeleted::save(&tombstones);
                    // Same semantics as Win+V "Clear all" when
                    // the API allows it; denied = tombstones
                    // still keep Brim empty.
                    if let Err(e) = Clipboard::ClearHistory() {
                        crate::log::warn(&format!(
                            "clipboard ClearHistory failed (tombstones keep Brim clear): {e}"
                        ));
                    }
                    if let CaptureOutcome::Captured(current) = unsafe { capture_current(listener) }
                    {
                        if clip_should_clear_current(&tombstones, &current, &[]) {
                            unsafe { clear_current_clipboard(listener) };
                        }
                    }
                    changed.store(true, Ordering::Relaxed);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            pump_messages();

            // A copy happened somewhere in Windows: capture it,
            // unless it is the seeded pre-existing content or
            // an opt-out (password-manager) copy.
            if CLIP_UPDATE.swap(false, Ordering::Relaxed) {
                let sequence = unsafe { clipboard_sequence() };
                if clip_sequence_is_new(last_seen_sequence, sequence) {
                    match unsafe { capture_current(listener) } {
                        CaptureOutcome::Captured(clip) => {
                            capture_retries = 0;
                            last_seen_sequence = sequence.or(last_seen_sequence);
                            // Genuine new copy event: re-copying
                            // deleted/expired content brings it
                            // back (clears tombstone). Our own
                            // restore also lands here, already
                            // un-tombstoned in the Use handler.
                            if clip_tombstone_clear_for(&mut tombstones, &clip) {
                                crate::config::ClipboardDeleted::save(&tombstones);
                            }
                            if clip_capture_insert(&mut captured, clip) {
                                crate::config::ClipboardHistory::save(&captured);
                            }
                            prune_expired_captured(&mut captured, &mut tombstones);
                            last_prune = std::time::Instant::now();
                            changed.store(true, Ordering::Relaxed);
                        }
                        CaptureOutcome::OptOut => {
                            capture_retries = 0;
                            last_seen_sequence = sequence.or(last_seen_sequence);
                            // Never stored/tombstoned, and any
                            // WinRT item that newly appears for
                            // this copy is suppressed from the
                            // merge (Windows normally keeps
                            // CanInclude=0 out of history, but
                            // monitor-opt-out alone may not).
                            if opt_out_previous_ids.is_none() {
                                opt_out_previous_ids =
                                    Some(winrt_items.iter().map(|i| i.id.clone()).collect());
                            }
                            changed.store(true, Ordering::Relaxed);
                        }
                        CaptureOutcome::Empty => {
                            capture_retries = 0;
                            last_seen_sequence = sequence.or(last_seen_sequence);
                            changed.store(true, Ordering::Relaxed);
                        }
                        CaptureOutcome::Unavailable => {
                            // Copying app still holds the
                            // clipboard: retry briefly instead
                            // of losing the copy (refresh no
                            // longer re-captures current content).
                            if capture_retries < 10 {
                                capture_retries += 1;
                                CLIP_UPDATE.store(true, Ordering::Relaxed);
                            } else {
                                capture_retries = 0;
                                last_seen_sequence = sequence.or(last_seen_sequence);
                                changed.store(true, Ordering::Relaxed);
                            }
                        }
                    }
                } else {
                    // Seeded/already-processed sequence: not a
                    // new copy, capture nothing.
                    changed.store(true, Ordering::Relaxed);
                }
            }

            // Retention also expires while Brim stays open and
            // picks up a Settings change within a minute.
            if last_prune.elapsed() >= Duration::from_secs(60) {
                last_prune = std::time::Instant::now();
                if prune_expired_captured(&mut captured, &mut tombstones) {
                    changed.store(true, Ordering::Relaxed);
                }
            }

            if changed.swap(false, Ordering::Relaxed) {
                let fetched = fetch_history();
                if fetched.ok {
                    if baseline_pending {
                        // First successful fetch after enable:
                        // everything already in Win+V predates
                        // enable (or was copied while disabled)
                        // and is not seeded into Brim.
                        clip_suppress_new_winrt_ids(&mut suppressed_winrt_ids, &[], &fetched.items);
                        baseline_pending = false;
                    }
                    if let Some(previous_ids) = opt_out_previous_ids.take() {
                        clip_suppress_new_winrt_ids(
                            &mut suppressed_winrt_ids,
                            &previous_ids,
                            &fetched.items,
                        );
                    }
                }
                live = fetched.live;
                winrt_items = fetched.items;
                winrt_diag = fetched.diagnostic;
                history_enabled = fetched.history_enabled;
                if !publish!() {
                    return;
                }
            }
        }
    });
}

#[cfg(windows)]
unsafe fn create_listener() -> windows::Win32::Foundation::HWND {
    use windows::core::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    let Ok(hmodule) = windows::Win32::System::LibraryLoader::GetModuleHandleW(None) else {
        return HWND::default();
    };
    let hinstance: HINSTANCE = hmodule.into();
    let class_name = w!("BrimClipboardListener");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(listener_wndproc),
        hInstance: hinstance,
        lpszClassName: class_name,
        ..Default::default()
    };
    let _ = RegisterClassW(&wc);
    match CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class_name,
        w!("Brim Clipboard"),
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
        Ok(hwnd) => {
            if let Err(e) = AddClipboardFormatListener(hwnd) {
                crate::log::warn(&format!("clipboard listener failed: {e}"));
            }
            hwnd
        }
        Err(e) => {
            crate::log::warn(&format!("clipboard listener window failed: {e}"));
            HWND::default()
        }
    }
}

/// Prune captured history past the retention setting,
/// tombstoning (hash-only) what expired so a WinRT twin
/// cannot resurrect it. Returns true if anything expired.
/// Reads retention + pins fresh so Settings/pin changes are
/// honoured without new worker commands.
#[cfg(windows)]
fn prune_expired_captured(
    captured: &mut Vec<CapturedClip>,
    tombstones: &mut Vec<ClipTombstone>,
) -> bool {
    let pins = crate::config::ClipboardPins::load().keys;
    let removed = clip_prune_expired(
        captured,
        now_unix(),
        crate::config::clipboard_retention_days(),
        &pins,
    );
    if removed.is_empty() {
        return false;
    }
    for clip in &removed {
        clip_tombstone_add(tombstones, clip.tombstone());
    }
    crate::config::ClipboardHistory::save(captured);
    crate::config::ClipboardDeleted::save(tombstones);
    true
}

/// Current clipboard sequence number, None when Windows
/// reports 0 (unknown). Seeded at enable (audit H3).
#[cfg(windows)]
unsafe fn clipboard_sequence() -> Option<u32> {
    use windows::Win32::System::DataExchange::GetClipboardSequenceNumber;
    match GetClipboardSequenceNumber() {
        0 => None,
        n => Some(n),
    }
}

/// Result of reading the current clipboard. OptOut content
/// is detected before any restorable format is read and is
/// never stored or tombstoned (audit H1).
#[cfg(windows)]
enum CaptureOutcome {
    Captured(CapturedClip),
    OptOut,
    Empty,
    /// OpenClipboard failed after retries (copying app still
    /// holds it); the caller may retry briefly.
    Unavailable,
}

/// Opt-out check; caller must hold the clipboard open.
/// Presence formats opt out by being listed;
/// CanIncludeInClipboardHistory opts out as DWORD 0, and a
/// present-but-unreadable value fails closed as Some(0).
#[cfg(windows)]
unsafe fn clipboard_is_opt_out() -> bool {
    use windows::core::*;
    use windows::Win32::System::DataExchange::*;
    let present = |name: PCWSTR| {
        let fmt = RegisterClipboardFormatW(name);
        fmt != 0 && IsClipboardFormatAvailable(fmt).is_ok()
    };
    let exclude = present(w!("ExcludeClipboardContentFromMonitorProcessing"));
    let viewer_ignore = present(w!("Clipboard Viewer Ignore"));
    let can_include = {
        let fmt = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if fmt == 0 || IsClipboardFormatAvailable(fmt).is_err() {
            None
        } else {
            match read_global(fmt, 64) {
                Some(bytes) if bytes.len() >= 4 => {
                    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
                }
                _ => Some(0),
            }
        }
    };
    clip_is_opt_out(exclude, viewer_ignore, can_include)
}

/// Empty the current Windows clipboard (delete/clear sync):
/// deleted content must not remain pasteable or be
/// re-captured on the next refresh.
#[cfg(windows)]
unsafe fn clear_current_clipboard(owner: windows::Win32::Foundation::HWND) {
    use windows::Win32::System::DataExchange::*;
    for _ in 0..10 {
        if OpenClipboard(if owner.is_invalid() {
            None
        } else {
            Some(owner)
        })
        .is_ok()
        {
            let _ = EmptyClipboard();
            let _ = CloseClipboard();
            return;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    crate::log::warn("clipboard clear: OpenClipboard failed");
}

/// Read every restorable format currently on the clipboard,
/// unless it carries an opt-out format (checked first, before
/// any content format is read). Retries briefly: the copying
/// app may still hold it open.
#[cfg(windows)]
unsafe fn capture_current(owner: windows::Win32::Foundation::HWND) -> CaptureOutcome {
    use windows::core::*;
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Ole::*;
    use windows::Win32::UI::Shell::*;

    let mut opened = false;
    for _ in 0..10 {
        if OpenClipboard(if owner.is_invalid() {
            None
        } else {
            Some(owner)
        })
        .is_ok()
        {
            opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    if !opened {
        return CaptureOutcome::Unavailable;
    }
    if clipboard_is_opt_out() {
        let _ = CloseClipboard();
        return CaptureOutcome::OptOut;
    }
    let mut clip = CapturedClip {
        captured_unix: now_unix(),
        ..Default::default()
    };

    // Files (Explorer copy).
    if IsClipboardFormatAvailable(CF_HDROP.0 as u32).is_ok() {
        if let Ok(handle) = GetClipboardData(CF_HDROP.0 as u32) {
            let hdrop = HDROP(handle.0);
            let count = DragQueryFileW(hdrop, 0xFFFF_FFFF, None).min(100);
            for i in 0..count {
                let len = DragQueryFileW(hdrop, i, None);
                if len == 0 || len > 4096 {
                    continue;
                }
                let mut buf = vec![0u16; len as usize + 1];
                let got = DragQueryFileW(hdrop, i, Some(&mut buf));
                if got > 0 {
                    clip.files
                        .push(String::from_utf16_lossy(&buf[..got as usize]));
                }
            }
        }
    }
    // Image: PNG format first (exact bytes), else CF_DIB(V5).
    let png_fmt = RegisterClipboardFormatW(w!("PNG"));
    if png_fmt != 0 {
        if let Some(bytes) = read_global(png_fmt, 8_000_000) {
            if bytes.starts_with(&[137, 80, 78, 71]) {
                clip.image_png = Some(bytes);
            }
        }
    }
    if clip.image_png.is_none() {
        for fmt in [CF_DIBV5.0 as u32, CF_DIB.0 as u32] {
            if let Some(dib) = read_global(fmt, 64_000_000) {
                if let Some(png) = dib_to_png(&dib) {
                    clip.image_png = Some(png);
                    break;
                }
            }
        }
    }
    // Text.
    if let Some(bytes) = read_global(CF_UNICODETEXT.0 as u32, 4_000_000) {
        let units: Vec<u16> = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&u| u != 0)
            .take(200_000)
            .collect();
        let text = String::from_utf16_lossy(&units);
        if !text.trim().is_empty() {
            clip.text = Some(text);
        }
    }
    // Rich payloads, restored verbatim.
    let html_fmt = RegisterClipboardFormatW(w!("HTML Format"));
    if html_fmt != 0 {
        clip.html = read_global(html_fmt, 1_000_000);
    }
    let rtf_fmt = RegisterClipboardFormatW(w!("Rich Text Format"));
    if rtf_fmt != 0 {
        clip.rtf = read_global(rtf_fmt, 1_000_000);
    }
    let _ = CloseClipboard();
    if clip.is_empty() {
        CaptureOutcome::Empty
    } else {
        CaptureOutcome::Captured(clip)
    }
}

#[cfg(windows)]
unsafe fn read_global(format: u32, cap: usize) -> Option<Vec<u8>> {
    use windows::Win32::Foundation::*;
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    if IsClipboardFormatAvailable(format).is_err() {
        return None;
    }
    let handle = GetClipboardData(format).ok()?;
    let hglobal = HGLOBAL(handle.0);
    let size = GlobalSize(hglobal);
    if size == 0 || size > cap {
        return None;
    }
    let ptr = GlobalLock(hglobal) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
    let _ = GlobalUnlock(hglobal);
    Some(bytes)
}

/// Put a captured entry back on the real Windows clipboard
/// with all its formats; Windows records it in Win+V.
#[cfg(windows)]
unsafe fn restore_clip(clip: &CapturedClip, owner: windows::Win32::Foundation::HWND) {
    use windows::core::*;
    use windows::Win32::Foundation::*;
    use windows::Win32::System::DataExchange::*;
    use windows::Win32::System::Memory::*;
    use windows::Win32::System::Ole::*;
    use windows::Win32::UI::Shell::*;

    let mut opened = false;
    for _ in 0..10 {
        if OpenClipboard(if owner.is_invalid() {
            None
        } else {
            Some(owner)
        })
        .is_ok()
        {
            opened = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    if !opened {
        crate::log::warn("clipboard restore: OpenClipboard failed");
        return;
    }
    let _ = EmptyClipboard();
    let set = |format: u32, bytes: &[u8]| {
        if let Ok(hglobal) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) {
            let ptr = GlobalLock(hglobal) as *mut u8;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                let _ = GlobalUnlock(hglobal);
                // On success the system owns the handle.
                if SetClipboardData(format, Some(HANDLE(hglobal.0))).is_err() {
                    let _ = GlobalFree(Some(hglobal));
                }
            } else {
                let _ = GlobalFree(Some(hglobal));
            }
        }
    };
    if let Some(text) = &clip.text {
        let mut bytes: Vec<u8> = text
            .encode_utf16()
            .chain([0])
            .flat_map(|u| u.to_le_bytes())
            .collect();
        set(CF_UNICODETEXT.0 as u32, &bytes);
        bytes.clear();
    }
    if let Some(html) = &clip.html {
        let fmt = RegisterClipboardFormatW(w!("HTML Format"));
        if fmt != 0 {
            set(fmt, html);
        }
    }
    if let Some(rtf) = &clip.rtf {
        let fmt = RegisterClipboardFormatW(w!("Rich Text Format"));
        if fmt != 0 {
            set(fmt, rtf);
        }
    }
    if let Some(png) = &clip.image_png {
        let fmt = RegisterClipboardFormatW(w!("PNG"));
        if fmt != 0 {
            set(fmt, png);
        }
        if let Some(dib) = png_to_dib(png) {
            set(CF_DIB.0 as u32, &dib);
        }
    }
    if !clip.files.is_empty() {
        // DROPFILES header + double-null-terminated UTF-16 paths.
        let mut bytes = Vec::new();
        let header = DROPFILES {
            pFiles: std::mem::size_of::<DROPFILES>() as u32,
            pt: POINT { x: 0, y: 0 },
            fNC: BOOL(0),
            fWide: BOOL(1),
        };
        bytes.extend_from_slice(std::slice::from_raw_parts(
            &header as *const DROPFILES as *const u8,
            std::mem::size_of::<DROPFILES>(),
        ));
        for f in &clip.files {
            for u in f.encode_utf16().chain([0]) {
                bytes.extend_from_slice(&u.to_le_bytes());
            }
        }
        bytes.extend_from_slice(&[0, 0]);
        set(CF_HDROP.0 as u32, &bytes);
    }
    let _ = CloseClipboard();
}

/// CF_DIB / CF_DIBV5 bytes -> PNG (24/32bpp BI_RGB, the
/// formats screenshot tools and browsers actually offer).
#[cfg(windows)]
fn dib_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }
    let u32at =
        |o: usize| -> Option<u32> { Some(u32::from_le_bytes(dib.get(o..o + 4)?.try_into().ok()?)) };
    let i32at =
        |o: usize| -> Option<i32> { Some(i32::from_le_bytes(dib.get(o..o + 4)?.try_into().ok()?)) };
    let header_size = u32at(0)? as usize;
    if header_size < 40 || dib.len() < header_size {
        return None;
    }
    let width = i32at(4)?;
    let height_signed = i32at(8)?;
    let planes = u16::from_le_bytes(dib[12..14].try_into().ok()?);
    let bpp = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let compression = u32at(16)?;
    if planes != 1 || width <= 0 || width > 8192 || height_signed == 0 || height_signed.abs() > 8192
    {
        return None;
    }
    if bpp != 24 && bpp != 32 {
        return None;
    }
    if compression != 0 && compression != 3 {
        return None; // BI_RGB / BI_BITFIELDS only
    }
    let top_down = height_signed < 0;
    let height = height_signed.unsigned_abs();
    let mut offset = header_size;
    if compression == 3 && header_size == 40 {
        offset += 12; // channel masks follow a plain header
    }
    let stride = (width as usize * bpp as usize).div_ceil(32) * 4;
    if dib.len() < offset + stride * height as usize {
        return None;
    }
    let bytes_pp = (bpp / 8) as usize;
    let mut rgba = vec![0u8; width as usize * height as usize * 4];
    let mut any_alpha = false;
    for row in 0..height as usize {
        let src_row = if top_down {
            row
        } else {
            height as usize - 1 - row
        };
        for col in 0..width as usize {
            let s = offset + src_row * stride + col * bytes_pp;
            let d = (row * width as usize + col) * 4;
            rgba[d] = dib[s + 2];
            rgba[d + 1] = dib[s + 1];
            rgba[d + 2] = dib[s];
            let a = if bpp == 32 { dib[s + 3] } else { 255 };
            if a != 0 {
                any_alpha = true;
            }
            rgba[d + 3] = a;
        }
    }
    if bpp == 32 && !any_alpha {
        // Many apps leave alpha zeroed; treat as opaque.
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
    encode_png(width as u32, height, &rgba)
}

#[cfg(windows)]
fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    use image::ImageEncoder;
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .ok()?;
    Some(out)
}

/// PNG bytes -> CF_DIB (32bpp bottom-up BGRA) for restore.
#[cfg(windows)]
fn png_to_dib(png: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return None;
    }
    let mut dib = Vec::with_capacity(40 + (width * height * 4) as usize);
    let push32 = |dib: &mut Vec<u8>, v: u32| dib.extend_from_slice(&v.to_le_bytes());
    push32(&mut dib, 40);
    push32(&mut dib, width);
    push32(&mut dib, height);
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    push32(&mut dib, 0); // BI_RGB
    push32(&mut dib, width * height * 4);
    push32(&mut dib, 2835);
    push32(&mut dib, 2835);
    push32(&mut dib, 0);
    push32(&mut dib, 0);
    for row in (0..height).rev() {
        for col in 0..width {
            let px = img.get_pixel(col, row).0;
            dib.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
    Some(dib)
}

#[cfg(windows)]
struct Fetched {
    /// True only when the WinRT history list was actually
    /// read; baseline/opt-out suppression waits for this so a
    /// denied fetch cannot consume it with an empty list.
    ok: bool,
    items: Vec<ClipItem>,
    live: std::collections::HashMap<
        String,
        windows::ApplicationModel::DataTransfer::ClipboardHistoryItem,
    >,
    diagnostic: String,
    history_enabled: bool,
}

#[cfg(windows)]
fn fetch_history() -> Fetched {
    use std::collections::HashMap;
    use windows::ApplicationModel::DataTransfer::*;

    let denied = |history_enabled: bool, diagnostic: String| Fetched {
        ok: false,
        items: Vec::new(),
        live: HashMap::new(),
        diagnostic,
        history_enabled,
    };
    let history_enabled = Clipboard::IsHistoryEnabled().unwrap_or(false);
    let result = match Clipboard::GetHistoryItemsAsync()
        .map_err(|e| format!("{e}"))
        .and_then(|op| wait_async(&op, Duration::from_secs(3)))
    {
        Ok(r) => r,
        Err(e) => {
            crate::log::warn(&format!("clipboard GetHistoryItemsAsync failed: {e}"));
            return denied(true, capture_only_note());
        }
    };
    match result.Status() {
        Ok(ClipboardHistoryItemsResultStatus::Success) => {}
        Ok(ClipboardHistoryItemsResultStatus::ClipboardHistoryDisabled) => {
            return denied(
                false,
                "Win+V history is off in Windows, but Brim still records copies itself. Turn Win+V on in Settings → System → Clipboard to sync both.".into(),
            );
        }
        Ok(ClipboardHistoryItemsResultStatus::AccessDenied) => {
            // The user's exact case: Win+V works, Windows
            // still denies the history API to Brim.
            return denied(history_enabled, capture_only_note());
        }
        _ => return denied(history_enabled, capture_only_note()),
    }

    let mut live = HashMap::new();
    let mut items = Vec::new();
    if let Ok(view) = result.Items() {
        let count = view.Size().unwrap_or(0).min(MAX_ITEMS as u32);
        for i in 0..count {
            let Ok(item) = view.GetAt(i) else { continue };
            let id = item
                .Id()
                .map(|h| h.to_string())
                .unwrap_or_else(|_| format!("item-{i}"));
            // describe returns None for opt-out items: they
            // are not shown, stored, or tombstoned.
            let Some((kind, preview, hash, image_png)) = describe(&item) else {
                continue;
            };
            items.push(ClipItem {
                id: id.clone(),
                kind,
                preview,
                hash,
                image_png,
            });
            live.insert(id, item);
        }
    }
    Fetched {
        ok: true,
        items,
        live,
        diagnostic: String::new(),
        history_enabled,
    }
}

fn capture_only_note() -> String {
    "Windows won't let Brim read Win+V directly, so Brim records copies itself — text, images and files show here, and Win+V records them too. Copies marked private by password managers are never recorded, and items copied before enabling can't be imported.".into()
}

/// Preview + full-content hash for one WinRT history item,
/// or None when the item carries a presence opt-out format
/// (checked before any content is read; whether Windows
/// preserves these formats in history items is unverified,
/// so the worker also suppresses ids appearing alongside an
/// opt-out copy). CanIncludeInClipboardHistory is not
/// checked here: presence alone does not reveal its DWORD,
/// and Windows keeps DWORD-0 items out of history itself.
#[cfg(windows)]
fn describe(
    item: &windows::ApplicationModel::DataTransfer::ClipboardHistoryItem,
) -> Option<(ClipKind, String, u64, Option<Vec<u8>>)> {
    use windows::ApplicationModel::DataTransfer::*;
    let Ok(content) = item.Content() else {
        return Some((ClipKind::Other, "Clipboard item".into(), 0, None));
    };
    let has_format = |name: &str| {
        content
            .Contains(&windows::core::HSTRING::from(name))
            .unwrap_or(false)
    };
    if has_format("ExcludeClipboardContentFromMonitorProcessing")
        || has_format("Clipboard Viewer Ignore")
    {
        return None;
    }
    let has = |fmt: windows::core::Result<windows::core::HSTRING>| -> bool {
        fmt.and_then(|f| content.Contains(&f)).unwrap_or(false)
    };
    if has(StandardDataFormats::StorageItems()) {
        if let Ok(op) = content.GetStorageItemsAsync() {
            if let Ok(files) = wait_async(&op, Duration::from_secs(2)) {
                let mut names = Vec::new();
                let mut paths = Vec::new();
                for i in 0..files.Size().unwrap_or(0).min(100) {
                    if let Ok(f) = files.GetAt(i) {
                        if let Ok(name) = f.Name() {
                            names.push(name.to_string());
                        }
                        if let Ok(path) = f.Path() {
                            paths.push(path.to_string());
                        }
                    }
                }
                if !names.is_empty() {
                    let hash = crate::state::art_hash(paths.join("\n").as_bytes());
                    return Some((ClipKind::Files, names.join("\n"), hash, None));
                }
            }
        }
        return Some((ClipKind::Files, "Files".into(), 0, None));
    }
    if has(StandardDataFormats::Bitmap()) {
        let png = content
            .GetBitmapAsync()
            .ok()
            .and_then(|op| wait_async(&op, Duration::from_secs(2)).ok())
            .and_then(|reference| {
                windows::core::Interface::cast::<
                    windows::Storage::Streams::IRandomAccessStreamReference,
                >(&reference)
                .ok()
            })
            .and_then(|reference| read_thumbnail(&reference));
        let hash = png.as_deref().map(crate::state::art_hash).unwrap_or(0);
        return Some((ClipKind::Image, "Image".into(), hash, png));
    }
    if has(StandardDataFormats::Text()) {
        if let Ok(op) = content.GetTextAsync() {
            if let Ok(text) = wait_async(&op, Duration::from_secs(2)) {
                let text = text.to_string();
                if !text.trim().is_empty() {
                    let hash = crate::state::art_hash(text.as_bytes());
                    let preview: String = text.chars().take(MAX_PREVIEW_CHARS).collect();
                    return Some((ClipKind::Text, preview, hash, None));
                }
            }
        }
    }
    if has(StandardDataFormats::WebLink()) || has(StandardDataFormats::ApplicationLink()) {
        return Some((ClipKind::Other, "Link".into(), 0, None));
    }
    Some((ClipKind::Other, "Clipboard item".into(), 0, None))
}
