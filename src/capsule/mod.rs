//! Brim Capsule: desktop-environment capture & restoration.
//!
//! A capsule stores *references* (executable paths, document
//! paths, tab URLs/titles, window geometry) — never document
//! contents, cookies, passwords or tokens. Persistence is
//! versioned JSON through the shared atomic helper
//! (`capsules.json` beside the config); no database, no cloud.
//!
//! Platform work lives in `crate::win::capsule` (window
//! enumeration / launch / layout) and `chrome` (local CDP
//! adapter). This module is platform-independent: model,
//! validation, planning and report types, all unit-tested.

pub mod chrome;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_CAPSULES: usize = 50;
pub const MAX_APPS: usize = 64;
pub const MAX_WINDOWS_PER_APP: usize = 32;
pub const MAX_TABS: usize = 200;
pub const MAX_FILES: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowState {
    #[default]
    Normal,
    Maximized,
    Minimized,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorInfo {
    /// Windows device name (e.g. `\\.\DISPLAY1`); empty when unknown.
    pub device: String,
    /// Monitor rect [left, top, right, bottom] in physical px.
    pub rect: [i32; 4],
    /// Work-area rect (taskbar excluded).
    pub work_rect: [i32; 4],
    /// DPI scale at capture (1.0 = 96 dpi).
    pub dpi_scale: f32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowEntry {
    pub title: String,
    /// Normal (restored) rect [left, top, right, bottom], physical px.
    pub rect: [i32; 4],
    pub state: WindowState,
    pub monitor: MonitorInfo,
    /// Live HWND at capture time. Never persisted: handles are
    /// meaningless across sessions, and trusting a stored one
    /// would be a bug (and a small security smell).
    #[serde(skip)]
    pub hwnd: isize,
    #[serde(skip)]
    pub pid: u32,
}

impl WindowEntry {
    #[allow(dead_code)]
    pub fn width(&self) -> i32 {
        (self.rect[2] - self.rect[0]).max(0)
    }
    #[allow(dead_code)]
    pub fn height(&self) -> i32 {
        (self.rect[3] - self.rect[1]).max(0)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FileEntry {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppEntry {
    pub id: String,
    pub app_name: String,
    pub exe_path: String,
    pub windows: Vec<WindowEntry>,
    pub files: Vec<FileEntry>,
}

impl AppEntry {
    pub fn exe_file_name(&self) -> String {
        std::path::Path::new(&self.exe_path)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
    pub fn is_browser(&self) -> bool {
        is_browser_exe(&self.exe_file_name())
    }
}

pub fn is_browser_exe(file_name: &str) -> bool {
    matches!(
        file_name.to_ascii_lowercase().as_str(),
        "chrome.exe" | "msedge.exe" | "brave.exe" | "chromium.exe" | "vivaldi.exe" | "opera.exe"
    )
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabEntry {
    pub url: String,
    pub title: String,
    pub position: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserWindow {
    pub tabs: Vec<TabEntry>,
    /// Geometry of the matching OS window when it could be
    /// associated; `None` when CDP gave tabs without a window.
    pub window: Option<WindowEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserSession {
    pub browser: String,
    pub exe_path: String,
    pub windows: Vec<BrowserWindow>,
    /// True when tab info could not be retrieved (CDP
    /// unavailable / not consented) and only the OS window
    /// was captured. The UI says so; we never pretend a
    /// partial capture is complete.
    pub partial: bool,
    pub note: String,
}

impl BrowserSession {
    pub fn tab_count(&self) -> usize {
        self.windows.iter().map(|w| w.tabs.len()).sum()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Capsule {
    pub id: String,
    pub name: String,
    pub description: String,
    pub schema_version: u32,
    pub created_unix: i64,
    pub updated_unix: i64,
    pub apps: Vec<AppEntry>,
    pub browser_sessions: Vec<BrowserSession>,
}

impl Capsule {
    pub fn app_count(&self) -> usize {
        self.apps.len() + self.browser_sessions.len()
    }
    pub fn file_count(&self) -> usize {
        self.apps.iter().map(|a| a.files.len()).sum()
    }
    pub fn tab_count(&self) -> usize {
        self.browser_sessions.iter().map(|s| s.tab_count()).sum()
    }
    /// Files that no longer exist (overview "1 file moved").
    pub fn missing_files(&self) -> usize {
        self.apps
            .iter()
            .flat_map(|a| &a.files)
            .filter(|f| !std::path::Path::new(&f.path).exists())
            .count()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CapsuleStore {
    pub schema_version: u32,
    pub capsules: Vec<Capsule>,
}

impl CapsuleStore {
    fn path() -> PathBuf {
        crate::config::config_dir().join("capsules.json")
    }
    pub fn load() -> Self {
        let mut store: Self = crate::persist::load_json(&Self::path());
        if store.schema_version > SCHEMA_VERSION {
            // Newer file than this build understands: keep the
            // capsules we can parse but do not rewrite the file
            // in an older shape on the next save without the
            // user acting — load is read-only here.
            crate::log::warn("capsules.json schema newer than this build; loading best-effort");
        }
        store.capsules.truncate(MAX_CAPSULES);
        for c in &mut store.capsules {
            sanitize(c);
        }
        store
    }
    pub fn save(&self) {
        let mut out = self.clone();
        out.schema_version = SCHEMA_VERSION;
        out.capsules.truncate(MAX_CAPSULES);
        for c in &mut out.capsules {
            sanitize(c);
        }
        if let Err(e) = crate::persist::save_json(&Self::path(), &out) {
            crate::log::error(&format!("capsules save failed: {e}"));
        }
    }
}

/// Bound + clean untrusted stored data before use. Stored
/// executable paths are validated again at restore time;
/// here we only enforce shape/size sanity.
pub fn sanitize(c: &mut Capsule) {
    c.name = clean_text(&c.name, 80);
    if c.name.is_empty() {
        c.name = "Capsule".into();
    }
    c.description = clean_text(&c.description, 200);
    c.apps.truncate(MAX_APPS);
    for app in &mut c.apps {
        app.app_name = clean_text(&app.app_name, 80);
        app.exe_path = clean_path(&app.exe_path);
        app.windows.truncate(MAX_WINDOWS_PER_APP);
        for w in &mut app.windows {
            w.title = clean_text(&w.title, 300);
            w.hwnd = 0;
            w.pid = 0;
            if !(0.25..=4.0).contains(&w.monitor.dpi_scale) {
                w.monitor.dpi_scale = 1.0;
            }
        }
        app.files.truncate(MAX_FILES);
        app.files.retain(|f| !clean_path(&f.path).is_empty());
        for f in &mut app.files {
            f.path = clean_path(&f.path);
            f.name = clean_text(&f.name, 160);
        }
    }
    let mut tabs_left = MAX_TABS;
    for s in &mut c.browser_sessions {
        s.browser = clean_text(&s.browser, 60);
        s.exe_path = clean_path(&s.exe_path);
        s.note = clean_text(&s.note, 200);
        for w in &mut s.windows {
            w.tabs.retain(|t| restorable_url(&t.url));
            w.tabs.truncate(tabs_left);
            tabs_left = tabs_left.saturating_sub(w.tabs.len());
            for t in &mut w.tabs {
                t.title = clean_text(&t.title, 300);
            }
        }
    }
}

fn clean_text(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect::<String>()
        .trim()
        .to_string()
}

fn clean_path(s: &str) -> String {
    let s: String = s.chars().filter(|c| *c != '\0').take(1024).collect();
    s.trim().to_string()
}

/// Only web URLs are restored as tabs. Internal pages
/// (chrome://, about:, devtools://, extension pages) and
/// credential-bearing URLs are never stored/restored.
pub fn restorable_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return false;
    }
    // Reject userinfo (user:pass@host) — credentials must
    // never be persisted in a capsule.
    let after_scheme = &url[url.find("://").map(|i| i + 3).unwrap_or(0)..];
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    !authority.contains('@') && !authority.is_empty() && url.len() <= 4096
}

/// A launchable executable path: absolute, .exe/.lnk/.bat/.cmd
/// is *not* enough — batch files are excluded (arbitrary
/// script), only real executables and shortcuts.
pub fn launchable_exe(path: &str) -> bool {
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        return false;
    }
    matches!(
        p.extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .as_deref(),
        Some("exe") | Some("lnk")
    )
}

pub fn new_id(prefix: &str) -> String {
    let now = crate::state::now_unix();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("{prefix}-{now:x}-{nanos:x}")
}

/// Group captured windows by executable into app entries,
/// preserving first-seen order. Browser windows are returned
/// separately by the caller when a browser session exists;
/// here they group like any app (fallback partial capture).
pub fn group_windows(windows: Vec<(String, String, WindowEntry)>) -> Vec<AppEntry> {
    // (exe_path, app_name, window)
    let mut apps: Vec<AppEntry> = Vec::new();
    for (exe, name, win) in windows {
        if let Some(app) = apps
            .iter_mut()
            .find(|a| a.exe_path.eq_ignore_ascii_case(&exe))
        {
            if app.windows.len() < MAX_WINDOWS_PER_APP {
                app.windows.push(win);
            }
        } else if apps.len() < MAX_APPS {
            apps.push(AppEntry {
                id: new_id("app"),
                app_name: name,
                exe_path: exe,
                windows: vec![win],
                files: Vec::new(),
            });
        }
    }
    for app in &mut apps {
        app.files = files_from_titles(app);
    }
    apps
}

/// Document identification, honestly bounded: Windows does
/// not expose "the open document" for arbitrary apps. We
/// only record a file when a window title contains a full
/// absolute path to an existing file. Anything else restores
/// at Level 1 (launch the app) and the report says so.
fn files_from_titles(app: &AppEntry) -> Vec<FileEntry> {
    let mut out: Vec<FileEntry> = Vec::new();
    for w in &app.windows {
        if let Some(path) = absolute_path_in(&w.title) {
            if std::path::Path::new(&path).is_file()
                && !out.iter().any(|f| f.path.eq_ignore_ascii_case(&path))
            {
                let name = std::path::Path::new(&path)
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                out.push(FileEntry { path, name });
            }
        }
    }
    out.truncate(MAX_FILES);
    out
}

fn absolute_path_in(title: &str) -> Option<String> {
    // Find "X:\" then take until a title separator.
    let bytes = title.as_bytes();
    for i in 0..bytes.len().saturating_sub(2) {
        if bytes[i].is_ascii_alphabetic() && bytes[i + 1] == b':' && bytes[i + 2] == b'\\' {
            let rest = &title[i..];
            let end = rest
                .find(" - ")
                .unwrap_or(rest.len())
                .min(rest.find(" | ").unwrap_or(rest.len()));
            let cand = rest[..end].trim().trim_matches('"');
            if cand.len() > 3 {
                return Some(cand.to_string());
            }
        }
    }
    None
}

/// Clamp a stored window rect onto the current monitors.
/// If the original monitor still exists (by device name),
/// keep absolute coordinates (clamped into its work area).
/// Otherwise map the position proportionally into the
/// primary work area. Size is DPI-adjusted. The result is
/// always fully inside some work area — never off-desktop.
pub fn clamp_rect(rect: [i32; 4], origin: &MonitorInfo, monitors: &[MonitorInfo]) -> [i32; 4] {
    if monitors.is_empty() {
        return rect;
    }
    let target = monitors
        .iter()
        .find(|m| !origin.device.is_empty() && m.device == origin.device)
        .unwrap_or(&monitors[0]);
    let work = if target.work_rect[2] > target.work_rect[0] {
        target.work_rect
    } else {
        target.rect
    };
    let dpi_ratio = if origin.dpi_scale > 0.0 {
        target.dpi_scale / origin.dpi_scale
    } else {
        1.0
    };
    let mut w = ((rect[2] - rect[0]) as f32 * dpi_ratio).round() as i32;
    let mut h = ((rect[3] - rect[1]) as f32 * dpi_ratio).round() as i32;
    w = w.clamp(160, (work[2] - work[0]).max(160));
    h = h.clamp(100, (work[3] - work[1]).max(100));
    // Proportional position within the origin work area when
    // the monitor changed; absolute when it is the same one.
    let (mut x, mut y) = if target.device == origin.device && !origin.device.is_empty() {
        (rect[0], rect[1])
    } else {
        let ow = origin.work_rect;
        let fx = if ow[2] > ow[0] {
            (rect[0] - ow[0]) as f32 / (ow[2] - ow[0]) as f32
        } else {
            0.1
        };
        let fy = if ow[3] > ow[1] {
            (rect[1] - ow[1]) as f32 / (ow[3] - ow[1]) as f32
        } else {
            0.1
        };
        (
            work[0] + (fx.clamp(0.0, 1.0) * (work[2] - work[0]) as f32) as i32,
            work[1] + (fy.clamp(0.0, 1.0) * (work[3] - work[1]) as f32) as i32,
        )
    };
    x = x.clamp(work[0], (work[2] - w).max(work[0]));
    y = y.clamp(work[1], (work[3] - h).max(work[1]));
    [x, y, x + w, y + h]
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RestoreMode {
    #[default]
    All,
    MissingOnly,
    Selected,
    /// Close matching existing windows first — only after
    /// explicit UI confirmation, via WM_CLOSE, never force.
    Clean,
}

#[derive(Clone, Debug, Default)]
pub struct RestoreStep {
    pub label: String,
    pub state: StepState,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StepState {
    #[default]
    Pending,
    Running,
    Done,
    Warning,
    Failed,
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportStatus {
    Restored,
    Failed,
    Skipped,
    Warning,
}

/// One row in the restore report: an app/program, its
/// outcome mark, and an optional SHORT note shown beside
/// it (never a paragraph below the list).
#[derive(Clone, Debug)]
pub struct ReportEntry {
    pub label: String,
    pub note: Option<String>,
    pub status: ReportStatus,
}

impl ReportEntry {
    pub fn new(status: ReportStatus, label: impl Into<String>, note: Option<String>) -> Self {
        Self {
            label: label.into(),
            note: note.filter(|n| !n.trim().is_empty()),
            status,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RestoreReport {
    pub entries: Vec<ReportEntry>,
    /// Warnings are counted separately: one can attach to
    /// an app that still restored (e.g. window not
    /// arranged), so it is not always its own row.
    pub warning_count: usize,
    pub cancelled: bool,
}

impl RestoreReport {
    pub fn push(&mut self, status: ReportStatus, label: impl Into<String>, note: Option<String>) {
        self.entries.push(ReportEntry::new(status, label, note));
    }

    fn count(&self, status: ReportStatus) -> usize {
        self.entries.iter().filter(|e| e.status == status).count()
    }

    pub fn summary(&self) -> String {
        if self.cancelled {
            return "Restore cancelled".into();
        }
        format!(
            "{} restored · {} skipped · {} warnings · {} failed",
            self.count(ReportStatus::Restored),
            self.count(ReportStatus::Skipped),
            self.warning_count,
            self.count(ReportStatus::Failed)
        )
    }
}

/// Short note for beside the app/file name in the report.
/// Technical detail goes to the log only.
pub fn short_error_note(err: &std::io::Error) -> String {
    use std::io::ErrorKind::*;
    match err.kind() {
        NotFound => "not found — moved or deleted?".into(),
        PermissionDenied => "no permission to open".into(),
        _ => "couldn't open — still installed?".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(device: &str, rect: [i32; 4], dpi: f32) -> MonitorInfo {
        MonitorInfo {
            device: device.into(),
            rect,
            work_rect: [rect[0], rect[1], rect[2], rect[3] - 48],
            dpi_scale: dpi,
        }
    }

    #[test]
    fn clamp_keeps_window_on_desktop_when_monitor_gone() {
        let origin = mon(r"\\.\DISPLAY2", [1920, 0, 3840, 1080], 1.0);
        let now = vec![mon(r"\\.\DISPLAY1", [0, 0, 1920, 1080], 1.0)];
        let out = clamp_rect([3000, 200, 3800, 900], &origin, &now);
        assert!(out[0] >= 0 && out[2] <= 1920, "{out:?}");
        assert!(out[1] >= 0 && out[3] <= 1032, "{out:?}");
    }

    #[test]
    fn clamp_same_monitor_and_dpi_scaling() {
        let origin = mon(r"\\.\DISPLAY1", [0, 0, 1920, 1080], 1.0);
        let now = vec![mon(r"\\.\DISPLAY1", [0, 0, 2560, 1440], 1.5)];
        let out = clamp_rect([100, 100, 900, 700], &origin, &now);
        assert_eq!(out, [100, 100, 1300, 1000]);
    }

    #[test]
    fn urls_reject_internal_and_credentials() {
        assert!(restorable_url("https://example.com/a?b=1"));
        assert!(!restorable_url("chrome://settings"));
        assert!(!restorable_url("about:blank"));
        assert!(!restorable_url("https://user:pass@example.com/"));
        assert!(!restorable_url("file:///C:/secret.txt"));
        assert!(!restorable_url("javascript:alert(1)"));
    }

    #[test]
    fn sanitize_drops_bad_tabs_and_handles() {
        let mut c = Capsule {
            name: " Study ".into(),
            apps: vec![AppEntry {
                app_name: "Word".into(),
                exe_path: r"C:\Office\WINWORD.EXE".into(),
                windows: vec![WindowEntry {
                    title: "Notes".into(),
                    hwnd: 123,
                    pid: 9,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            browser_sessions: vec![BrowserSession {
                browser: "Chrome".into(),
                windows: vec![BrowserWindow {
                    tabs: vec![
                        TabEntry {
                            url: "https://example.com".into(),
                            title: "ok".into(),
                            position: 0,
                        },
                        TabEntry {
                            url: "chrome://extensions".into(),
                            title: "no".into(),
                            position: 1,
                        },
                    ],
                    window: None,
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        sanitize(&mut c);
        assert_eq!(c.name, "Study");
        assert_eq!(c.apps[0].windows[0].hwnd, 0);
        assert_eq!(c.tab_count(), 1);
    }

    #[test]
    fn store_roundtrip_versioned() {
        let store = CapsuleStore {
            schema_version: SCHEMA_VERSION,
            capsules: vec![Capsule {
                id: "cap-1".into(),
                name: "Study".into(),
                schema_version: SCHEMA_VERSION,
                ..Default::default()
            }],
        };
        let text = serde_json::to_string(&store).unwrap();
        let back: CapsuleStore = serde_json::from_str(&text).unwrap();
        assert_eq!(back.capsules[0].name, "Study");
        // Old/partial JSON still parses.
        let old: CapsuleStore = serde_json::from_str(r#"{"capsules":[{"name":"Old"}]}"#).unwrap();
        assert_eq!(old.capsules[0].name, "Old");
    }

    #[test]
    fn launchable_exe_rules() {
        assert!(launchable_exe(r"C:\Apps\thing.exe"));
        assert!(launchable_exe(r"C:\Apps\thing.lnk"));
        assert!(!launchable_exe(r"C:\Apps\evil.bat"));
        assert!(!launchable_exe("relative.exe"));
        assert!(!launchable_exe(r"C:\Apps\doc.pdf"));
    }

    #[test]
    fn group_windows_by_exe() {
        let w = |t: &str| WindowEntry {
            title: t.into(),
            ..Default::default()
        };
        let apps = group_windows(vec![
            (r"C:\a\chrome.exe".into(), "Chrome".into(), w("one")),
            (r"C:\a\CHROME.EXE".into(), "Chrome".into(), w("two")),
            (r"C:\b\code.exe".into(), "Code".into(), w("three")),
        ]);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].windows.len(), 2);
        assert!(apps[0].is_browser());
    }
}
