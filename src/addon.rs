//! RustyFiles add-on contract (docs/addons.md in
//! gelenmedya/rustyfiles): `--uninstall` cleanup, `--theme` /
//! `--lang` launch args (unknown args ignored), and following
//! the live appearance file (`RUSTYFILES_LOOK` / look.json).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

#[derive(Default, Clone, PartialEq)]
pub struct Launch {
    pub uninstall: bool,
    pub theme: Option<String>,
    pub lang: Option<String>,
}

pub fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Launch {
    let mut launch = Launch::default();
    let mut it = args.into_iter().peekable();
    while let Some(arg) = it.next() {
        if arg == "--uninstall" {
            launch.uninstall = true;
        } else if let Some(v) = arg.strip_prefix("--theme=") {
            launch.theme = Some(v.to_string());
        } else if arg == "--theme" {
            launch.theme = it.next();
        } else if let Some(v) = arg.strip_prefix("--lang=") {
            launch.lang = Some(v.to_string());
        } else if arg == "--lang" {
            launch.lang = it.next();
        }
        // Unknown arguments are ignored (add-on contract).
    }
    launch
}

/// `--uninstall`: undo what Brim changed outside its own
/// folder — the sign-in (Run) entry and the Start Menu
/// shortcut the installer created — and stop a running copy.
/// Idempotent; user data in %APPDATA%\Brim (settings, notes,
/// clipboard history, shelf) is left in place and documented
/// in the catalogue entry, matching "leave user documents
/// alone". Runs before any window / single-instance check.
pub fn run_uninstall() {
    crate::win::set_start_with_windows(false);
    if let Ok(appdata) = std::env::var("APPDATA") {
        let shortcut = PathBuf::from(&appdata)
            .join(r"Microsoft\Windows\Start Menu\Programs")
            .join("Brim.lnk");
        let _ = std::fs::remove_file(shortcut);
    }
    stop_running_copy();
}

/// Whether the sign-in entry should be rewritten to the
/// current exe path at startup. rustyfiles keeps each add-on
/// version in its own folder and removes the old one on
/// update, so an entry written by a previous version points
/// at a file that no longer exists. Rewrite only when Start
/// with Windows is already on — enabled in config, or an
/// entry already present (e.g. written by the installer) —
/// and never create one when it is off.
pub fn should_refresh_signin(config_enabled: bool, entry_present: bool) -> bool {
    config_enabled || entry_present
}

/// Startup repair for the stale sign-in path above.
/// Idempotent: writing the same current-exe value again is
/// harmless. Call only after `--uninstall` is handled.
pub fn refresh_signin_entry(config_enabled: bool) {
    if should_refresh_signin(config_enabled, crate::win::start_with_windows_enabled()) {
        crate::win::set_start_with_windows(true);
    }
}

#[cfg(windows)]
fn stop_running_copy() {
    // Kill other brim.exe processes, never ourselves.
    let pid = std::process::id().to_string();
    let _ = std::process::Command::new("taskkill")
        .args(["/IM", "brim.exe", "/F", "/FI", &format!("PID ne {pid}")])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}
#[cfg(not(windows))]
fn stop_running_copy() {}

#[derive(Clone, PartialEq)]
pub struct Look {
    pub theme: String, // light | dark | black
    pub accent: [u8; 3],
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#')?.as_bytes();
    if h.len() < 6 || !h[..6].iter().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let pair = |i: usize| {
        let v = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
        Some(v(h[i])? * 16 + v(h[i + 1])?)
    };
    Some([pair(0)?, pair(2)?, pair(4)?])
}

pub fn parse_look(text: &str) -> Option<Look> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    let theme = v.get("theme")?.as_str()?.to_string();
    if !matches!(theme.as_str(), "light" | "dark" | "black") {
        return None;
    }
    let accent = v
        .get("accent")
        .and_then(|a| a.as_str())
        .and_then(parse_hex)
        .or_else(|| {
            v.get("colors")
                .and_then(|c| c.get("accent"))
                .and_then(|a| a.as_str())
                .and_then(parse_hex)
        })?;
    Some(Look { theme, accent })
}

fn look_path() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("RUSTYFILES_LOOK") {
        if !p.is_empty() {
            return Some(PathBuf::from(p));
        }
    }
    // Direct start from <root>/<id>/<version>/<id>.exe.
    let exe = std::env::current_exe().ok()?;
    let root = exe.parent()?.parent()?.parent()?;
    let p = root.join("look.json");
    p.is_file().then_some(p)
}

struct Cache {
    checked: Instant,
    mtime: Option<SystemTime>,
    look: Option<Look>,
}
static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// Current look.json snapshot, re-read at most every 2s and
/// only when the file's mtime changed (live appearance).
/// Keeps the last good snapshot on parse failure.
pub fn current_look() -> Option<Look> {
    let mut guard = CACHE.lock().ok()?;
    if let Some(c) = guard.as_ref() {
        if c.checked.elapsed() < Duration::from_secs(2) {
            return c.look.clone();
        }
    }
    let path = look_path();
    let mtime = path
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    let previous = guard.take();
    if let Some(c) = &previous {
        if c.mtime == mtime && mtime.is_some() {
            let look = c.look.clone();
            *guard = Some(Cache {
                checked: Instant::now(),
                mtime,
                look: look.clone(),
            });
            return look;
        }
    }
    let parsed = path
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| parse_look(&t));
    // Keep last good snapshot if the new file is unusable.
    let look = parsed.or_else(|| previous.as_ref().and_then(|c| c.look.clone()));
    *guard = Some(Cache {
        checked: Instant::now(),
        mtime,
        look: look.clone(),
    });
    look
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn args_parse_and_ignore_unknown() {
        let l = parse_args([
            "--theme".into(),
            "dark".into(),
            "--lang=ar".into(),
            "--whatever".into(),
            "x".into(),
        ]);
        assert_eq!(l.theme.as_deref(), Some("dark"));
        assert_eq!(l.lang.as_deref(), Some("ar"));
        assert!(!l.uninstall);
        assert!(parse_args(["--uninstall".into()]).uninstall);
    }
    #[test]
    fn signin_refresh_only_when_already_enabled() {
        // Enabled in config: rewrite (repairs a stale path
        // left by a removed previous-version folder).
        assert!(should_refresh_signin(true, true));
        assert!(should_refresh_signin(true, false));
        // Entry present but config off (installer wrote it):
        // rewriting an existing entry enables nothing new.
        assert!(should_refresh_signin(false, true));
        // Off everywhere: never create the entry.
        assert!(!should_refresh_signin(false, false));
    }
    #[test]
    fn look_parse() {
        let look = parse_look(r##"{"version":1,"theme":"light","accent":"#29F7FF"}"##).unwrap();
        assert_eq!(look.theme, "light");
        assert_eq!(look.accent, [0x29, 0xF7, 0xFF]);
        assert!(parse_look(r##"{"theme":"blue","accent":"#000000"}"##).is_none());
        assert!(parse_look("junk").is_none());
    }
}
