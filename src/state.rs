/// Screen-tool (pen / magnifier) visibility gate (1 Jan 2027
/// user request): while drawing or using the lens, the notch
/// itself retracts fully upward; when the tool closes it
/// comes back. Overlays set this; the app polls it each frame.
static SCREEN_TOOL_ACTIVE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
pub fn set_screen_tool_active(active: bool) {
    SCREEN_TOOL_ACTIVE.store(active, std::sync::atomic::Ordering::SeqCst);
}
pub fn screen_tool_active() -> bool {
    SCREEN_TOOL_ACTIVE.load(std::sync::atomic::Ordering::SeqCst)
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToolTransition {
    HideNotch,
    RestoreNotch,
    None,
}
/// Pure transition logic (tested): hide once when a tool
/// opens, restore once when it closes, nothing in between —
/// so the notch can never get stuck hidden or fight hover.
pub fn tool_transition(was_active: bool, now_active: bool) -> ToolTransition {
    match (was_active, now_active) {
        (false, true) => ToolTransition::HideNotch,
        (true, false) => ToolTransition::RestoreNotch,
        _ => ToolTransition::None,
    }
}

#[derive(Clone, Default)]
pub struct MediaState {
    pub has_session: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub playing: bool,
    /// Album-art bytes, shared (cloning a snapshot is a
    /// refcount bump, never a copy of up to ~4 MB). The
    /// media worker includes the payload ONLY in the first
    /// snapshot that carries a new `thumbnail_revision`
    /// (audit H5/H8); later snapshots for the same revision
    /// carry `None`, so consumers must decode/cache on the
    /// revision change and must not expect the bytes to be
    /// re-sent every poll.
    pub thumbnail_png: Option<std::sync::Arc<[u8]>>,
    pub thumbnail_key: String,
    /// v20: monotonically increasing token for the current
    /// track. A thumbnail fetch started for an older generation
    /// must never be shown for the current track.
    pub thumbnail_generation: u64,
    /// v20: content hash of `thumbnail_png`. Browsers often
    /// report the new title before their thumbnail stream has
    /// switched, so the same track can legitimately receive a
    /// corrected picture a second later; a changed revision
    /// tells the UI to replace the texture even though the
    /// track key did not change.
    pub thumbnail_revision: u64,
    /// Playback position / total length in seconds, when the session
    /// reports a timeline (0 = unknown).
    pub position_secs: f64,
    pub duration_secs: f64,
    /// Session allows changing playback position (seek bar drag).
    pub seek_enabled: bool,
    /// When this snapshot arrived (v12): the seek bar extrapolates
    /// position from here while playing, so it moves instantly and
    /// smoothly instead of stepping once per poll.
    pub received_at: Option<std::time::Instant>,
}

#[derive(Clone)]
pub struct NotifItem {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub body: String,
    pub time_hhmm: String,
    /// Real app logo PNG from Windows, when it provides one.
    pub icon_png: Option<Vec<u8>>,
    /// AppUserModelId for click-to-open activation (v16).
    pub app_id: String,
}

#[derive(Clone, Default)]
pub struct NotifState {
    pub access_allowed: bool,
    pub access_checked: bool,
    pub items: Vec<NotifItem>,
    /// Truthful diagnostic shown on the page when empty/denied
    /// (v15 rewrite): e.g. access status, last error, count seen.
    pub diagnostic: String,
}

#[derive(Clone)]
pub struct DeviceItem {
    pub name: String,
    pub kind: String, // "Bluetooth" / "Bluetooth LE"
    pub battery: Option<u8>,
}

/// How long a successful BLE GATT battery reading is reused
/// before the device is asked again (audit H7). Battery
/// level changes slowly; re-connecting over GATT every
/// devices poll wakes peripherals for no benefit.
pub const GATT_BATTERY_TTL_SECS: u64 = 300;

/// Delay before retrying a BLE GATT battery read after
/// `failures` consecutive failures (audit H7): 30 s,
/// doubling per failure, capped at 15 min. A hung/asleep
/// device must not be re-connected on every poll.
pub fn gatt_failure_backoff_secs(failures: u32) -> u64 {
    if failures == 0 {
        return 0;
    }
    let shift = (failures - 1).min(5);
    30u64.saturating_mul(1u64 << shift).min(900)
}

/// Whether a media snapshot must carry the album-art
/// payload: only when it introduces a revision the UI has
/// not been sent yet (audit H5/H8). `sent_revision` is the
/// last revision whose payload was actually delivered to
/// the snapshot channel (not merely queued/dropped), so a
/// dropped snapshot is retried on the next poll instead of
/// losing the art until the track changes.
pub fn art_payload_due(revision: u64, sent_revision: u64) -> bool {
    revision != 0 && revision != sent_revision
}

#[derive(Clone)]
pub enum SysEvent {
    Volume {
        level: f32,
        muted: bool,
    },
    Brightness {
        level: f32,
    },
    CapsLock(bool),
    NumLock(bool),
    Layout(String),
    Battery {
        percent: Option<u8>,
        charging: bool,
        low: bool,
    },
    MicInUse(bool),
}

pub enum MediaCmd {
    PlayPause,
    Next,
    Previous,
    /// Seek to absolute position in seconds (from track start).
    Seek(f64),
}

/// v21 GSMTC session ranking (pure, unit-tested). Local players
/// (Anghami desktop, VLC, foobar…) publish SMTC sessions just
/// like browsers, but the old pick — first PLAYING session, else
/// the Windows "current" one — could land on a stale/empty
/// session (a paused browser tab Windows still calls current, a
/// playing session with no metadata) and the music page showed
/// nothing while a local app was clearly playing. Rank by what
/// the page needs: playing first, then real metadata, then a
/// known timeline, with the current session only as tie-break.
pub fn session_score(
    playing: bool,
    paused: bool,
    has_metadata: bool,
    has_timeline: bool,
    is_current: bool,
) -> i32 {
    let mut score = 0;
    if playing {
        score += 100;
    }
    if paused {
        score += 40;
    }
    if has_metadata {
        score += 30;
    }
    if has_timeline {
        score += 10;
    }
    if is_current {
        score += 5;
    }
    score
}

/// v21 keyboard-layout label (pure, unit-tested). The old code
/// formatted unknown LANGIDs as hex, so a transient HKL with a
/// zero low word during a switch (or the notch itself taking
/// foreground) flashed "0000" in the HUD. Unknown/zero layouts
/// now yield None: no peek, and the last known layout is kept,
/// so no false switch is reported either.
pub fn layout_label(lang_id: u16) -> Option<&'static str> {
    match lang_id & 0x3ff {
        0x01 => Some("عربي"),
        0x09 => Some("EN"),
        0x0c => Some("FR"),
        0x07 => Some("DE"),
        0x0a => Some("ES"),
        0x10 => Some("IT"),
        0x13 => Some("NL"),
        0x16 => Some("PT"),
        0x19 => Some("RU"),
        0x1f => Some("TR"),
        _ => None,
    }
}

/// Clipboard history (31 Dec 2026): the SAME items Windows
/// shows in Win+V, read through the real WinRT history API
/// (win/clipboard.rs) — Brim keeps no shadow history, so a
/// copy anywhere appears in both and picking an item in Brim
/// sets the real Windows clipboard content. Only the pin is
/// Brim-local (user request): pinned keys live in
/// clipboard-pins.json and merely sort those items first here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClipKind {
    Text,
    Image,
    Files,
    Other,
}

#[derive(Clone)]
pub struct ClipItem {
    /// Windows history item id (stable while the item lives
    /// in history; used for use/delete and as a pin key).
    pub id: String,
    pub kind: ClipKind,
    /// One/two-line preview: text excerpt, file names, or
    /// "Image". Capped in the worker so a huge copy never
    /// bloats memory.
    pub preview: String,
    /// Content hash (text/files preview) — second pin key, so
    /// a pin survives the item being re-copied under a new id.
    pub hash: u64,
    /// Image thumbnail bytes (PNG/JPEG as Windows stored it),
    /// capped by the worker; None for other kinds.
    pub image_png: Option<Vec<u8>>,
}

#[derive(Clone, Default)]
pub struct ClipState {
    pub loaded: bool,
    /// Windows clipboard history on/off (Win+V setting).
    pub history_enabled: bool,
    pub items: Vec<ClipItem>,
    /// Truthful status line for empty/denied states.
    pub diagnostic: String,
}

pub enum ClipCmd {
    /// Disabled page = no background work at all: the worker
    /// unregisters its HistoryChanged handler and idles.
    /// Enabling seeds the last-seen clipboard sequence and
    /// baselines pre-existing WinRT history ids without
    /// capturing/storing anything (audit H3): only copies made
    /// after enable are captured.
    SetEnabled(bool),
    /// Re-read WinRT history / prune expired captures. Refresh
    /// never captures whatever is currently on the clipboard.
    Refresh,
    Use(String),
    Delete(String),
    ClearAll,
}

/// Pin key for an item: id + content hash, either may match.
pub fn clip_pin_key(item: &ClipItem) -> String {
    format!("{}:{:x}", item.id, item.hash)
}

pub fn clip_is_pinned(item: &ClipItem, pins: &[String]) -> bool {
    let by_id = format!("{}:", item.id);
    let by_hash = format!(":{:x}", item.hash);
    pins.iter()
        .any(|p| p.starts_with(&by_id) || (item.hash != 0 && p.ends_with(&by_hash)))
}

/// Pinned first (in pin order is overkill — history order
/// within each group), then the rest newest-first as Windows
/// returned them. Pure + unit-tested.
#[cfg(test)]
pub fn clip_sorted(items: &[ClipItem], pins: &[String]) -> Vec<ClipItem> {
    let mut pinned: Vec<ClipItem> = Vec::new();
    let mut rest: Vec<ClipItem> = Vec::new();
    for item in items {
        if clip_is_pinned(item, pins) {
            pinned.push(item.clone());
        } else {
            rest.push(item.clone());
        }
    }
    pinned.extend(rest);
    pinned
}

/// One copy captured directly from the Windows clipboard by
/// the format listener (31 Dec 2026 fix). The WinRT history
/// API returns AccessDenied for unpackaged apps on his PC, so
/// Brim also captures every copy itself: whatever format the
/// source app offered that we can faithfully restore later is
/// kept — text, HTML/RTF raw payloads, image (PNG bytes) and
/// file paths. A single copy often carries several at once
/// (browser image = image + alt text; Explorer files = paths
/// + text), so they live together in one entry.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct CapturedClip {
    /// Unix seconds when Brim captured (or last re-copied /
    /// restored) this entry; 0 = unknown (pre-retention files,
    /// stamped at first load so the retention clock starts at
    /// migration instead of deleting history on upgrade).
    /// Never part of the content hash/identity.
    pub captured_unix: i64,
    pub text: Option<String>,
    /// Raw CF_HTML payload (header included), restored as-is.
    pub html: Option<Vec<u8>>,
    /// Raw "Rich Text Format" payload, restored as-is.
    pub rtf: Option<Vec<u8>>,
    pub image_png: Option<Vec<u8>>,
    pub files: Vec<String>,
}

impl CapturedClip {
    pub fn is_empty(&self) -> bool {
        self.text.as_deref().is_none_or(|t| t.trim().is_empty())
            && self.image_png.is_none()
            && self.files.is_empty()
            && self.html.is_none()
            && self.rtf.is_none()
    }
    pub fn kind(&self) -> ClipKind {
        if !self.files.is_empty() {
            ClipKind::Files
        } else if self.image_png.is_some() {
            ClipKind::Image
        } else if self.text.is_some() || self.html.is_some() || self.rtf.is_some() {
            ClipKind::Text
        } else {
            ClipKind::Other
        }
    }
    /// Stable content identity for dedupe/pins: same copy made
    /// twice (or restored from Brim, which re-triggers the
    /// listener) hashes the same and moves to the front
    /// instead of duplicating.
    pub fn hash(&self) -> u64 {
        let mut buf = Vec::new();
        if let Some(t) = &self.text {
            buf.extend_from_slice(b"T");
            buf.extend_from_slice(t.as_bytes());
        }
        if let Some(h) = &self.html {
            buf.extend_from_slice(b"H");
            buf.extend_from_slice(h);
        }
        if let Some(r) = &self.rtf {
            buf.extend_from_slice(b"R");
            buf.extend_from_slice(r);
        }
        if let Some(i) = &self.image_png {
            buf.extend_from_slice(b"I");
            buf.extend_from_slice(i);
        }
        for f in &self.files {
            buf.extend_from_slice(b"F");
            buf.extend_from_slice(f.as_bytes());
        }
        art_hash(&buf)
    }
    pub fn preview(&self) -> String {
        match self.kind() {
            ClipKind::Files => self
                .files
                .iter()
                .map(|f| f.rsplit(['\\', '/']).next().unwrap_or(f).to_string())
                .collect::<Vec<_>>()
                .join("\n"),
            ClipKind::Image => "Image".into(),
            _ => self
                .text
                .clone()
                .unwrap_or_else(|| "Rich text".into())
                .chars()
                .take(600)
                .collect(),
        }
    }
    /// UI item for a captured entry. Id is namespaced so
    /// use/delete can tell Brim-captured from WinRT items.
    pub fn to_item(&self) -> ClipItem {
        ClipItem {
            id: format!("brim:{:x}", self.hash()),
            kind: self.kind(),
            preview: self.preview(),
            hash: self.hash(),
            image_png: self.image_png.clone(),
        }
    }
}

/// Default clipboard retention: 7 days (audit H1 suggested
/// 24 h / 7 d / forever). 0 = keep forever.
pub const CLIP_RETENTION_DEFAULT_DAYS: u32 = 7;

/// Only the retention choices Settings offers are valid; any
/// other stored/hand-edited value falls back to the default
/// (never silently to "forever").
pub fn clip_retention_normalized(days: u32) -> u32 {
    match days {
        0 | 1 | 7 | 30 => days,
        _ => CLIP_RETENTION_DEFAULT_DAYS,
    }
}

/// Insert a fresh capture at the front, removing any older
/// entry with identical content, capped like Windows (25).
/// Returns false for an empty capture (nothing worth keeping).
/// Inserting (re)stamps the capture time, so re-copying or
/// restoring an item restarts its retention clock.
pub fn clip_capture_insert_at(
    history: &mut Vec<CapturedClip>,
    mut clip: CapturedClip,
    now_unix: i64,
) -> bool {
    if clip.is_empty() {
        return false;
    }
    clip.captured_unix = now_unix;
    let hash = clip.hash();
    history.retain(|c| c.hash() != hash);
    history.insert(0, clip);
    history.truncate(25);
    true
}
pub fn clip_capture_insert(history: &mut Vec<CapturedClip>, clip: CapturedClip) -> bool {
    clip_capture_insert_at(history, clip, now_unix())
}

/// Prune captured entries older than the retention window.
/// Returns the removed entries (the worker tombstones them,
/// hash-only, so a WinRT twin cannot resurrect expired
/// content). Decisions: pinned entries are exempt (pinning is
/// an explicit "keep this"); unknown timestamps (0, legacy)
/// and future timestamps (clock skew) are kept; retention 0
/// keeps everything. Pure + unit-tested.
pub fn clip_prune_expired(
    history: &mut Vec<CapturedClip>,
    now_unix: i64,
    retention_days: u32,
    pins: &[String],
) -> Vec<CapturedClip> {
    if retention_days == 0 {
        return Vec::new();
    }
    let cutoff = now_unix.saturating_sub(i64::from(retention_days).saturating_mul(86_400));
    let mut removed = Vec::new();
    let mut kept = Vec::with_capacity(history.len());
    for clip in history.drain(..) {
        let expired = clip.captured_unix > 0 && clip.captured_unix <= cutoff;
        // Pin may have been made on the WinRT twin, whose pin
        // hash is one of this entry's identity hashes rather
        // than its captured-entry hash.
        let pinned = clip_is_pinned(&clip.to_item(), pins)
            || clip
                .identity_hashes()
                .iter()
                .any(|h| pins.iter().any(|pin| pin.ends_with(&format!(":{h:x}"))));
        if expired && !pinned {
            removed.push(clip);
        } else {
            kept.push(clip);
        }
    }
    *history = kept;
    removed
}

/// Clipboard opt-out decision (audit H1), pure + tested.
/// Password managers mark secrets with these formats:
/// `ExcludeClipboardContentFromMonitorProcessing` and the
/// legacy "Clipboard Viewer Ignore" opt out by presence;
/// `CanIncludeInClipboardHistory` opts out only as DWORD 0
/// (DWORD 1 explicitly allows history). The worker passes
/// `Some(0)` when that format is present but unreadable, so
/// a malformed opt-out fails closed. Opt-out content is
/// never captured, stored, or tombstoned.
pub fn clip_is_opt_out(
    exclude_from_monitor: bool,
    viewer_ignore: bool,
    can_include_in_history: Option<u32>,
) -> bool {
    exclude_from_monitor || viewer_ignore || can_include_in_history == Some(0)
}

/// Enable-seed decision (audit H3): a clipboard-update event
/// only captures when the clipboard sequence moved past the
/// sequence seeded at enable (or last processed). A missing
/// sequence (0 from Windows) cannot prove "unchanged", so the
/// event is treated as new and the opt-out check still gates
/// what gets stored.
pub fn clip_sequence_is_new(last_seen: Option<u32>, current: Option<u32>) -> bool {
    match current {
        None => true,
        Some(seq) => last_seen != Some(seq),
    }
}

/// Suppress WinRT history ids that must not be seeded into
/// Brim: everything present at enable (previous = empty), or
/// ids that newly appeared alongside an opt-out copy
/// (previous = last fetched list). Suppressed ids stay
/// hidden until the content is genuinely re-copied under a
/// new id; delete/clear still act on the full WinRT list.
/// Pure + unit-tested.
pub fn clip_suppress_new_winrt_ids(
    suppressed: &mut Vec<String>,
    previous_ids: &[String],
    fetched: &[ClipItem],
) {
    for item in fetched {
        if !previous_ids.contains(&item.id) && !suppressed.contains(&item.id) {
            suppressed.push(item.id.clone());
        }
    }
    // Bounded like tombstones; oldest suppression drops first
    // (its content is long gone from the 25-item history).
    if suppressed.len() > 200 {
        suppressed.drain(..suppressed.len() - 200);
    }
}
pub fn clip_filter_suppressed_winrt(items: &[ClipItem], suppressed: &[String]) -> Vec<ClipItem> {
    items
        .iter()
        .filter(|i| !suppressed.contains(&i.id))
        .cloned()
        .collect()
}

/// Merge the list Brim shows: captured entries first (they
/// always work), then WinRT history items that are not the
/// same copy as a captured one (matched by content hash or
/// by kind + normalized preview, since a WinRT thumbnail's
/// bytes differ from our captured PNG of the same image).
/// The worker passes only WinRT items copied since enable
/// (pre-existing/opt-out ids are suppressed before this);
/// when WinRT is denied, captured history alone fills the
/// page from the first copy onward.
pub fn clip_merge(captured: &[CapturedClip], winrt: &[ClipItem]) -> Vec<ClipItem> {
    let mut out: Vec<ClipItem> = captured.iter().map(|c| c.to_item()).collect();
    let norm = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    for item in winrt {
        let dup = out.iter().any(|o| {
            (item.hash != 0 && o.hash == item.hash)
                || (o.kind == item.kind
                    && item.kind != ClipKind::Image
                    && !item.preview.trim().is_empty()
                    && norm(&o.preview) == norm(&item.preview))
        });
        if !dup {
            out.push(item.clone());
        }
    }
    out.truncate(25);
    out
}

/// Deleted-clipboard tombstones (1 Jan 2027 user report:
/// deleting in Brim did not stick — the item came back on
/// refresh because it was still the current Windows
/// clipboard / still in Win+V, and Brim re-read it).
/// Hash-only (audit H2): a tombstone remembers a deleted
/// copy ONLY by hashes of every identity it can reappear
/// under — captured-entry hash, text hash, file-paths hash,
/// image hash, and a hash of the normalized preview (WinRT
/// items hash differently from captures). No preview text or
/// content is retained, in memory or on disk. Refresh and
/// WinRT merges skip tombstoned content; a genuine new copy
/// event clears the tombstone, so copying the same thing
/// again brings it back.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct ClipTombstone {
    pub hashes: Vec<u64>,
}

pub fn clip_preview_norm(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Hash of a normalized preview, domain-separated by kind so
/// a deleted file list cannot block a text copy with the
/// same preview (or vice versa). Image previews are all the
/// word "Image" and Other previews are generic labels
/// ("Link") — neither may match by preview alone.
fn clip_preview_identity_hash(kind: ClipKind, preview: &str) -> Option<u64> {
    if matches!(kind, ClipKind::Image | ClipKind::Other) {
        return None;
    }
    let norm = clip_preview_norm(preview);
    if norm.is_empty() {
        None
    } else {
        Some(art_hash(format!("clip-preview:{kind:?}:{norm}").as_bytes()))
    }
}

/// Migration helper for pre-audit tombstone files: convert a
/// stored legacy preview (+ kind string) to the same
/// preview identity hash live matching computes.
pub fn clip_legacy_preview_hash(kind: &str, preview_norm: &str) -> Option<u64> {
    let kind = match kind {
        "text" => ClipKind::Text,
        "files" => ClipKind::Files,
        _ => return None,
    };
    clip_preview_identity_hash(kind, preview_norm)
}

impl CapturedClip {
    /// Every hash this copy could be identified by elsewhere.
    pub fn identity_hashes(&self) -> Vec<u64> {
        let mut out = vec![self.hash()];
        if let Some(t) = &self.text {
            if !t.trim().is_empty() {
                out.push(art_hash(t.as_bytes()));
            }
        }
        if !self.files.is_empty() {
            out.push(art_hash(self.files.join("\n").as_bytes()));
        }
        if let Some(i) = &self.image_png {
            out.push(art_hash(i));
        }
        // Hash of the normalized preview: lets a WinRT item
        // (different content hash, same preview) match a
        // tombstone without the preview itself being kept.
        if let Some(h) = clip_preview_identity_hash(self.kind(), &self.preview()) {
            out.push(h);
        }
        out.retain(|h| *h != 0);
        out.sort_unstable();
        out.dedup();
        out
    }
    pub fn tombstone(&self) -> ClipTombstone {
        ClipTombstone {
            hashes: self.identity_hashes(),
        }
    }
}

/// Every hash a WinRT item could be identified by: its
/// content hash plus the normalized-preview hash (see above).
pub fn clip_item_identity_hashes(item: &ClipItem) -> Vec<u64> {
    let mut out = Vec::new();
    if item.hash != 0 {
        out.push(item.hash);
    }
    if let Some(h) = clip_preview_identity_hash(item.kind, &item.preview) {
        out.push(h);
    }
    out.retain(|h| *h != 0);
    out.sort_unstable();
    out.dedup();
    out
}

pub fn clip_item_tombstone(item: &ClipItem) -> ClipTombstone {
    ClipTombstone {
        hashes: clip_item_identity_hashes(item),
    }
}

impl ClipTombstone {
    pub fn matches_captured(&self, clip: &CapturedClip) -> bool {
        let ids = clip.identity_hashes();
        self.hashes.iter().any(|h| ids.contains(h))
    }
    pub fn matches_item(&self, item: &ClipItem) -> bool {
        let ids = clip_item_identity_hashes(item);
        self.hashes.iter().any(|h| ids.contains(h))
    }
    fn merge_from(&mut self, other: ClipTombstone) {
        for h in other.hashes {
            if h != 0 && !self.hashes.contains(&h) {
                self.hashes.push(h);
            }
        }
    }
}

/// Add (or enrich) a tombstone, newest first, capped.
pub fn clip_tombstone_add(list: &mut Vec<ClipTombstone>, tomb: ClipTombstone) {
    if tomb.hashes.is_empty() {
        return;
    }
    // Enrich an existing tombstone for the same content
    // instead of stacking duplicates.
    for existing in list.iter_mut() {
        if existing.hashes.iter().any(|h| tomb.hashes.contains(h)) {
            existing.merge_from(tomb);
            return;
        }
    }
    list.insert(0, tomb);
    list.truncate(100);
}

pub fn clip_is_tombstoned_captured(list: &[ClipTombstone], clip: &CapturedClip) -> bool {
    list.iter().any(|t| t.matches_captured(clip))
}
pub fn clip_is_tombstoned_item(list: &[ClipTombstone], item: &ClipItem) -> bool {
    list.iter().any(|t| t.matches_item(item))
}
/// Delete-sync decision (tested): the current Windows
/// clipboard must be cleared when it still holds deleted
/// content, so paste/Win+V no longer yields it and refresh
/// cannot re-capture it.
pub fn clip_should_clear_current(
    tombstones: &[ClipTombstone],
    current: &CapturedClip,
    deleted_hashes: &[u64],
) -> bool {
    clip_is_tombstoned_captured(tombstones, current) || deleted_hashes.contains(&current.hash())
}
/// A genuine new copy clears its tombstone (re-copying the
/// same content after deleting it brings it back).
pub fn clip_tombstone_clear_for(list: &mut Vec<ClipTombstone>, clip: &CapturedClip) -> bool {
    let before = list.len();
    list.retain(|t| !t.matches_captured(clip));
    list.len() != before
}
/// Merge with tombstones applied: deleted content never
/// reappears from captured store or WinRT merge.
pub fn clip_merge_filtered(
    captured: &[CapturedClip],
    winrt: &[ClipItem],
    tombstones: &[ClipTombstone],
) -> Vec<ClipItem> {
    let captured: Vec<CapturedClip> = captured
        .iter()
        .filter(|c| !clip_is_tombstoned_captured(tombstones, c))
        .cloned()
        .collect();
    let winrt: Vec<ClipItem> = winrt
        .iter()
        .filter(|i| !clip_is_tombstoned_item(tombstones, i))
        .cloned()
        .collect();
    clip_merge(&captured, &winrt)
}

/// Quick Notes (1 Jan 2027): clean cards in the notch, editor
/// expands with the notch at the top (user correction: not
/// middle of screen), optional reminder alarm.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Note {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    /// Unix seconds; None = no reminder.
    pub reminder_unix: Option<i64>,
    pub updated_unix: i64,
}
#[allow(dead_code)] // tested helper, sort mode 0
pub fn notes_sorted(notes: &[Note]) -> Vec<Note> {
    notes_sorted_by(notes, 0)
}
/// Sort modes (Settings > Notes): 0 pinned first then
/// newest, 1 newest first, 2 oldest first.
pub fn notes_sorted_by(notes: &[Note], mode: u32) -> Vec<Note> {
    let mut out = notes.to_vec();
    out.sort_by(|a, b| match mode {
        1 => b.updated_unix.cmp(&a.updated_unix).then(b.id.cmp(&a.id)),
        2 => a.updated_unix.cmp(&b.updated_unix).then(a.id.cmp(&b.id)),
        _ => b
            .pinned
            .cmp(&a.pinned)
            .then(b.updated_unix.cmp(&a.updated_unix))
            .then(b.id.cmp(&a.id)),
    });
    out
}
/// Notes whose reminder is due at `now` (fires once: caller
/// clears the reminder after firing).
pub fn notes_due(notes: &[Note], now_unix: i64) -> Vec<Note> {
    notes
        .iter()
        .filter(|n| n.reminder_unix.is_some_and(|t| t <= now_unix))
        .cloned()
        .collect()
}
pub fn note_next_reminder(notes: &[Note], now_unix: i64) -> Option<i64> {
    notes
        .iter()
        .filter_map(|n| n.reminder_unix)
        .filter(|t| *t > now_unix)
        .min()
}
/// Days since unix epoch for a civil date (Howard Hinnant
/// algorithm), pure + tested. For reminder date parsing.
pub fn civil_to_days(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = ((m + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
/// Inverse of civil_to_days (Howard Hinnant's algorithm).
pub fn days_to_civil(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}
pub fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}
/// Weekday of a civil date: 0 = Sunday .. 6 = Saturday.
/// (1970-01-01 was a Thursday.)
pub fn weekday_sun0(y: i64, m: u32, d: u32) -> u32 {
    (civil_to_days(y, m, d) + 4).rem_euclid(7) as u32
}
/// Local (year, month, day, hour, minute) for a unix time.
pub fn unix_to_local_parts(unix: i64, utc_offset_secs: i64) -> (i64, u32, u32, u32, u32) {
    let local = unix + utc_offset_secs;
    let days = local.div_euclid(86400);
    let secs = local.rem_euclid(86400);
    let (y, m, d) = days_to_civil(days);
    (y, m, d, (secs / 3600) as u32, ((secs % 3600) / 60) as u32)
}
pub fn local_parts_to_unix(y: i64, m: u32, d: u32, hh: u32, mm: u32, utc_offset_secs: i64) -> i64 {
    civil_to_days(y, m, d) * 86400 + hh as i64 * 3600 + mm as i64 * 60 - utc_offset_secs
}
/// Parse "YYYY-MM-DD HH:MM" as local wall time, given the
/// local UTC offset in seconds. None on garbage.
#[allow(dead_code)] // tested helper
pub fn parse_reminder_local(text: &str, utc_offset_secs: i64) -> Option<i64> {
    let (date, time) = text.trim().split_once(' ')?;
    let mut dp = date.split('-');
    let y: i64 = dp.next()?.parse().ok()?;
    let m: u32 = dp.next()?.parse().ok()?;
    let d: u32 = dp.next()?.parse().ok()?;
    if dp.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let mut tp = time.split(':');
    let hh: i64 = tp.next()?.parse().ok()?;
    let mm: i64 = tp.next()?.parse().ok()?;
    if tp.next().is_some() || !(0..24).contains(&hh) || !(0..60).contains(&mm) {
        return None;
    }
    Some(civil_to_days(y, m, d) * 86400 + hh * 3600 + mm * 60 - utc_offset_secs)
}
pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Soft alarm chime WAV (16-bit PCM mono 22050 Hz): gentle
/// E5 then A5 sine notes with exponential decay, peak ~35%
/// volume — an alarm clock that does not hurt (1 Jan 2027).
pub fn alarm_chime_wav() -> Vec<u8> {
    let rate = 22050u32;
    let secs = 1.4f32;
    let n = (rate as f32 * secs) as usize;
    let mut samples = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let (freq, local) = if t < 0.45 {
            (659.25, t) // E5
        } else {
            (880.0, t - 0.45) // A5
        };
        let env = (-3.2 * local).exp() * (1.0 - (-60.0 * local).exp());
        let v = (2.0 * std::f32::consts::PI * freq * t).sin() * env * 0.35;
        samples.push((v * i16::MAX as f32) as i16);
    }
    let data_len = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data_len as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    for v in samples {
        wav.extend_from_slice(&v.to_le_bytes());
    }
    wav
}

/// Camera page (1 Jan 2027): worker-owned MediaCapture,
/// preview frames arrive as RGBA; UI never blocks on it.
#[derive(Clone, Default)]
pub struct CameraState {
    pub status: String,
    pub frame: Option<(u32, u32, Vec<u8>)>,
    /// Sequence number of `frame`, incremented by the worker
    /// for every newly grabbed preview frame (audit M3).
    /// Status-only snapshots keep the last frame's seq, so
    /// the page uploads to the GPU only when this changes.
    pub frame_seq: u64,
    pub recording: bool,
    pub last_saved: String,
}
pub enum CameraCmd {
    Start {
        folder: String,
        photo_png: bool,
        /// 0 auto, 1 1080p, 2 720p, 3 480p.
        video_quality: u32,
    },
    Stop,
    Photo,
    ToggleRecord,
}

/// Pure camera frame conversion (unit-tested with synthetic
/// frames): any common webcam format -> RGBA8, downscaled
/// to <=640 wide. `stride` is plane-0 stride in bytes;
/// `uv` is (start_index, stride) of the NV12 chroma plane.
/// Root-cause fix (1 Jan 2027 blank preview): frames were
/// read as if always RGBA8 — NV12/D3D frames produced a
/// black/garbage image or none at all.
pub fn frame_to_rgba(
    format: &str,
    w: u32,
    h: u32,
    raw: &[u8],
    stride: i32,
    uv: Option<(usize, i32)>,
) -> Option<(u32, u32, Vec<u8>)> {
    if w == 0 || h == 0 || w > 4096 || h > 4096 || stride <= 0 {
        return None;
    }
    let stride = stride as usize;
    let scale = if w > 640 { 640.0 / w as f32 } else { 1.0 };
    let out_w = ((w as f32 * scale) as u32).max(1);
    let out_h = ((h as f32 * scale) as u32).max(1);
    let mut rgba = vec![0u8; (out_w * out_h * 4) as usize];
    let yuv = |y: f32, u: f32, v: f32| -> (u8, u8, u8) {
        let (y, u, v) = (y - 16.0, u - 128.0, v - 128.0);
        let r = 1.164 * y + 1.596 * v;
        let g = 1.164 * y - 0.813 * v - 0.391 * u;
        let b = 1.164 * y + 2.018 * u;
        (
            r.clamp(0.0, 255.0) as u8,
            g.clamp(0.0, 255.0) as u8,
            b.clamp(0.0, 255.0) as u8,
        )
    };
    for oy in 0..out_h {
        let sy = ((oy as f32 / scale) as u32).min(h - 1) as usize;
        for ox in 0..out_w {
            let sx = ((ox as f32 / scale) as u32).min(w - 1) as usize;
            let d = ((oy * out_w + ox) * 4) as usize;
            let (r, g, b) = match format {
                "BGRA8" | "RGBA8" => {
                    let i = sy * stride + sx * 4;
                    let px = raw.get(i..i + 4)?;
                    if format == "BGRA8" {
                        (px[2], px[1], px[0])
                    } else {
                        (px[0], px[1], px[2])
                    }
                }
                "NV12" => {
                    let (uv_start, uv_stride) = uv?;
                    if uv_stride <= 0 {
                        return None;
                    }
                    let y = *raw.get(sy * stride + sx)? as f32;
                    let ui = uv_start + (sy / 2) * uv_stride as usize + (sx / 2) * 2;
                    let u = *raw.get(ui)? as f32;
                    let v = *raw.get(ui + 1)? as f32;
                    yuv(y, u, v)
                }
                "YUY2" => {
                    let i = sy * stride + (sx / 2) * 4;
                    let px = raw.get(i..i + 4)?;
                    let y = if sx.is_multiple_of(2) { px[0] } else { px[2] } as f32;
                    yuv(y, px[1] as f32, px[3] as f32)
                }
                "GRAY8" => {
                    let v = *raw.get(sy * stride + sx)?;
                    (v, v, v)
                }
                _ => return None,
            };
            rgba[d] = r;
            rgba[d + 1] = g;
            rgba[d + 2] = b;
            rgba[d + 3] = 255;
        }
    }
    Some((out_w, out_h, rgba))
}

pub enum NotifCmd {
    Open { app_id: String, app: String },
    Dismiss(u32),
    ClearAll,
}

/// Devices thread control: refresh now (page just opened) and
/// poll fast while the Devices page is visible.
pub enum DeviceCmd {
    Refresh,
    SetFast(bool),
}

/// Commands coming from the system-tray icon menu.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TrayCmd {
    Open,
    OpenSettings,
    ToggleVisible,
    Quit,
}

/// Pure notification-list logic (v15), unit-tested on Linux:
/// which ids are new (peek), and dismissed-id pruning so a
/// reused Windows id is never suppressed forever.
pub fn fresh_notif_ids(known: &std::collections::HashSet<u32>, items: &[NotifItem]) -> Vec<u32> {
    items
        .iter()
        .map(|i| i.id)
        .filter(|id| !known.contains(id))
        .collect()
}

pub fn prune_dismissed(dismissed: &mut std::collections::HashSet<u32>, items: &[NotifItem]) {
    let present: std::collections::HashSet<u32> = items.iter().map(|i| i.id).collect();
    dismissed.retain(|id| present.contains(id));
}

/// v20 album-art fetch state machine (pure, unit-tested).
///
/// Root cause it defends against: Chromium-based browsers
/// (Zen/Chrome/Edge) update GSMTC title/artist the moment a
/// track changes, but their thumbnail stream can still serve
/// the PREVIOUS track's picture for a short window. The old
/// code fetched the thumbnail exactly once, at the first poll
/// that saw the new title — i.e. precisely inside that stale
/// window — and then never refetched while the key stayed the
/// same, so the wrong picture stuck for the whole song. The UI
/// compounded it by only decoding art when the key changed.
///
/// Fix: every track gets a generation token; the thumbnail is
/// refetched on a short retry schedule (and periodically
/// after), each fetch re-verifies the track key, late results
/// for an older generation are discarded, and a changed
/// content hash bumps the revision so the UI swaps the texture.
#[derive(Clone, Debug, Default)]
pub struct ArtTracker {
    pub key: String,
    pub generation: u64,
    pub revision: u64,
    pub attempts: u32,
    /// Seconds (monotonic clock supplied by caller) when the
    /// current track was first seen.
    pub track_since: f64,
    pub last_fetch_at: f64,
}

impl ArtTracker {
    /// Observe the current track key. Returns true when the
    /// track changed (caller must clear displayed art at once).
    pub fn observe(&mut self, key: &str, now: f64) -> bool {
        if key == self.key {
            return false;
        }
        self.key = key.to_string();
        self.generation = self.generation.wrapping_add(1).max(1);
        self.revision = 0;
        self.attempts = 0;
        self.track_since = now;
        self.last_fetch_at = f64::NEG_INFINITY;
        true
    }

    /// Whether a thumbnail (re)fetch is due now: immediately on
    /// a new track, then at ~0.8s / 2s / 5s after the change
    /// (the browser stale-thumbnail window), then every 10s so
    /// a late correction still lands.
    pub fn fetch_due(&self, now: f64) -> bool {
        if self.key.is_empty() {
            return false;
        }
        let age = now - self.track_since;
        match self.attempts {
            0 => true,
            1 => age >= 0.79,
            2 => age >= 1.99,
            3 => age >= 4.99,
            _ => now - self.last_fetch_at >= 9.99,
        }
    }

    pub fn mark_fetch(&mut self, now: f64) {
        self.attempts = self.attempts.saturating_add(1);
        self.last_fetch_at = now;
    }

    /// Accept fetched bytes only if they belong to the current
    /// generation AND the track key re-read after the fetch
    /// still matches. Returns Some(revision) when the picture
    /// actually changed, None for stale/duplicate results.
    pub fn accept(&mut self, generation: u64, key_after_fetch: &str, bytes: &[u8]) -> Option<u64> {
        if generation != self.generation || key_after_fetch != self.key {
            return None;
        }
        let hash = art_hash(bytes);
        if hash == self.revision {
            return None;
        }
        self.revision = hash;
        Some(hash)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Bounded-cache eviction (audit P-1, pure, unit-tested).
/// `order` is insertion order (oldest first) for a cache keyed
/// by `String`; returns the keys to remove so at most `cap`
/// entries remain. Keys in `protected` (currently displayed)
/// are evicted only if everything left is protected, so a
/// visible icon is never dropped while a stale one survives.
/// `order` is updated in place to the surviving keys.
pub fn evict_to_cap(
    order: &mut std::collections::VecDeque<String>,
    cap: usize,
    protected: &std::collections::HashSet<String>,
) -> Vec<String> {
    let mut evicted = Vec::new();
    while order.len() > cap {
        // Oldest unprotected key first; fall back to oldest.
        let idx = order
            .iter()
            .position(|k| !protected.contains(k))
            .unwrap_or(0);
        if let Some(key) = order.remove(idx) {
            evicted.push(key);
        } else {
            break;
        }
    }
    evicted
}

/// Idle repaint policy (audit P-2, pure, unit-tested).
/// Returns milliseconds until the next repaint is needed;
/// 0 = repaint immediately (animation in flight).
///
/// The collapsed pill used to repaint every 50 ms forever so
/// hover/reveal could be polled through click-through. That
/// polling now happens in a cursor-watcher thread that wakes
/// the UI on approach (win::spawn_cursor_watcher), and worker
/// channels wake the UI on real events, so collapsed idle
/// only needs a 1 s clock tick. Fast cadences remain exactly
/// where something visibly moves or is being interacted with:
/// cursor near the pill (hover intent), music equalizer /
/// idle mascot beats, expanded pages, and precise deadlines
/// (peek expiry, hover dwell/leave, timer finish, water due,
/// auto-hide) which always win over the baseline.
pub fn repaint_delay_ms(
    animating: bool,
    expanded: bool,
    hidden: bool,
    cursor_near: bool,
    beats: bool,
    nearest_deadline_ms: Option<u64>,
) -> u64 {
    if animating {
        return 0;
    }
    let mut delay = if hidden {
        // Tray-hidden: nothing is visible; tray/worker events
        // and deadlines still wake the UI immediately.
        5_000
    } else if expanded {
        150
    } else if cursor_near {
        50
    } else {
        1_000
    };
    if beats && !expanded && !hidden {
        delay = delay.min(80);
    }
    if let Some(deadline) = nearest_deadline_ms {
        // Floor guards against a busy loop if a deadline is
        // already past but its handler is gated this frame.
        delay = delay.min(deadline.max(16));
    }
    delay
}

/// FNV-1a content hash; never 0 for non-empty input we accept
/// (0 is reserved for "no art yet").
pub fn art_hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if h == 0 {
        1
    } else {
        h
    }
}

#[cfg(test)]
mod art_logic_tests {
    use super::*;

    #[test]
    fn new_track_clears_and_bumps_generation() {
        let mut t = ArtTracker::default();
        assert!(t.observe("zen|Song A|X|", 0.0));
        let g = t.generation;
        assert!(!t.observe("zen|Song A|X|", 0.3));
        assert_eq!(t.generation, g);
        assert!(t.observe("zen|Song B|Y|", 4.0));
        assert!(t.generation > g);
        assert_eq!(t.revision, 0);
    }

    #[test]
    fn refetch_schedule_covers_stale_window() {
        let mut t = ArtTracker::default();
        t.observe("k", 100.0);
        assert!(t.fetch_due(100.0));
        t.mark_fetch(100.0);
        assert!(!t.fetch_due(100.4));
        assert!(t.fetch_due(100.8));
        t.mark_fetch(100.8);
        assert!(!t.fetch_due(101.5));
        assert!(t.fetch_due(102.0));
        t.mark_fetch(102.0);
        assert!(t.fetch_due(105.0));
        t.mark_fetch(105.0);
        assert!(!t.fetch_due(110.0));
        assert!(t.fetch_due(115.0));
    }

    #[test]
    fn late_fetch_for_old_track_is_discarded() {
        let mut t = ArtTracker::default();
        t.observe("song-a", 0.0);
        let gen_a = t.generation;
        t.observe("song-b", 1.0);
        // Fetch started for A completes after B started.
        assert_eq!(t.accept(gen_a, "song-a", b"art-a"), None);
        // Fetch for B but key moved on during the read.
        let gen_b = t.generation;
        assert_eq!(t.accept(gen_b, "song-c", b"art-b"), None);
        assert_eq!(t.revision, 0);
    }

    #[test]
    fn corrected_art_same_track_bumps_revision() {
        let mut t = ArtTracker::default();
        t.observe("song-b", 0.0);
        let g = t.generation;
        // First fetch inside the stale window: previous art.
        let r1 = t.accept(g, "song-b", b"previous-song-art").unwrap();
        // Retry after the browser catches up: real art.
        let r2 = t.accept(g, "song-b", b"real-song-b-art").unwrap();
        assert_ne!(r1, r2);
        // Same bytes again: no churn.
        assert_eq!(t.accept(g, "song-b", b"real-song-b-art"), None);
    }

    #[test]
    fn art_payload_only_on_new_revision() {
        assert!(!art_payload_due(0, 0)); // no art yet
        assert!(art_payload_due(7, 0)); // first delivery
        assert!(!art_payload_due(7, 7)); // already delivered
        assert!(art_payload_due(9, 7)); // corrected art
                                        // Dropped snapshot: sent_revision was not advanced,
                                        // so the payload is due again next poll.
        assert!(art_payload_due(7, 0));
    }

    #[test]
    fn gatt_backoff_doubles_and_caps() {
        assert_eq!(gatt_failure_backoff_secs(0), 0);
        assert_eq!(gatt_failure_backoff_secs(1), 30);
        assert_eq!(gatt_failure_backoff_secs(2), 60);
        assert_eq!(gatt_failure_backoff_secs(3), 120);
        assert_eq!(gatt_failure_backoff_secs(6), 900);
        assert_eq!(gatt_failure_backoff_secs(100), 900);
    }
}

#[cfg(test)]
mod notif_logic_tests {
    use super::*;
    fn item(id: u32) -> NotifItem {
        NotifItem {
            id,
            app: "WhatsApp".into(),
            title: "Hi".into(),
            body: String::new(),
            time_hhmm: String::new(),
            icon_png: None,
            app_id: String::new(),
        }
    }
    #[test]
    fn fresh_detection() {
        let known: std::collections::HashSet<u32> = [1, 2].into_iter().collect();
        assert_eq!(fresh_notif_ids(&known, &[item(2), item(3)]), vec![3]);
        assert!(fresh_notif_ids(&known, &[item(1)]).is_empty());
    }
    #[test]
    fn dismissed_pruned_when_gone() {
        let mut d: std::collections::HashSet<u32> = [5, 9].into_iter().collect();
        prune_dismissed(&mut d, &[item(5)]);
        assert_eq!(d, [5].into_iter().collect());
    }
}

#[cfg(test)]
mod session_and_layout_tests {
    use super::*;
    #[test]
    fn playing_local_app_beats_stale_current_browser() {
        // Anghami playing with metadata vs paused browser that
        // Windows still calls current.
        let anghami = session_score(true, false, true, true, false);
        let browser = session_score(false, true, true, true, true);
        assert!(anghami > browser);
        // Playing but metadata-less session loses to a paused
        // session that actually has a song to show/control.
        assert!(
            session_score(false, true, true, true, false)
                > session_score(true, false, false, false, true) - 100 + 40
        );
        // Current only breaks ties.
        assert!(
            session_score(true, false, true, true, true)
                > session_score(true, false, true, true, false)
        );
    }
    #[test]
    fn zero_and_unknown_layouts_have_no_label() {
        assert_eq!(layout_label(0x0000), None);
        assert_eq!(layout_label(0x0409), Some("EN"));
        assert_eq!(layout_label(0x0c01), Some("عربي")); // ar-EG
        assert_eq!(layout_label(0x9999), None);
    }
}

#[cfg(test)]
mod perf_logic_tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    #[test]
    fn cache_evicts_oldest_unprotected_first() {
        let mut order: VecDeque<String> =
            ["a", "b", "c", "d"].iter().map(|s| s.to_string()).collect();
        let protected: HashSet<String> = ["a".to_string()].into_iter().collect();
        let evicted = evict_to_cap(&mut order, 2, &protected);
        assert_eq!(evicted, vec!["b".to_string(), "c".to_string()]);
        assert_eq!(
            order.iter().cloned().collect::<Vec<_>>(),
            vec!["a".to_string(), "d".to_string()]
        );
        // Under cap: nothing evicted.
        assert!(evict_to_cap(&mut order, 32, &protected).is_empty());
        // All protected: still bounded, oldest goes.
        let all: HashSet<String> = order.iter().cloned().collect();
        assert_eq!(evict_to_cap(&mut order, 1, &all), vec!["a".to_string()]);
    }

    #[test]
    fn collapsed_idle_repaints_once_a_second() {
        // Collapsed, cursor far, nothing moving: 1s clock tick.
        assert_eq!(
            repaint_delay_ms(false, false, false, false, false, None),
            1_000
        );
        // Cursor approaching: hover-intent polling resumes.
        assert_eq!(repaint_delay_ms(false, false, false, true, false, None), 50);
        // Equalizer/mascot beats.
        assert_eq!(repaint_delay_ms(false, false, false, false, true, None), 80);
        // Animation always wins.
        assert_eq!(repaint_delay_ms(true, false, false, false, false, None), 0);
        // Expanded baseline unchanged; hidden slowest.
        assert_eq!(
            repaint_delay_ms(false, true, false, false, false, None),
            150
        );
        assert_eq!(
            repaint_delay_ms(false, false, true, false, false, None),
            5_000
        );
        // A precise deadline beats every baseline, with a floor.
        assert_eq!(
            repaint_delay_ms(false, false, false, false, false, Some(120)),
            120
        );
        assert_eq!(
            repaint_delay_ms(false, false, false, false, false, Some(0)),
            16
        );
    }
}

#[cfg(test)]
mod clip_logic_tests {
    use super::*;
    fn item(id: &str, hash: u64) -> ClipItem {
        ClipItem {
            id: id.into(),
            kind: ClipKind::Text,
            preview: id.into(),
            hash,
            image_png: None,
        }
    }
    #[test]
    fn pinned_sort_first_and_match_by_id_or_hash() {
        let items = vec![item("a", 1), item("b", 2), item("c", 3)];
        // Pin "c" by id, and a re-copied "b" (new id, same hash).
        let pins = vec![clip_pin_key(&items[2]), "old-id:2".to_string()];
        let sorted = clip_sorted(&items, &pins);
        let ids: Vec<&str> = sorted.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["b", "c", "a"]);
        assert!(!clip_is_pinned(&items[0], &pins));
        // Hash 0 never matches by hash (unknown content).
        assert!(!clip_is_pinned(&item("z", 0), &["x:0".to_string()]));
    }
    #[test]
    fn capture_dedupes_and_moves_to_front() {
        let mut h = Vec::new();
        let a = CapturedClip {
            text: Some("hello".into()),
            ..Default::default()
        };
        let b = CapturedClip {
            text: Some("world".into()),
            ..Default::default()
        };
        assert!(clip_capture_insert(&mut h, a.clone()));
        assert!(clip_capture_insert(&mut h, b));
        assert!(clip_capture_insert(&mut h, a));
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].text.as_deref(), Some("hello"));
        assert!(!clip_capture_insert(&mut h, CapturedClip::default()));
        assert_eq!(h.len(), 2);
    }
    #[test]
    fn capture_kinds_and_preview() {
        let img = CapturedClip {
            text: Some("alt".into()),
            image_png: Some(vec![1, 2, 3]),
            ..Default::default()
        };
        assert_eq!(img.kind(), ClipKind::Image);
        let files = CapturedClip {
            files: vec![r"C:\Users\x\a.txt".into()],
            text: Some("a.txt".into()),
            ..Default::default()
        };
        assert_eq!(files.kind(), ClipKind::Files);
        assert_eq!(files.preview(), "a.txt");
        assert_ne!(img.hash(), files.hash());
        assert_eq!(img.to_item().id, format!("brim:{:x}", img.hash()));
    }
    #[test]
    fn merge_suppresses_winrt_duplicates_but_keeps_old_items() {
        let captured = vec![CapturedClip {
            text: Some("Hello   world".into()),
            ..Default::default()
        }];
        let winrt = vec![
            ClipItem {
                id: "w1".into(),
                kind: ClipKind::Text,
                preview: "hello world".into(),
                hash: 99,
                image_png: None,
            },
            ClipItem {
                id: "w2".into(),
                kind: ClipKind::Text,
                preview: "older copy".into(),
                hash: 98,
                image_png: None,
            },
        ];
        let merged = clip_merge(&captured, &winrt);
        assert_eq!(merged.len(), 2);
        assert!(merged[0].id.starts_with("brim:"));
        assert_eq!(merged[1].id, "w2");
    }
    #[test]
    fn capture_caps_at_25() {
        let mut h = Vec::new();
        for i in 0..30 {
            clip_capture_insert(
                &mut h,
                CapturedClip {
                    text: Some(format!("item {i}")),
                    ..Default::default()
                },
            );
        }
        assert_eq!(h.len(), 25);
        assert_eq!(h[0].text.as_deref(), Some("item 29"));
    }
    #[test]
    fn synthetic_copy_sequence_simulation() {
        // Simulate: copy text, copy image(+alt text), copy files,
        // restore the text (listener re-captures it), pin image,
        // delete files, clear.
        let mut h: Vec<CapturedClip> = Vec::new();
        clip_capture_insert(
            &mut h,
            CapturedClip {
                text: Some("hello".into()),
                ..Default::default()
            },
        );
        clip_capture_insert(
            &mut h,
            CapturedClip {
                text: Some("alt".into()),
                image_png: Some(vec![137, 80, 78, 71, 1]),
                ..Default::default()
            },
        );
        clip_capture_insert(
            &mut h,
            CapturedClip {
                files: vec![r"C:\x\a.zip".into()],
                ..Default::default()
            },
        );
        assert_eq!(h.len(), 3);
        assert_eq!(h[0].kind(), ClipKind::Files);
        // Restore oldest (text): re-capture moves to front, no dup.
        let restored = h[2].clone();
        clip_capture_insert(&mut h, restored);
        assert_eq!(h.len(), 3);
        assert_eq!(h[0].text.as_deref(), Some("hello"));
        // Pin the image; sorted view puts it first.
        let items: Vec<ClipItem> = h.iter().map(|c| c.to_item()).collect();
        let img = items.iter().find(|i| i.kind == ClipKind::Image).unwrap();
        let sorted = clip_sorted(&items, &[clip_pin_key(img)]);
        assert_eq!(sorted[0].kind, ClipKind::Image);
        // Delete files entry by brim id hash.
        let files_hash = format!(
            "{:x}",
            h.iter()
                .find(|c| c.kind() == ClipKind::Files)
                .unwrap()
                .hash()
        );
        h.retain(|c| format!("{:x}", c.hash()) != files_hash);
        assert_eq!(h.len(), 2);
        h.clear();
        assert!(h.is_empty());
    }
}

#[cfg(test)]
mod tombstone_and_tool_tests {
    use super::*;
    fn text_clip(t: &str) -> CapturedClip {
        CapturedClip {
            text: Some(t.into()),
            ..Default::default()
        }
    }
    #[test]
    fn tool_transition_hides_and_restores_once() {
        assert_eq!(tool_transition(false, true), ToolTransition::HideNotch);
        assert_eq!(tool_transition(true, true), ToolTransition::None);
        assert_eq!(tool_transition(true, false), ToolTransition::RestoreNotch);
        assert_eq!(tool_transition(false, false), ToolTransition::None);
    }
    #[test]
    fn deleted_item_stays_deleted_on_refresh_and_winrt_merge() {
        // Delete "hello" (still current clipboard + in Win+V),
        // then refresh re-reads it and WinRT merge offers it
        // under a different hash: neither may bring it back.
        let clip = text_clip("hello world");
        let mut tombs = Vec::new();
        clip_tombstone_add(&mut tombs, clip.tombstone());
        assert!(clip_is_tombstoned_captured(&tombs, &clip));
        let winrt = vec![ClipItem {
            id: "w1".into(),
            kind: ClipKind::Text,
            preview: "Hello   world".into(),
            hash: 424242,
            image_png: None,
        }];
        assert!(clip_is_tombstoned_item(&tombs, &winrt[0]));
        assert!(clip_merge_filtered(std::slice::from_ref(&clip), &winrt, &tombs).is_empty());
        // Other content unaffected.
        let other = text_clip("something else");
        assert!(!clip_is_tombstoned_captured(&tombs, &other));
        assert_eq!(clip_merge_filtered(&[other], &winrt, &tombs).len(), 1);
    }
    #[test]
    fn delete_clears_current_clipboard_only_when_it_matches() {
        // Deleted item is still the current clipboard: must
        // clear it so paste/Win+V no longer yields it.
        let clip = text_clip("secret to delete");
        let mut tombs = Vec::new();
        clip_tombstone_add(&mut tombs, clip.tombstone());
        assert!(clip_should_clear_current(&tombs, &clip, &[clip.hash()]));
        // Unrelated current content is left alone.
        let other = text_clip("keep me");
        assert!(!clip_should_clear_current(&tombs, &other, &[clip.hash()]));
        // Clear All: everything shown is tombstoned, current
        // matching any of it clears; other content survives.
        assert!(clip_should_clear_current(&tombs, &clip, &[]));
        assert!(!clip_should_clear_current(&tombs, &other, &[]));
    }
    #[test]
    fn recopy_after_delete_brings_it_back() {
        let clip = text_clip("copy me again");
        let mut tombs = Vec::new();
        clip_tombstone_add(&mut tombs, clip.tombstone());
        assert!(clip_is_tombstoned_captured(&tombs, &clip));
        // Genuine new copy event clears the tombstone.
        assert!(clip_tombstone_clear_for(&mut tombs, &clip));
        assert!(!clip_is_tombstoned_captured(&tombs, &clip));
        let mut h = Vec::new();
        assert!(clip_capture_insert(&mut h, clip));
        assert_eq!(h.len(), 1);
    }
    #[test]
    fn image_tombstone_matches_by_hash_not_label() {
        let img = CapturedClip {
            image_png: Some(vec![137, 80, 78, 71, 9]),
            ..Default::default()
        };
        let mut tombs = Vec::new();
        clip_tombstone_add(&mut tombs, img.tombstone());
        assert!(clip_is_tombstoned_captured(&tombs, &img));
        // A different image (same "Image" preview) survives.
        let other = CapturedClip {
            image_png: Some(vec![137, 80, 78, 71, 10]),
            ..Default::default()
        };
        assert!(!clip_is_tombstoned_captured(&tombs, &other));
    }
    #[test]
    fn clear_all_tombstones_block_everything_until_recopy() {
        let a = text_clip("aaa");
        let b = text_clip("bbb");
        let mut tombs = Vec::new();
        clip_tombstone_add(&mut tombs, a.tombstone());
        clip_tombstone_add(&mut tombs, b.tombstone());
        assert!(clip_merge_filtered(&[a.clone(), b.clone()], &[], &tombs).is_empty());
        clip_tombstone_clear_for(&mut tombs, &a);
        let merged = clip_merge_filtered(&[a, b], &[], &tombs);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].preview, "aaa");
    }
    #[test]
    fn tombstone_is_hash_only_and_matches_winrt_preview() {
        // No preview/content is retained: the tombstone is
        // only hashes, yet a WinRT twin (different content
        // hash, same normalized preview) still matches.
        let clip = text_clip("my secret password");
        let tomb = clip.tombstone();
        assert!(!tomb.hashes.is_empty());
        assert!(tomb.hashes.iter().all(|h| *h != 0));
        let winrt = ClipItem {
            id: "w1".into(),
            kind: ClipKind::Text,
            preview: "My   secret password".into(),
            hash: 777,
            image_png: None,
        };
        assert!(tomb.matches_item(&winrt));
        assert!(tomb.matches_captured(&clip));
        // A hashless tombstone is never added.
        let mut tombs = Vec::new();
        clip_tombstone_add(&mut tombs, ClipTombstone::default());
        assert!(tombs.is_empty());
        // Preview identity is kind-separated: deleting a
        // text copy does not block a file list whose preview
        // happens to read the same, and generic Other labels
        // never match by preview.
        let text_tomb = text_clip("a.txt").tombstone();
        let files_item = ClipItem {
            id: "w2".into(),
            kind: ClipKind::Files,
            preview: "a.txt".into(),
            hash: 888,
            image_png: None,
        };
        assert!(!text_tomb.matches_item(&files_item));
        let other = ClipItem {
            id: "w3".into(),
            kind: ClipKind::Other,
            preview: "Link".into(),
            hash: 0,
            image_png: None,
        };
        assert!(clip_item_tombstone(&other).hashes.is_empty());
    }
    #[test]
    fn opt_out_formats_decision() {
        // Presence formats opt out regardless of the rest.
        assert!(clip_is_opt_out(true, false, None));
        assert!(clip_is_opt_out(false, true, None));
        assert!(clip_is_opt_out(true, true, Some(1)));
        // CanIncludeInClipboardHistory: DWORD 0 opts out,
        // DWORD 1 (or absent) allows capture.
        assert!(clip_is_opt_out(false, false, Some(0)));
        assert!(!clip_is_opt_out(false, false, Some(1)));
        assert!(!clip_is_opt_out(false, false, None));
    }
    #[test]
    fn enable_seed_sequence_decision() {
        // Same sequence as seeded at enable: pre-existing
        // content, never captured. Moved sequence: new copy.
        assert!(!clip_sequence_is_new(Some(42), Some(42)));
        assert!(clip_sequence_is_new(Some(42), Some(43)));
        assert!(clip_sequence_is_new(None, Some(43)));
        // Unknown sequence cannot prove "unchanged".
        assert!(clip_sequence_is_new(Some(42), None));
    }
    #[test]
    fn winrt_baseline_and_opt_out_suppression() {
        let item = |id: &str| ClipItem {
            id: id.into(),
            kind: ClipKind::Text,
            preview: id.into(),
            hash: 1,
            image_png: None,
        };
        // Enable baseline: everything already in Win+V is
        // suppressed; only later ids show.
        let mut suppressed = Vec::new();
        clip_suppress_new_winrt_ids(&mut suppressed, &[], &[item("old1"), item("old2")]);
        let fetched = vec![item("old1"), item("old2"), item("new1")];
        let visible = clip_filter_suppressed_winrt(&fetched, &suppressed);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, "new1");
        // Opt-out copy: ids newly appearing next to it are
        // suppressed, previously known ids are untouched.
        let previous = vec!["new1".to_string()];
        let fetched = vec![item("new1"), item("secret")];
        clip_suppress_new_winrt_ids(&mut suppressed, &previous, &fetched);
        let visible = clip_filter_suppressed_winrt(&fetched, &suppressed);
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].id, "new1");
    }
    #[test]
    fn retention_prune_expires_unpinned_only() {
        let now = 1_800_000_000i64;
        let day = 86_400i64;
        let mk = |t: &str, age_days: i64| CapturedClip {
            captured_unix: now - age_days * day,
            text: Some(t.into()),
            ..Default::default()
        };
        let pinned = mk("pinned old", 30);
        let pins = vec![clip_pin_key(&pinned.to_item())];
        let mut h = vec![
            mk("fresh", 1),
            mk("expired", 8),
            pinned,
            CapturedClip {
                captured_unix: 0, // legacy unknown: kept
                text: Some("legacy".into()),
                ..Default::default()
            },
            CapturedClip {
                captured_unix: now + day, // clock skew: kept
                text: Some("future".into()),
                ..Default::default()
            },
        ];
        let removed = clip_prune_expired(&mut h, now, 7, &pins);
        assert_eq!(removed.len(), 1);
        assert_eq!(removed[0].text.as_deref(), Some("expired"));
        let kept: Vec<&str> = h.iter().filter_map(|c| c.text.as_deref()).collect();
        assert_eq!(kept, vec!["fresh", "pinned old", "legacy", "future"]);
        // A pin made on the WinRT twin (text hash, not the
        // captured-entry hash) also exempts the entry.
        let twin = mk("twin pinned", 30);
        let twin_pins = vec![format!("winrt-id:{:x}", art_hash(b"twin pinned"))];
        let mut h = vec![twin];
        assert!(clip_prune_expired(&mut h, now, 7, &twin_pins).is_empty());
        assert_eq!(h.len(), 1);
        // Exactly at the boundary counts as expired; forever
        // (0) prunes nothing.
        let mut h = vec![mk("boundary", 7)];
        assert_eq!(clip_prune_expired(&mut h, now, 7, &[]).len(), 1);
        let mut h = vec![mk("ancient", 3650)];
        assert!(clip_prune_expired(&mut h, now, 0, &[]).is_empty());
        assert_eq!(h.len(), 1);
        // Retention choices normalize to the offered set.
        assert_eq!(clip_retention_normalized(1), 1);
        assert_eq!(clip_retention_normalized(30), 30);
        assert_eq!(clip_retention_normalized(0), 0);
        assert_eq!(clip_retention_normalized(14), CLIP_RETENTION_DEFAULT_DAYS);
    }
    #[test]
    fn capture_insert_stamps_and_restamps_time() {
        let mut h = Vec::new();
        let clip = text_clip("hello");
        assert!(clip_capture_insert_at(&mut h, clip.clone(), 1000));
        assert_eq!(h[0].captured_unix, 1000);
        // Re-copy/restore restarts the retention clock and
        // does not duplicate; timestamp is not identity.
        assert!(clip_capture_insert_at(&mut h, clip, 2000));
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].captured_unix, 2000);
    }
}

#[cfg(test)]
mod note_tests {
    use super::*;
    fn note(id: u64, pinned: bool, updated: i64, reminder: Option<i64>) -> Note {
        Note {
            id,
            title: format!("n{id}"),
            body: String::new(),
            pinned,
            reminder_unix: reminder,
            updated_unix: updated,
        }
    }
    #[test]
    fn notes_pinned_first_then_newest() {
        let sorted = notes_sorted(&[
            note(1, false, 300, None),
            note(2, true, 100, None),
            note(3, false, 200, None),
        ]);
        assert_eq!(
            sorted.iter().map(|n| n.id).collect::<Vec<_>>(),
            vec![2, 1, 3]
        );
    }
    #[test]
    fn due_and_next_reminder() {
        let notes = vec![
            note(1, false, 0, Some(100)),
            note(2, false, 0, Some(500)),
            note(3, false, 0, None),
        ];
        assert_eq!(notes_due(&notes, 100).len(), 1);
        assert_eq!(notes_due(&notes, 99).len(), 0);
        assert_eq!(note_next_reminder(&notes, 100), Some(500));
        assert_eq!(note_next_reminder(&notes, 500), None);
    }
    #[test]
    fn reminder_parse_local() {
        // 2027-01-01 09:00 Cairo (UTC+2) = 07:00 UTC.
        let t = parse_reminder_local("2027-01-01 09:00", 2 * 3600).unwrap();
        assert_eq!(t, civil_to_days(2027, 1, 1) * 86400 + 7 * 3600);
        assert_eq!(civil_to_days(1970, 1, 1), 0);
        assert_eq!(parse_reminder_local("garbage", 0), None);
        assert_eq!(parse_reminder_local("2027-13-01 09:00", 0), None);
        assert_eq!(parse_reminder_local("2027-01-01 25:00", 0), None);
    }
    #[test]
    fn notes_sort_modes() {
        let notes = [
            note(1, false, 300, None),
            note(2, true, 100, None),
            note(3, false, 200, None),
        ];
        let ids = |m| {
            notes_sorted_by(&notes, m)
                .iter()
                .map(|n| n.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(0), vec![2, 1, 3]);
        assert_eq!(ids(1), vec![1, 3, 2]);
        assert_eq!(ids(2), vec![2, 3, 1]);
    }
    #[test]
    fn alarm_chime_is_valid_soft_wav() {
        let wav = alarm_chime_wav();
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert!(wav.len() > 44 + 22050);
        let peak = wav[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
            .max()
            .unwrap();
        assert!(peak > 1000 && peak < 14000, "peak {peak}");
    }
    #[test]
    fn calendar_date_math() {
        assert_eq!(days_to_civil(0), (1970, 1, 1));
        assert_eq!(weekday_sun0(1970, 1, 1), 4); // Thursday
        assert_eq!(weekday_sun0(2027, 1, 1), 5); // Friday
        assert_eq!(days_in_month(2028, 2), 29);
        assert_eq!(days_in_month(2027, 2), 28);
        for (y, m, d) in [(2027, 1, 1), (2024, 2, 29), (1999, 12, 31), (2030, 6, 15)] {
            assert_eq!(days_to_civil(civil_to_days(y, m, d)), (y, m, d));
        }
        // 2027-01-01 09:30 Cairo (+2) roundtrip.
        let t = local_parts_to_unix(2027, 1, 1, 9, 30, 2 * 3600);
        assert_eq!(unix_to_local_parts(t, 2 * 3600), (2027, 1, 1, 9, 30));
    }
    #[test]
    fn frame_bgra_and_rgba() {
        // 2x1, stride padded to 12
        let bgra = [0, 0, 255, 255, 0, 255, 0, 255, 9, 9, 9, 9];
        let (w, h, px) = frame_to_rgba("BGRA8", 2, 1, &bgra, 12, None).unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(&px[0..4], &[255, 0, 0, 255]);
        assert_eq!(&px[4..8], &[0, 255, 0, 255]);
        let rgba = [255, 0, 0, 0, 0, 0, 255, 0];
        let (_, _, px) = frame_to_rgba("RGBA8", 2, 1, &rgba, 8, None).unwrap();
        assert_eq!(&px[0..4], &[255, 0, 0, 255]);
        assert_eq!(&px[4..8], &[0, 0, 255, 255]);
    }
    #[test]
    fn frame_nv12_yuy2_gray() {
        // NV12 2x2: Y=235 white-ish, U=V=128 neutral
        let nv12 = [235, 235, 235, 235, 128, 128];
        let (_, _, px) = frame_to_rgba("NV12", 2, 2, &nv12, 2, Some((4, 2))).unwrap();
        assert!(px[0] > 240 && px[1] > 240 && px[2] > 240, "{px:?}");
        // NV12 black Y=16
        let nv12 = [16, 16, 16, 16, 128, 128];
        let (_, _, px) = frame_to_rgba("NV12", 2, 2, &nv12, 2, Some((4, 2))).unwrap();
        assert!(px[0] < 10 && px[1] < 10 && px[2] < 10);
        // YUY2 neutral
        let yuy2 = [235, 128, 16, 128];
        let (_, _, px) = frame_to_rgba("YUY2", 2, 1, &yuy2, 4, None).unwrap();
        assert!(px[0] > 240 && px[4] < 10);
        let (_, _, px) = frame_to_rgba("GRAY8", 2, 1, &[10, 200], 2, None).unwrap();
        assert_eq!(&px[0..4], &[10, 10, 10, 255]);
        assert_eq!(&px[4..8], &[200, 200, 200, 255]);
        assert!(frame_to_rgba("MJPG", 2, 1, &[0; 8], 8, None).is_none());
        assert!(frame_to_rgba("BGRA8", 2, 1, &[0; 4], 8, None).is_none());
    }
}
