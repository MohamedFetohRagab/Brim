//! GSMTC media sessions: ranking, commands, album-art thumbnail fetch.
#![allow(unused_imports)]
#[cfg(windows)]
use super::common::*;
use crate::state::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
#[cfg(windows)]
use std::time::Duration;
#[cfg(windows)]
use windows::core::*;
#[cfg(windows)]
use windows::Win32::Foundation::*;
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::*;

/// state::session_score). No AUMID dedupe: one app can own
/// several sessions (browser windows, Electron players like
/// Anghami) and the playing one is not always the first.
/// Display, art and commands all use this same order, so
/// what you see is what the buttons control.
fn ordered_sessions(
    manager: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager,
) -> Vec<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    use windows::Media::Control::*;
    let current_id = manager
        .GetCurrentSession()
        .and_then(|s| s.SourceAppUserModelId())
        .map(|s| s.to_string())
        .unwrap_or_default();
    let mut scored: Vec<(i32, usize, GlobalSystemMediaTransportControlsSession)> = Vec::new();
    if let Ok(list) = manager.GetSessions() {
        for (i, sess) in list.into_iter().take(10).enumerate() {
            let status = sess
                .GetPlaybackInfo()
                .and_then(|info| info.PlaybackStatus())
                .ok();
            let playing =
                status == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
            let paused =
                status == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused);
            let has_timeline = sess
                .GetTimelineProperties()
                .map(|t| {
                    let end = t.EndTime().map(|v| v.Duration).unwrap_or(0);
                    let start = t.StartTime().map(|v| v.Duration).unwrap_or(0);
                    end > start
                })
                .unwrap_or(false);
            // Metadata check only when it can change the
            // ranking (playing/paused sessions).
            let has_metadata = if playing || paused {
                sess.TryGetMediaPropertiesAsync()
                    .ok()
                    .and_then(|op| wait_async(&op, Duration::from_millis(500)).ok())
                    .map(|props| {
                        !props
                            .Title()
                            .map(|v| v.to_string())
                            .unwrap_or_default()
                            .trim()
                            .is_empty()
                            || !props
                                .Artist()
                                .map(|v| v.to_string())
                                .unwrap_or_default()
                                .trim()
                                .is_empty()
                    })
                    .unwrap_or(false)
            } else {
                false
            };
            let is_current = !current_id.is_empty()
                && sess
                    .SourceAppUserModelId()
                    .map(|v| v.to_string())
                    .unwrap_or_default()
                    == current_id;
            let score = session_score(playing, paused, has_metadata, has_timeline, is_current);
            scored.push((score, i, sess));
        }
    }
    // Highest score first; original order breaks ties.
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, _, sess)| sess).collect()
}

// ---------- Media (any app) ----------
// Disabled Music page = no work (audit): app.rs mirrors
// cfg.show_music here (same gate pattern as win/system.rs).
// The collapsed pill/volume peek also only consume media
// state when the Music page is enabled (peek_allowed), so
// gating on show_music alone loses nothing. While disabled
// the worker parks on the command channel: no GSMTC session
// queries, no snapshots, commands dropped. Default off so
// nothing polls before app.rs applies the saved config.
static MEDIA_ENABLED: AtomicBool = AtomicBool::new(false);

pub fn set_media_enabled(enabled: bool) {
    MEDIA_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn spawn_media(tx: SyncSender<MediaState>, rx: Receiver<MediaCmd>) {
    crate::log::info("media worker starting");
    std::thread::spawn(move || {
        let reason = media_worker(tx, rx);
        crate::log::warn(&format!("media worker exiting: {reason}"));
    });
}

fn media_worker(tx: SyncSender<MediaState>, rx: Receiver<MediaCmd>) -> &'static str {
    ro_init_mta();
    use windows::Media::Control::*;
    // Created lazily on first enable: a disabled page
    // must not even request the GSMTC manager.
    let mut manager: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
    let mut manager_fail_logged = false;
    let mut was_enabled = false;
    let mut art = ArtTracker::default();
    // Shared art bytes: snapshots clone the Arc, never the
    // PNG. The payload is included only in the first
    // delivered snapshot carrying a new revision (H5/H8);
    // `sent_revision` advances only on actual delivery, so
    // a snapshot dropped on a full channel is retried.
    let mut last_thumb: Option<std::sync::Arc<[u8]>> = None;
    let mut sent_revision: u64 = 0;
    let mut manager_retry_delay = Duration::from_secs(1);
    // Worker-health log throttles (H9).
    let mut props_fail_log: Option<std::time::Instant> = None;
    let mut cmd_fail_log: Option<std::time::Instant> = None;
    let mut drop_log: Option<std::time::Instant> = None;
    let mut dropped_snapshots: u64 = 0;
    let clock = std::time::Instant::now();
    loop {
        if !MEDIA_ENABLED.load(Ordering::Relaxed) {
            if was_enabled {
                was_enabled = false;
                art.clear();
                last_thumb = None;
                sent_revision = 0;
                crate::log::info("media worker disabled; polling stopped");
            }
            match rx.recv_timeout(Duration::from_millis(250)) {
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return "command channel closed";
                }
                // Commands for a disabled page are dropped.
                _ => continue,
            }
        }
        if !was_enabled {
            was_enabled = true;
            crate::log::info("media worker enabled");
        }
        if manager.is_none() {
            let requested = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                .map_err(|e| format!("{e}"))
                .and_then(|op| wait_async(&op, Duration::from_secs(5)));
            match requested {
                Ok(m) => {
                    if manager_fail_logged {
                        crate::log::info("media session manager recovered");
                        manager_fail_logged = false;
                    }
                    manager_retry_delay = Duration::from_secs(1);
                    manager = Some(m);
                }
                Err(e) => {
                    // Initial failure used to kill the
                    // thread silently; log it and retry
                    // while enabled instead of dying.
                    if !manager_fail_logged {
                        crate::log::error(&format!(
                            "media session manager request failed: {e}; retrying with backoff"
                        ));
                        manager_fail_logged = true;
                    }
                    // Back off 1s -> 30s instead of
                    // re-requesting every second forever,
                    // but wake in slices so disabling the
                    // page / closing the channel is prompt.
                    let deadline = std::time::Instant::now() + manager_retry_delay;
                    manager_retry_delay = (manager_retry_delay * 2).min(Duration::from_secs(30));
                    loop {
                        if !MEDIA_ENABLED.load(Ordering::Relaxed)
                            || std::time::Instant::now() >= deadline
                        {
                            break;
                        }
                        if let Err(std::sync::mpsc::RecvTimeoutError::Disconnected) =
                            rx.recv_timeout(Duration::from_millis(250))
                        {
                            return "command channel closed";
                        }
                    }
                    continue;
                }
            }
        }
        let Some(manager) = manager.as_ref() else {
            continue;
        };
        match rx.recv_timeout(Duration::from_millis(250)) {
            Ok(cmd) => {
                // v20: order sessions playing-first (current
                // session first among equals) so commands
                // and display target the same session even
                // when a paused app lingers in the list.
                let sessions = ordered_sessions(manager);
                match cmd {
                    MediaCmd::Next | MediaCmd::Previous => {
                        let next = matches!(cmd, MediaCmd::Next);
                        let accepted = sessions.iter().any(|session| {
                            let op = if next {
                                session.TrySkipNextAsync()
                            } else {
                                session.TrySkipPreviousAsync()
                            };
                            op.ok()
                                .and_then(|op| wait_async(&op, Duration::from_secs(2)).ok())
                                .unwrap_or(false)
                        });
                        if !accepted {
                            if log_due(&mut cmd_fail_log, Duration::from_secs(30)) {
                                crate::log::warn(
                                    "media skip not accepted by any session; falling back to media key",
                                );
                            }
                            send_media_key(if next { 0xB0 } else { 0xB1 });
                        }
                    }
                    MediaCmd::PlayPause | MediaCmd::Seek(_) => {
                        let mut done = false;
                        for session in &sessions {
                            if done {
                                break;
                            }
                            done = match cmd {
                                MediaCmd::PlayPause => {
                                    let playing = session
                                            .GetPlaybackInfo()
                                            .and_then(|i| i.PlaybackStatus())
                                            .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
                                    match playing {
                                        Ok(true) => session.TryPauseAsync(),
                                        Ok(false) => session.TryPlayAsync(),
                                        Err(_) => continue,
                                    }
                                    .ok()
                                    .and_then(|op| wait_async(&op, Duration::from_secs(2)).ok())
                                    .unwrap_or(false)
                                }
                                MediaCmd::Seek(secs) => {
                                    let start = session
                                        .GetTimelineProperties()
                                        .and_then(|t| t.StartTime())
                                        .map(|t| t.Duration)
                                        .unwrap_or(0);
                                    let mut target = start + (secs * 10_000_000.0) as i64;
                                    if let Ok(tl) = session.GetTimelineProperties() {
                                        if let Ok(min) = tl.MinSeekTime() {
                                            target = target.max(min.Duration);
                                        }
                                        if let Ok(max) = tl.MaxSeekTime() {
                                            if max.Duration > 0 {
                                                target = target.min(max.Duration);
                                            }
                                        }
                                    }
                                    session
                                        .TryChangePlaybackPositionAsync(target)
                                        .ok()
                                        .and_then(|op| wait_async(&op, Duration::from_secs(2)).ok())
                                        .unwrap_or(false)
                                }
                                _ => unreachable!(),
                            };
                        }
                        if !done && log_due(&mut cmd_fail_log, Duration::from_secs(30)) {
                            crate::log::warn("media command not accepted by any session");
                        }
                    }
                }
                // v14: fall through to an immediate state
                // poll. The old `continue` starved state
                // updates during drag-seek commands, so
                // the bar/times froze then jumped.
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return "command channel closed";
            }
            Err(_) => {}
        }
        let mut st = MediaState::default();
        // v20 session selection: prefer a PLAYING session
        // (the current one if it is playing); fall back to
        // the current session, then any session. Display,
        // art and controls must all come from this one
        // session — mixing a paused app's session with the
        // playing app's is how title/art can disagree.
        let session = ordered_sessions(manager).into_iter().next();
        if let Some(session) = session {
            st.has_session = true;
            let raw_id = session
                .SourceAppUserModelId()
                .map(|s| s.to_string())
                .unwrap_or_default();
            st.source_app = friendly_app(&raw_id);
            // Playing state first: timeline Position is the
            // position AS OF LastUpdatedTime, and browsers
            // update it rarely — using it raw made the seek
            // bar lag the song by tens of seconds (user
            // 28 Dec: song at 1:00, bar at 0:30). Age it by
            // wall-clock time since LastUpdatedTime.
            if let Ok(info) = session.GetPlaybackInfo() {
                st.seek_enabled = info
                    .Controls()
                    .and_then(|c| c.IsPlaybackPositionEnabled())
                    .unwrap_or(false);
                if let Ok(s) = info.PlaybackStatus() {
                    st.playing =
                        s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
                }
            }
            if let Ok(timeline) = session.GetTimelineProperties() {
                let mut pos = timeline
                    .Position()
                    .map(|t| t.Duration as f64 / 1e7)
                    .unwrap_or(0.0);
                if st.playing {
                    if let Ok(updated) = timeline.LastUpdatedTime() {
                        // DateTime.UniversalTime: 100ns ticks
                        // since 1601-01-01 UTC.
                        let now_ticks = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| {
                                (d.as_secs() + 11_644_473_600) * 10_000_000
                                    + u64::from(d.subsec_nanos()) / 100
                            })
                            .unwrap_or(0) as i64;
                        let age = (now_ticks - updated.UniversalTime) as f64 / 1e7;
                        if (0.0..=3600.0).contains(&age) {
                            pos += age;
                        }
                    }
                }
                let end = timeline
                    .EndTime()
                    .map(|t| t.Duration as f64 / 1e7)
                    .unwrap_or(0.0);
                let start = timeline
                    .StartTime()
                    .map(|t| t.Duration as f64 / 1e7)
                    .unwrap_or(0.0);
                if end > start {
                    st.duration_secs = end - start;
                    st.position_secs = (pos - start).clamp(0.0, st.duration_secs);
                }
            }
            let props_result = session
                .TryGetMediaPropertiesAsync()
                .map_err(|e| format!("{e}"))
                .and_then(|op| wait_async(&op, Duration::from_secs(2)));
            match props_result {
                Ok(props) => {
                    st.title = props.Title().map(|s| s.to_string()).unwrap_or_default();
                    st.artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
                    let album = props
                        .AlbumTitle()
                        .map(|v| v.to_string())
                        .unwrap_or_default();
                    st.album = album.clone();
                    // Raw AUMID in the key (not the friendly
                    // name): two browser profiles/apps that map
                    // to the same friendly name must not share
                    // a track identity.
                    let key = format!("{}|{}|{}|{}", raw_id, st.title, st.artist, album);
                    let now = clock.elapsed().as_secs_f64();
                    if art.observe(&key, now) {
                        last_thumb = None;
                        sent_revision = 0;
                    }
                    if art.fetch_due(now) {
                        let generation = art.generation;
                        art.mark_fetch(now);
                        let fetched = props
                            .Thumbnail()
                            .ok()
                            .and_then(|t| read_thumbnail(&t))
                            .filter(|bytes| image::load_from_memory(bytes).is_ok());
                        if let Some(bytes) = fetched {
                            // Re-read properties AFTER the fetch:
                            // if the track moved on while the
                            // stream was reading, discard.
                            let key_after = session
                                .TryGetMediaPropertiesAsync()
                                .ok()
                                .and_then(|op| wait_async(&op, Duration::from_secs(2)).ok())
                                .map(|p| {
                                    format!(
                                        "{}|{}|{}|{}",
                                        raw_id,
                                        p.Title().map(|s| s.to_string()).unwrap_or_default(),
                                        p.Artist().map(|s| s.to_string()).unwrap_or_default(),
                                        p.AlbumTitle().map(|v| v.to_string()).unwrap_or_default()
                                    )
                                })
                                .unwrap_or_default();
                            if art.accept(generation, &key_after, &bytes).is_some() {
                                last_thumb = Some(std::sync::Arc::from(bytes));
                            }
                        }
                    }
                    st.thumbnail_key = art.key.clone();
                    st.thumbnail_generation = art.generation;
                    st.thumbnail_revision = art.revision;
                    // Payload only on a revision the UI has
                    // not been sent yet; otherwise None and the
                    // UI keeps its decoded texture (H5/H8).
                    st.thumbnail_png = if art_payload_due(art.revision, sent_revision) {
                        last_thumb.clone()
                    } else {
                        None
                    };
                }
                Err(e) => {
                    // This snapshot carries no track/art
                    // identity, so the UI will clear its
                    // texture; force the payload to be
                    // re-sent with the next good snapshot
                    // instead of losing art until the track
                    // changes.
                    sent_revision = 0;
                    if log_due(&mut props_fail_log, Duration::from_secs(30)) {
                        crate::log::warn(&format!("media properties fetch failed: {e}"));
                    }
                }
            }
        } else {
            art.clear();
            last_thumb = None;
            sent_revision = 0;
        }
        let snapshot_revision = st.thumbnail_revision;
        let payload_included = st.thumbnail_png.is_some();
        match send_latest_outcome(&tx, st) {
            SendOutcome::Delivered => {
                if payload_included {
                    sent_revision = snapshot_revision;
                }
            }
            SendOutcome::Dropped => {
                // sent_revision deliberately not advanced:
                // the art payload is retried next poll.
                dropped_snapshots += 1;
                if log_due(&mut drop_log, Duration::from_secs(60)) {
                    crate::log::warn(&format!(
                        "media snapshots dropped on full channel: {dropped_snapshots} total"
                    ));
                }
            }
            SendOutcome::Disconnected => return "snapshot channel closed",
        }
    }
}

fn send_media_key(vk: u16) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
        KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY,
    };
    unsafe {
        let scan = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16;
        let make = |flags: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [
            make(KEYEVENTF_EXTENDEDKEY),
            make(KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
        ];
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn friendly_app(id: &str) -> String {
    let lower = id.to_lowercase();
    for (needle, name) in [
        ("chrome", "Chrome"),
        ("msedge", "Edge"),
        ("firefox", "Firefox"),
        ("spotify", "Spotify"),
        ("zen", "Zen"),
        ("brave", "Brave"),
        ("vlc", "VLC"),
    ] {
        if lower.contains(needle) {
            return name.to_string();
        }
    }
    let base = id.split('!').next().unwrap_or(id);
    let base = base.split('_').next().unwrap_or(base);
    base.rsplit('.').next().unwrap_or(base).to_string()
}
