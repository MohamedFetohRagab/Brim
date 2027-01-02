use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub show_music: bool,
    pub show_notifications: bool,
    pub show_devices: bool,
    pub show_pen: bool,
    pub show_timer: bool,
    pub show_shortcuts: bool,
    pub show_shelf: bool,
    #[serde(default = "default_true")]
    pub show_clipboard: bool,
    /// Clipboard retention days for Brim-captured history:
    /// 1, 7 (default), 30, or 0 = forever. Pinned entries
    /// are exempt. Opt-out (password-manager) copies are
    /// never captured at any setting.
    #[serde(default = "default_clipboard_retention_days")]
    pub clipboard_retention_days: u32,
    #[serde(default = "default_true")]
    pub show_notes: bool,
    #[serde(default = "default_true")]
    pub show_camera: bool,
    #[serde(default = "default_true")]
    pub show_capsule: bool,
    /// Nav page order (reorderable pages only; Settings is
    /// always last). Existing configs without this field
    /// get the default order, Capsule third. Normalized in
    /// `clamp` (dedupe / unknown dropped / missing appended).
    #[serde(default = "default_page_order")]
    pub page_order: Vec<String>,
    /// Capsule Chrome CDP integration consent. Default OFF:
    /// Brim only reads DevToolsActivePort / talks to local
    /// CDP after the user enables it in the Capsule page.
    #[serde(default)]
    pub capsule_chrome_cdp: bool,
    /// Camera save folder; empty = Pictures\Brim default.
    #[serde(default)]
    pub camera_folder: String,
    /// Camera customization (1 Jan 2027).
    #[serde(default = "default_true")]
    pub camera_mirror: bool,
    #[serde(default)]
    pub camera_photo_png: bool,
    /// 0 auto, 1 1080p, 2 720p, 3 480p.
    #[serde(default)]
    pub camera_video_quality: u32,
    #[serde(default)]
    pub camera_grid: bool,
    /// Photo countdown seconds: 0, 3 or 5.
    #[serde(default)]
    pub camera_countdown: u32,
    /// Notes customization (1 Jan 2027).
    #[serde(default)]
    pub notes_color_explicit: bool,
    #[serde(default = "default_notes_color")]
    pub notes_color: [u8; 3],
    #[serde(default = "default_notes_font")]
    pub notes_font_size: f32,
    /// 0 pinned first, 1 newest, 2 oldest.
    #[serde(default)]
    pub notes_sort: u32,
    #[serde(default = "default_true")]
    pub notes_reminder_sound: bool,
    /// Default reminder preset minutes; 0 = off.
    #[serde(default)]
    pub notes_default_reminder_mins: i64,
    /// v15 whole-notch style: classic|acrylic|glass|midnight|light|sunset
    pub style: String,
    /// v15 user-chosen program paths for Shortcuts page.
    pub shortcuts: Vec<String>,
    /// Timer page: custom countdown minutes, finish sound,
    /// pomodoro preset (0 = 25/5, 1 = 50/10). Persisted;
    /// a running timer itself does not survive restart.
    pub timer_minutes: u32,
    pub timer_sound: bool,
    pub pomodoro_preset: u32,
    pub accent: [u8; 3],
    /// v19: true once the user picks an accent color in
    /// Settings > Appearance; until then the style's own
    /// accent is used, so existing installs look unchanged.
    #[serde(default)]
    pub accent_explicit: bool,
    /// v19: file name (inside the config folder) of the user's
    /// idle/sleep GIF, copied there on upload. Empty = default
    /// mascot. `idle_gif_version` bumps on every upload/reset
    /// so the app reloads frames without a restart.
    #[serde(default)]
    pub idle_gif_name: String,
    #[serde(default)]
    pub idle_gif_version: u64,
    pub expanded_width: f32,
    pub expanded_height: f32,
    /// Seconds a new-notification peek stays visible. Default 1.0 (v9;
    /// v8 default 0.5 was too short to read).
    pub notification_peek_secs: f32,
    pub start_with_windows: bool,
    pub mascot_idle_secs: u64,
    pub battery_peek: bool,
    pub mic_indicator: bool,
    /// Keep message text out of the pop-up (screen sharing).
    pub private_notifications: bool,
    /// Slide up into the top edge when idle (Notchi-style), reveal
    /// when the mouse touches the top-center edge. Default OFF
    /// (v14, user request); right-click retract always works.
    pub auto_hide: bool,
    /// True only when the user toggled auto-hide in Settings.
    /// v14 migration: configs saved by older versions carry
    /// auto_hide=true from the old default without the user ever
    /// choosing it; those are forced off on load.
    #[serde(default)]
    pub auto_hide_explicit: bool,
    pub auto_hide_delay_secs: f32,
    /// "windows" (follow Windows time format, default), "12h", "24h".
    pub clock_format: String,
    /// RustyFiles add-on: follow look.json appearance by
    /// default; user can turn it off here (override).
    #[serde(default = "default_true")]
    pub follow_rustyfiles_look: bool,
    /// Context Engine (Phase C): watch text selections in
    /// other apps (UI Automation, debounced) and offer
    /// contextual actions. Default ON; turning it (and
    /// smart clipboard) off stops the worker entirely —
    /// no hooks, no polling. See docs/CONTEXT-ENGINE.md.
    #[serde(default = "default_true")]
    pub smart_selection_enabled: bool,
    /// Context-aware Clipboard page (kind chips + actions)
    /// and clipboard-change refresh. Default ON.
    #[serde(default = "default_true")]
    pub smart_clipboard_enabled: bool,
    /// Show the contextual action card in the notch when
    /// text is selected. Default ON. Off = selections are
    /// not watched at all (the worker's selection source
    /// is not started), even if smart selection is on.
    #[serde(default = "default_true")]
    pub contextual_notch_enabled: bool,
    /// Selection debounce: wait this long after the last
    /// selection gesture before reading the selection.
    #[serde(default = "default_selection_debounce_ms")]
    pub selection_debounce_ms: u64,
    /// Show a preview of the selected/copied text in the
    /// contextual card. Off shows only kind + actions.
    /// Sensitive content is never previewed either way.
    #[serde(default = "default_true")]
    pub context_show_preview: bool,
    /// Max characters of preview in the contextual card.
    #[serde(default = "default_context_max_preview_len")]
    pub context_max_preview_len: usize,
    /// Selections shorter than this (trimmed, chars) are
    /// ignored as accidental.
    #[serde(default = "default_context_min_selection_len")]
    pub context_min_selection_len: usize,
    /// Process image names (e.g. "keepass.exe") whose
    /// selections are never read. Case-insensitive,
    /// ".exe" optional.
    #[serde(default)]
    pub context_excluded_apps: Vec<String>,
    /// Context action ids never offered (e.g. "search",
    /// "qr", "open"). See docs/CONTEXT-ENGINE.md.
    #[serde(default)]
    pub context_disabled_actions: Vec<String>,
    /// Pause all context monitoring: the worker is dropped
    /// (hooks/listener removed) until unpaused. The
    /// Clipboard page keeps its existing capture pipeline;
    /// only the Context Engine sources stop.
    #[serde(default)]
    pub pause_context_monitoring: bool,
}

fn default_true() -> bool {
    true
}
fn default_page_order() -> Vec<String> {
    crate::pages::Page::default_order_ids()
}
fn default_clipboard_retention_days() -> u32 {
    crate::state::CLIP_RETENTION_DEFAULT_DAYS
}

/// Current retention setting, read fresh from brim.json so
/// the clipboard worker honours a Settings change without
/// app.rs having to forward it. Missing/corrupt config
/// falls back to the default (never to "forever").
pub fn clipboard_retention_days() -> u32 {
    let days = std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Config>(&s).ok())
        .map(|c| c.clipboard_retention_days)
        .unwrap_or_else(default_clipboard_retention_days);
    crate::state::clip_retention_normalized(days)
}
fn default_notes_color() -> [u8; 3] {
    [56, 189, 248]
}
fn default_notes_font() -> f32 {
    13.0
}
fn default_selection_debounce_ms() -> u64 {
    350
}
fn default_context_max_preview_len() -> usize {
    80
}
fn default_context_min_selection_len() -> usize {
    3
}

/// Trim, drop empties, dedupe (case-insensitive), cap —
/// for the Context Engine's excluded-apps / disabled-
/// actions lists, whether typed in Settings or hand-edited.
fn normalize_string_list(list: &mut Vec<String>, cap: usize) {
    let mut seen: Vec<String> = Vec::new();
    list.retain_mut(|item| {
        let trimmed = item.trim().to_string();
        if trimmed.is_empty() {
            return false;
        }
        let key = trimmed.to_lowercase();
        if seen.contains(&key) {
            return false;
        }
        seen.push(key);
        *item = trimmed;
        true
    });
    list.truncate(cap);
}

impl Default for Config {
    fn default() -> Self {
        Self {
            show_music: true,
            show_notifications: true,
            show_devices: true,
            show_pen: true,
            show_timer: true,
            show_shortcuts: true,
            show_shelf: true,
            show_clipboard: true,
            clipboard_retention_days: default_clipboard_retention_days(),
            show_notes: true,
            show_camera: true,
            show_capsule: true,
            page_order: default_page_order(),
            capsule_chrome_cdp: false,
            camera_folder: String::new(),
            camera_mirror: true,
            camera_photo_png: false,
            camera_video_quality: 0,
            camera_grid: false,
            camera_countdown: 0,
            notes_color_explicit: false,
            notes_color: default_notes_color(),
            notes_font_size: default_notes_font(),
            notes_sort: 0,
            notes_reminder_sound: true,
            notes_default_reminder_mins: 0,
            style: "classic".to_string(),
            shortcuts: Vec::new(),
            timer_minutes: 25,
            timer_sound: true,
            pomodoro_preset: 0,
            accent: [56, 189, 248],
            accent_explicit: false,
            idle_gif_name: String::new(),
            idle_gif_version: 0,
            expanded_width: crate::theme::EXPANDED_W,
            expanded_height: crate::theme::EXPANDED_H,
            notification_peek_secs: 1.0,
            start_with_windows: false,
            mascot_idle_secs: 90,
            battery_peek: true,
            mic_indicator: true,
            private_notifications: false,
            auto_hide: false,
            auto_hide_explicit: false,
            auto_hide_delay_secs: 5.0,
            clock_format: "windows".to_string(),
            follow_rustyfiles_look: true,
            smart_selection_enabled: true,
            smart_clipboard_enabled: true,
            contextual_notch_enabled: true,
            selection_debounce_ms: default_selection_debounce_ms(),
            context_show_preview: true,
            context_max_preview_len: default_context_max_preview_len(),
            context_min_selection_len: default_context_min_selection_len(),
            context_excluded_apps: Vec::new(),
            context_disabled_actions: Vec::new(),
            pause_context_monitoring: false,
        }
    }
}

/// Settings live in %APPDATA%\Brim so the installed app works
/// from any install folder and uninstall can clean up. Falls back to
/// next-to-exe (portable use) when APPDATA is unavailable.
pub fn config_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.is_empty() {
            return PathBuf::from(appdata).join("Brim");
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.to_path_buf();
        }
    }
    PathBuf::from(".")
}

pub fn config_path() -> PathBuf {
    config_dir().join("brim.json")
}

/// Pen overlay state remembered across opens AND app restarts
/// (31 Dec 2026 user request: reopening the pen keeps the last
/// color). Kept in its own small file beside the config, not in
/// `Config`: the overlay runs on its own thread while the app
/// holds `Config` in memory, so writing the main config from the
/// overlay could be clobbered by (or clobber) a Settings save.
/// Same atomic temp-file + rename save as `Config::save`.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
pub struct PenState {
    /// Index into the overlay palette; 0 = clear red (220,38,38),
    /// the first-run default.
    pub color: usize,
    pub width: f32,
    pub eraser_size: f32,
}

impl Default for PenState {
    fn default() -> Self {
        Self {
            color: 0,
            width: 4.0,
            eraser_size: 100.0,
        }
    }
}

impl PenState {
    fn path() -> PathBuf {
        config_dir().join("pen-state.json")
    }
    pub fn load() -> Self {
        let mut state: Self = crate::persist::load_json(&Self::path());
        state.width = state.width.clamp(1.0, 16.0);
        state.eraser_size = state.eraser_size.clamp(20.0, 200.0);
        state
    }
    pub fn save(&self) {
        if let Err(e) = self.save_inner() {
            crate::log::error(&format!("pen state save failed: {e}"));
        }
    }
    fn save_inner(&self) -> std::io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        crate::persist::save_json(&path, self)
    }
}

/// Brim-local clipboard pins (31 Dec 2026): keys of pinned
/// history items ("<windows-id>:<content-hash>"), kept in
/// their own file like PenState. Windows' own Win+V pin state
/// is NOT exposed by the history API and is deliberately not
/// touched — the user asked for Brim's pin to be its own,
/// while the items themselves stay in sync with Windows.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardPins {
    pub keys: Vec<String>,
}

impl ClipboardPins {
    fn path() -> PathBuf {
        config_dir().join("clipboard-pins.json")
    }
    pub fn load() -> Self {
        let mut pins: Self = crate::persist::load_json(&Self::path());
        pins.keys.truncate(50);
        pins
    }
    pub fn save(&self) {
        let path = Self::path();
        let write = crate::persist::save_json(&path, self);
        if let Err(e) = write {
            crate::log::error(&format!("clipboard pins save failed: {e}"));
        }
    }
}

/// Where the uploaded idle GIF lives (copied into app data so
/// it keeps working if the original file moves).
pub fn idle_gif_path(cfg: &Config) -> Option<PathBuf> {
    if cfg.idle_gif_name.is_empty() {
        None
    } else {
        if cfg.idle_gif_name.contains(['/', '\\']) || cfg.idle_gif_name.contains("..") {
            None
        } else {
            Some(config_dir().join(&cfg.idle_gif_name))
        }
    }
}

/// Pre-rename settings locations ("Tiny Notch", and before
/// that "Tony Notch"), read once on first Brim run so no
/// settings are lost.
fn legacy_config_paths() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.is_empty() {
            let base = PathBuf::from(&appdata);
            v.push(base.join("TinyNotch").join("tiny-notch.json"));
            v.push(base.join("TonyNotch").join("tony-notch.json"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            v.push(dir.join("tiny-notch.json"));
            v.push(dir.join("tony-notch.json"));
        }
    }
    v
}

/// Copy the whole pre-rename data folder (%APPDATA%\TinyNotch,
/// or TonyNotch) into %APPDATA%\Brim on first run — notes,
/// clipboard history/pins, pen state, shelf files, idle GIF —
/// so renaming the folder loses nothing. Only files that do
/// not already exist in the Brim folder are copied; the old
/// folder is left untouched. The old config file itself is
/// copied as brim.json when there is no brim.json yet.
fn migrate_legacy_data_dir() {
    let Ok(appdata) = std::env::var("APPDATA") else {
        return;
    };
    if appdata.is_empty() {
        return;
    }
    let base = PathBuf::from(&appdata);
    let dest = base.join("Brim");
    for legacy_name in ["TinyNotch", "TonyNotch"] {
        let src = base.join(legacy_name);
        if !src.is_dir() {
            continue;
        }
        copy_missing(&src, &dest);
        // The config file was renamed too.
        for old_cfg in ["tiny-notch.json", "tony-notch.json"] {
            let old = src.join(old_cfg);
            let new = dest.join("brim.json");
            if old.is_file() && !new.exists() {
                let _ = std::fs::create_dir_all(&dest);
                let _ = std::fs::copy(&old, &new);
            }
        }
    }
}

fn copy_missing(src: &std::path::Path, dest: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    let _ = std::fs::create_dir_all(dest);
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if to.exists() {
            continue;
        }
        if from.is_dir() {
            copy_missing(&from, &to);
        } else if from.is_file() {
            let _ = std::fs::copy(&from, &to);
        }
    }
}

impl Config {
    pub fn load() -> Self {
        migrate_legacy_data_dir();
        // Corrupt-config preservation (audit R-1): if the file
        // exists but does not parse, move it aside as
        // brim.json.bad instead of silently defaulting
        // over it — the user's settings stay recoverable and
        // the failure is visible in the log.
        if let Ok(raw) = std::fs::read_to_string(config_path()) {
            if serde_json::from_str::<Self>(&raw).is_err() {
                let bad = config_path().with_extension("json.bad");
                crate::log::warn("config file did not parse; preserved as brim.json.bad");
                let _ = std::fs::rename(config_path(), &bad);
            }
        }
        let mut cfg: Self = std::fs::read_to_string(config_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .or_else(|| {
                // Migrate pre-rename Tiny/Tony Notch settings (and the
                // old next-to-exe file) so nothing is lost.
                for legacy in legacy_config_paths() {
                    if legacy == config_path() {
                        continue;
                    }
                    if let Some(cfg) = std::fs::read_to_string(&legacy)
                        .ok()
                        .and_then(|s| serde_json::from_str(&s).ok())
                    {
                        return Some(cfg);
                    }
                }
                None
            })
            .unwrap_or_default();
        // v9 migration: 0.5 was the old untouched default; the
        // user asked for ~1s. A deliberately chosen 0.5 in
        // Settings will be bumped once to 1.0 — acceptable, and
        // the slider still goes down to 0.5 afterwards.
        if (cfg.notification_peek_secs - 0.5).abs() < 0.001 {
            cfg.notification_peek_secs = 1.0;
        }
        // v14: auto-hide defaults OFF. Older configs saved the
        // old default (true) even when the user never touched
        // the toggle, so only an explicit Settings choice keeps it.
        if !cfg.auto_hide_explicit {
            cfg.auto_hide = false;
        }
        // v15 revision: pages felt cramped at the old 420x244
        // default; untouched defaults grow to the roomier size.
        if (cfg.expanded_width - 420.0).abs() < 0.5 && (cfg.expanded_height - 244.0).abs() < 0.5 {
            cfg.expanded_width = crate::theme::EXPANDED_W;
            cfg.expanded_height = crate::theme::EXPANDED_H;
        }
        // 2 Jan 2027: nav moved to the bottom edge, so the
        // untouched 440x268 default shrinks a little.
        if (cfg.expanded_width - 440.0).abs() < 0.5 && (cfg.expanded_height - 268.0).abs() < 0.5 {
            cfg.expanded_height = crate::theme::EXPANDED_H;
        }
        cfg.clamp();
        cfg
    }
    /// Keep sizes in the v3 range even if an old config stored bigger.
    pub fn clamp(&mut self) {
        self.expanded_width = self.expanded_width.clamp(360.0, 560.0);
        self.expanded_height = self.expanded_height.clamp(200.0, 400.0);
        self.notification_peek_secs = self.notification_peek_secs.clamp(0.5, 5.0);
        self.auto_hide_delay_secs = self.auto_hide_delay_secs.clamp(2.0, 30.0);
        self.timer_minutes = self.timer_minutes.clamp(1, 480);
        self.pomodoro_preset = self.pomodoro_preset.min(1);
        self.camera_video_quality = self.camera_video_quality.min(3);
        self.camera_countdown = match self.camera_countdown {
            3 => 3,
            5 => 5,
            _ => 0,
        };
        self.notes_font_size = self.notes_font_size.clamp(11.0, 17.0);
        self.notes_sort = self.notes_sort.min(2);
        self.clipboard_retention_days =
            crate::state::clip_retention_normalized(self.clipboard_retention_days);
        self.page_order = crate::pages::Page::normalized_order(&self.page_order)
            .iter()
            .map(|page| page.id().to_string())
            .collect();
        self.notes_default_reminder_mins = match self.notes_default_reminder_mins {
            15 | 60 | 180 | 1440 => self.notes_default_reminder_mins,
            _ => 0,
        };
        // Context Engine bounds (worker clamps debounce too).
        self.selection_debounce_ms = self.selection_debounce_ms.clamp(50, 2_000);
        self.context_max_preview_len = self.context_max_preview_len.clamp(10, 200);
        self.context_min_selection_len = self.context_min_selection_len.clamp(1, 100);
        normalize_string_list(&mut self.context_excluded_apps, 50);
        normalize_string_list(&mut self.context_disabled_actions, 32);
    }

    /// Context worker sources wanted right now:
    /// (selection, clipboard). Paused = both off (worker
    /// dropped). Selection is only watched when the
    /// contextual card can actually show; clipboard
    /// notifications only matter while the Clipboard page
    /// itself is enabled.
    pub fn context_sources(&self) -> (bool, bool) {
        if self.pause_context_monitoring {
            return (false, false);
        }
        (
            self.smart_selection_enabled && self.contextual_notch_enabled,
            self.smart_clipboard_enabled && self.show_clipboard,
        )
    }
    /// Atomic save (audit R-1): serialize, write to a temp
    /// file in the same directory, flush, then rename over the
    /// real file. A crash/shutdown mid-write can no longer
    /// truncate brim.json and wipe every setting; the
    /// last valid config stays until the new one is complete.
    /// Failures are logged, never silently discarded.
    pub fn save(&self) {
        if let Err(e) = self.save_inner() {
            crate::log::error(&format!("config save failed: {e}"));
        }
    }
    /// Explicit shutdown flush (audit R-5): same atomic,
    /// fsync'd write as `save`, called from tray Quit and
    /// eframe's on_exit so the last settings change is on
    /// disk even if a save was somehow skipped, and the log
    /// shows shutdown reached the flush.
    pub fn flush(&self) {
        self.save();
        crate::log::info("config flushed on shutdown");
    }
    fn save_inner(&self) -> std::io::Result<()> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        crate::persist::save_json(&path, self)
    }
}

/// Brim-captured clipboard history (31 Dec 2026 fix): the
/// WinRT history API denies unpackaged apps on his PC, so
/// every copy is also captured via AddClipboardFormatListener
/// and persisted here (clipboard-history.json) — text, HTML/
/// RTF raw payloads and image PNGs base64'd, file paths as
/// strings. Caps keep the file bounded: 25 entries, images
/// dropped oldest-first past ~8 MB total.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredClip {
    /// Capture time (unix seconds); absent/0 in pre-retention
    /// files, stamped at first load (see ClipboardHistory).
    #[serde(default)]
    pub captured_unix: i64,
    pub text: Option<String>,
    pub html_b64: Option<String>,
    pub rtf_b64: Option<String>,
    pub image_b64: Option<String>,
    pub files: Vec<String>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardHistory {
    pub entries: Vec<StoredClip>,
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(B64[(b[0] >> 2) as usize] as char);
        out.push(B64[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            B64[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            B64[(b[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}
pub fn b64_decode(text: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        match c {
            b'A'..=b'Z' => Some((c - b'A') as u32),
            b'a'..=b'z' => Some((c - b'a' + 26) as u32),
            b'0'..=b'9' => Some((c - b'0' + 52) as u32),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let bytes: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().filter(|&&c| c == b'=').count();
        if pad > 2 {
            return None;
        }
        let mut n: u32 = 0;
        for &c in chunk {
            n = (n << 6) | if c == b'=' { 0 } else { val(c)? };
        }
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

impl From<&crate::state::CapturedClip> for StoredClip {
    fn from(c: &crate::state::CapturedClip) -> Self {
        Self {
            captured_unix: c.captured_unix,
            text: c.text.clone(),
            html_b64: c.html.as_deref().map(b64_encode),
            rtf_b64: c.rtf.as_deref().map(b64_encode),
            image_b64: c.image_png.as_deref().map(b64_encode),
            files: c.files.clone(),
        }
    }
}
impl From<&StoredClip> for crate::state::CapturedClip {
    fn from(s: &StoredClip) -> Self {
        Self {
            captured_unix: s.captured_unix,
            text: s.text.clone(),
            html: s.html_b64.as_deref().and_then(b64_decode),
            rtf: s.rtf_b64.as_deref().and_then(b64_decode),
            image_png: s.image_b64.as_deref().and_then(b64_decode),
            files: s.files.clone(),
        }
    }
}

impl ClipboardHistory {
    fn path() -> PathBuf {
        config_dir().join("clipboard-history.json")
    }
    pub fn load() -> Vec<crate::state::CapturedClip> {
        let stored: Self = std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        // Legacy entries have no timestamp: stamp them now
        // so retention runs from migration, not from an
        // unknown copy date that would delete them on
        // upgrade. The worker saves after load+prune, which
        // persists the stamp.
        let now = crate::state::now_unix();
        stored
            .entries
            .iter()
            .map(crate::state::CapturedClip::from)
            .filter(|c| !c.is_empty())
            .take(25)
            .map(|mut c| {
                if c.captured_unix <= 0 {
                    c.captured_unix = now;
                }
                c
            })
            .collect()
    }
    pub fn save(entries: &[crate::state::CapturedClip]) {
        // Bound total image payload: strip images from the
        // oldest entries first (text/files still restore).
        let mut stored: Vec<StoredClip> = entries.iter().take(25).map(StoredClip::from).collect();
        let mut total: usize = stored
            .iter()
            .map(|e| e.image_b64.as_ref().map_or(0, |s| s.len()))
            .sum();
        for e in stored.iter_mut().rev() {
            if total <= 11_000_000 {
                break;
            }
            if let Some(img) = e.image_b64.take() {
                total -= img.len();
            }
        }
        let history = Self { entries: stored };
        let path = Self::path();
        let write = crate::persist::save_json(&path, &history);
        if let Err(e) = write {
            crate::log::error(&format!("clipboard history save failed: {e}"));
        }
    }
}

/// Deleted-clipboard tombstones (1 Jan 2027): content the
/// user deleted in Brim must not reappear from a refresh
/// re-read or the WinRT merge. Persisted like pins/history.
/// A genuine new copy of the same content clears its
/// tombstone in the worker (re-copy brings it back).
/// Hash-only (audit H2): only identity hashes are stored.
/// `kind`/`preview_norm` are legacy fields from the first
/// tombstone format — read once for migration (the preview
/// is converted to its hash, preserving delete-sync) and
/// never serialized again, so the migrated file retains no
/// deleted content.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredTombstone {
    pub hashes: Vec<String>,
    #[serde(default, skip_serializing)]
    pub kind: String,
    #[serde(default, skip_serializing)]
    pub preview_norm: String,
}

fn tombstone_from_stored(e: &StoredTombstone) -> crate::state::ClipTombstone {
    let mut hashes: Vec<u64> = e
        .hashes
        .iter()
        .filter_map(|h| u64::from_str_radix(h, 16).ok())
        .filter(|h| *h != 0)
        .collect();
    // Legacy preview -> its normalized-preview hash, the
    // same identity hash matching computes from a live
    // item, so old tombstones keep blocking reappearance
    // without the preview text surviving migration.
    if let Some(h) = crate::state::clip_legacy_preview_hash(&e.kind, &e.preview_norm) {
        hashes.push(h);
    }
    hashes.sort_unstable();
    hashes.dedup();
    crate::state::ClipTombstone { hashes }
}

fn stored_from_tombstone(t: &crate::state::ClipTombstone) -> StoredTombstone {
    StoredTombstone {
        hashes: t.hashes.iter().map(|h| format!("{h:x}")).collect(),
        kind: String::new(),
        preview_norm: String::new(),
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardDeleted {
    pub entries: Vec<StoredTombstone>,
}

impl ClipboardDeleted {
    fn path() -> PathBuf {
        config_dir().join("clipboard-deleted.json")
    }
    pub fn load() -> Vec<crate::state::ClipTombstone> {
        let stored: Self = std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let legacy = stored
            .entries
            .iter()
            .any(|e| !e.preview_norm.is_empty() || !e.kind.is_empty());
        let entries: Vec<crate::state::ClipTombstone> = stored
            .entries
            .iter()
            .take(100)
            .map(tombstone_from_stored)
            .filter(|t| !t.hashes.is_empty())
            .collect();
        if legacy {
            // Migrate in place: rewrite hash-only so deleted
            // previews do not linger on disk until the next
            // delete happens to save.
            Self::save(&entries);
        }
        entries
    }
    pub fn save(entries: &[crate::state::ClipTombstone]) {
        let stored = Self {
            entries: entries
                .iter()
                .take(100)
                .map(stored_from_tombstone)
                .collect(),
        };
        let path = Self::path();
        let write = crate::persist::save_json(&path, &stored);
        if let Err(e) = write {
            crate::log::error(&format!("clipboard deleted save failed: {e}"));
        }
    }
}

/// Quick Notes store (1 Jan 2027): notes + reminders in
/// notes.json, atomic save like pins/history.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StoredNote {
    pub id: u64,
    pub title: String,
    pub body: String,
    pub pinned: bool,
    pub reminder_unix: Option<i64>,
    pub updated_unix: i64,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NotesStore {
    pub notes: Vec<StoredNote>,
}
impl NotesStore {
    fn path() -> PathBuf {
        config_dir().join("notes.json")
    }
    pub fn load() -> Vec<crate::state::Note> {
        let stored: Self = std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        stored
            .notes
            .into_iter()
            .take(200)
            .map(|n| crate::state::Note {
                id: n.id,
                title: n.title,
                body: n.body,
                pinned: n.pinned,
                reminder_unix: n.reminder_unix,
                updated_unix: n.updated_unix,
            })
            .collect()
    }
    pub fn save(notes: &[crate::state::Note]) {
        let stored = Self {
            notes: notes
                .iter()
                .take(200)
                .map(|n| StoredNote {
                    id: n.id,
                    title: n.title.clone(),
                    body: n.body.clone(),
                    pinned: n.pinned,
                    reminder_unix: n.reminder_unix,
                    updated_unix: n.updated_unix,
                })
                .collect(),
        };
        let path = Self::path();
        let write = crate::persist::save_json(&path, &stored);
        if let Err(e) = write {
            crate::log::error(&format!("notes save failed: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_hide_defaults_off() {
        let cfg = Config::default();
        assert!(!cfg.auto_hide);
        assert!(!cfg.auto_hide_explicit);
        assert!(cfg.show_notifications);
    }
    #[test]
    fn config_roundtrip_preserves_fields() {
        let cfg = Config {
            style: "glass".to_string(),
            ..Default::default()
        };
        let text = serde_json::to_string_pretty(&cfg).unwrap();
        let back: Config = serde_json::from_str(&text).unwrap();
        assert_eq!(back.style, "glass");
    }
    #[test]
    fn page_order_defaults_capsule_third_and_roundtrips() {
        // Existing config without the field: Capsule third.
        let old: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(old.page_order[2], "capsule");
        assert_eq!(old.page_order.len(), 11);
        // Custom order persists through save/load JSON.
        let mut cfg = Config::default();
        crate::pages::move_in_order(&mut cfg.page_order, "notes", 0);
        let text = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&text).unwrap();
        assert_eq!(back.page_order, cfg.page_order);
        assert_eq!(back.page_order[0], "notes");
    }
    #[test]
    fn page_order_clamp_normalizes() {
        let mut cfg = Config {
            page_order: vec![
                "camera".into(),
                "camera".into(),
                "bogus".into(),
                "settings".into(),
            ],
            ..Default::default()
        };
        cfg.clamp();
        assert_eq!(cfg.page_order.len(), 11);
        assert_eq!(cfg.page_order[0], "camera");
        assert_eq!(cfg.page_order[1], "music");
        assert!(!cfg.page_order.iter().any(|id| id == "settings"));
    }
    #[test]
    fn legacy_config_with_removed_fields_loads() {
        // Pre-removal configs carry show_water / water_enabled /
        // water_interval_minutes and "water" in page_order. No
        // deny_unknown_fields, so serde ignores the fields, and
        // clamp's normalization drops the unknown page id.
        let mut cfg: Config = serde_json::from_str(
            r#"{"show_water":false,"water_enabled":true,"water_interval_minutes":45,
                "page_order":["music","water","notes"]}"#,
        )
        .unwrap();
        cfg.clamp();
        assert_eq!(cfg.page_order.len(), 11);
        assert!(!cfg.page_order.iter().any(|id| id == "water"));
        assert_eq!(cfg.page_order[0], "music");
        assert_eq!(cfg.page_order[1], "notes");
    }
    #[test]
    fn pen_state_defaults_and_roundtrip() {
        // First run: clear red (palette index 0), width 4, eraser 100.
        let d = PenState::default();
        assert_eq!(d.color, 0);
        assert_eq!(d.width, 4.0);
        assert_eq!(d.eraser_size, 100.0);
        let state = PenState {
            color: 1,
            width: 7.0,
            eraser_size: 60.0,
        };
        let text = serde_json::to_string_pretty(&state).unwrap();
        let back: PenState = serde_json::from_str(&text).unwrap();
        assert_eq!(back.color, 1);
        assert_eq!(back.width, 7.0);
        assert_eq!(back.eraser_size, 60.0);
        // Partial/old file fills the rest from defaults.
        let partial: PenState = serde_json::from_str(r#"{"color":3}"#).unwrap();
        assert_eq!(partial.color, 3);
        assert_eq!(partial.width, 4.0);
    }
    #[test]
    fn old_config_without_explicit_flag_parses() {
        // Pre-v14 config JSON has no auto_hide_explicit field.
        let cfg: Config = serde_json::from_str(r#"{"auto_hide":true}"#).unwrap();
        assert!(cfg.auto_hide);
        assert!(!cfg.auto_hide_explicit); // load() forces it off
    }
    #[test]
    fn b64_roundtrip_and_rejects_garbage() {
        for data in [
            &b""[..],
            b"f",
            b"fo",
            b"foo",
            b"hello world",
            &[0u8, 255, 1, 254, 2][..],
        ] {
            assert_eq!(b64_decode(&b64_encode(data)).as_deref(), Some(data));
        }
        assert_eq!(b64_decode("!!!"), None);
        assert_eq!(b64_decode("abc"), None);
    }
    #[test]
    fn clipboard_history_entry_roundtrip() {
        let clip = crate::state::CapturedClip {
            captured_unix: 1_800_000_000,
            text: Some("héllo".into()),
            html: Some(b"<b>x</b>".to_vec()),
            rtf: None,
            image_png: Some(vec![137, 80, 78, 71]),
            files: vec![r"C:\a\b.txt".into()],
        };
        let stored = StoredClip::from(&clip);
        let text = serde_json::to_string(&stored).unwrap();
        let back: StoredClip = serde_json::from_str(&text).unwrap();
        assert_eq!(crate::state::CapturedClip::from(&back), clip);
    }

    #[test]
    fn clipboard_deleted_roundtrip_is_hash_only() {
        let tomb = crate::state::ClipTombstone {
            hashes: vec![0xabc123, 0xdef456],
        };
        let text = serde_json::to_string(&stored_from_tombstone(&tomb)).unwrap();
        // No preview/content fields are ever written.
        assert!(!text.contains("preview"), "{text}");
        assert!(!text.contains("kind"), "{text}");
        let back: StoredTombstone = serde_json::from_str(&text).unwrap();
        assert_eq!(tombstone_from_stored(&back), tomb);
    }
    #[test]
    fn legacy_tombstone_preview_migrates_to_hash() {
        // Pre-audit file: preview retained on disk. Migration
        // converts it to the normalized-preview hash (so the
        // deleted item still cannot reappear) and the
        // re-serialized form contains no preview text.
        let legacy: StoredTombstone = serde_json::from_str(
            r#"{"hashes":["abc123"],"kind":"text","preview_norm":"my secret password"}"#,
        )
        .unwrap();
        let tomb = tombstone_from_stored(&legacy);
        assert!(tomb.hashes.contains(&0xabc123));
        let preview_hash =
            crate::state::clip_legacy_preview_hash("text", "my secret password").unwrap();
        assert!(tomb.hashes.contains(&preview_hash));
        let migrated = serde_json::to_string(&stored_from_tombstone(&tomb)).unwrap();
        assert!(!migrated.contains("secret"), "{migrated}");
        assert!(!migrated.contains("preview_norm"), "{migrated}");
        // Preview-only legacy tombstone survives as hash-only.
        let only: StoredTombstone =
            serde_json::from_str(r#"{"hashes":[],"kind":"files","preview_norm":"a.txt"}"#).unwrap();
        assert_eq!(tombstone_from_stored(&only).hashes.len(), 1);
    }
    #[test]
    fn clipboard_retention_defaults_and_legacy_config() {
        assert_eq!(
            Config::default().clipboard_retention_days,
            crate::state::CLIP_RETENTION_DEFAULT_DAYS
        );
        // Config written before the field existed -> 7 days.
        let cfg: Config = serde_json::from_str(r#"{"show_clipboard":true}"#).unwrap();
        assert_eq!(
            cfg.clipboard_retention_days,
            crate::state::CLIP_RETENTION_DEFAULT_DAYS
        );
        // Stored choice round-trips; clamp normalizes junk.
        let mut cfg = Config {
            clipboard_retention_days: 30,
            ..Default::default()
        };
        let back: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(back.clipboard_retention_days, 30);
        cfg.clipboard_retention_days = 14;
        cfg.clamp();
        assert_eq!(
            cfg.clipboard_retention_days,
            crate::state::CLIP_RETENTION_DEFAULT_DAYS
        );
        cfg.clipboard_retention_days = 0; // forever stays
        cfg.clamp();
        assert_eq!(cfg.clipboard_retention_days, 0);
    }
    #[test]
    fn context_defaults_for_old_config_and_roundtrip() {
        // Config written before Phase C: selection + smart
        // clipboard + contextual card ON, not paused.
        let old: Config = serde_json::from_str(r#"{"show_clipboard":true}"#).unwrap();
        assert!(old.smart_selection_enabled);
        assert!(old.smart_clipboard_enabled);
        assert!(old.contextual_notch_enabled);
        assert_eq!(old.selection_debounce_ms, 350);
        assert!(old.context_show_preview);
        assert_eq!(old.context_max_preview_len, 80);
        assert_eq!(old.context_min_selection_len, 3);
        assert!(old.context_excluded_apps.is_empty());
        assert!(old.context_disabled_actions.is_empty());
        assert!(!old.pause_context_monitoring);
        assert_eq!(old.context_sources(), (true, true));

        // Stored choices round-trip.
        let cfg = Config {
            smart_selection_enabled: false,
            selection_debounce_ms: 600,
            context_excluded_apps: vec!["keepass.exe".into()],
            context_disabled_actions: vec!["search".into()],
            pause_context_monitoring: true,
            ..Default::default()
        };
        let back: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert!(!back.smart_selection_enabled);
        assert_eq!(back.selection_debounce_ms, 600);
        assert_eq!(back.context_excluded_apps, ["keepass.exe"]);
        assert_eq!(back.context_disabled_actions, ["search"]);
        assert!(back.pause_context_monitoring);
        // Paused = no sources, whatever the toggles say.
        assert_eq!(back.context_sources(), (false, false));
    }
    #[test]
    fn context_clamp_and_sources() {
        let mut cfg = Config {
            selection_debounce_ms: 10,
            context_max_preview_len: 10_000,
            context_min_selection_len: 0,
            context_excluded_apps: vec![
                " Chrome.exe ".into(),
                "chrome.EXE".into(),
                "".into(),
                "code.exe".into(),
            ],
            ..Default::default()
        };
        cfg.clamp();
        assert_eq!(cfg.selection_debounce_ms, 50);
        assert_eq!(cfg.context_max_preview_len, 200);
        assert_eq!(cfg.context_min_selection_len, 1);
        assert_eq!(cfg.context_excluded_apps, ["Chrome.exe", "code.exe"]);
        // Card off = selection not watched; clipboard page
        // off = no clipboard notifications wanted.
        cfg.contextual_notch_enabled = false;
        cfg.show_clipboard = false;
        assert_eq!(cfg.context_sources(), (false, false));
        cfg.contextual_notch_enabled = true;
        assert_eq!(cfg.context_sources(), (true, false));
    }
    #[test]
    fn legacy_history_entry_without_timestamp_parses() {
        let stored: StoredClip = serde_json::from_str(r#"{"text":"old copy","files":[]}"#).unwrap();
        assert_eq!(stored.captured_unix, 0);
        assert_eq!(
            crate::state::CapturedClip::from(&stored).text.as_deref(),
            Some("old copy")
        );
    }
}
