//! Chrome/Chromium local CDP adapter — no extension, no cloud.
//!
//! Security contract:
//! - Only ever talks to 127.0.0.1, only when the user enabled
//!   the integration in Brim (consent), only for capture /
//!   restore the user asked for.
//! - Endpoint discovery reads the browser's own
//!   `DevToolsActivePort` file (written by Chrome when the
//!   user/browser already enabled remote debugging). Brim
//!   never launches Chrome with debugging flags, never kills
//!   or restarts Chrome, never touches the profile.
//! - Only `/json/list` (read tab url/title) and
//!   `PUT /json/new?<url>` (open a tab on restore). No
//!   cookies, no passwords, no page JavaScript, no navigation
//!   of existing tabs.
//! - If no endpoint exists, capture degrades to partial
//!   (OS window only) with an explanation — never a fake
//!   success.

use super::{restorable_url, BrowserSession, BrowserWindow, TabEntry, MAX_TABS};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_millis(900);

#[derive(Clone, Debug)]
pub struct CdpEndpoint {
    pub port: u16,
    pub browser: String,
}

/// Profile dirs (relative to %LOCALAPPDATA%) whose
/// DevToolsActivePort we may read, per browser.
const PROFILES: &[(&str, &str)] = &[
    ("Chrome", r"Google\Chrome\User Data"),
    ("Edge", r"Microsoft\Edge\User Data"),
    ("Brave", r"BraveSoftware\Brave-Browser\User Data"),
    ("Chromium", r"Chromium\User Data"),
    ("Vivaldi", r"Vivaldi\User Data"),
];

/// Detect an already-authorized local debugging endpoint.
/// Returns None when Chrome is running normally without
/// debugging (the common case) — caller falls back partial.
pub fn detect_endpoint() -> Option<CdpEndpoint> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    for (browser, rel) in PROFILES {
        let path = std::path::Path::new(&local)
            .join(rel)
            .join("DevToolsActivePort");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Some(port) = text
            .lines()
            .next()
            .and_then(|l| l.trim().parse::<u16>().ok())
            .filter(|p| *p >= 1024)
        else {
            continue;
        };
        // Verify something CDP-shaped answers on localhost
        // before trusting the stale file.
        if http_get(port, "/json/version").is_some() {
            return Some(CdpEndpoint {
                port,
                browser: (*browser).to_string(),
            });
        }
    }
    None
}

fn http_request(port: u16, method: &str, path: &str) -> Option<String> {
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, TIMEOUT).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut raw = String::new();
    // Bounded read: a tab list is small; never buffer unbounded.
    let mut buf = [0u8; 8192];
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                raw.push_str(&String::from_utf8_lossy(&buf[..n]));
                if raw.len() > 2 * 1024 * 1024 {
                    return None;
                }
            }
            Err(_) => break,
        }
    }
    let (head, body) = raw.split_once("\r\n\r\n")?;
    if !(head.contains(" 200") || head.contains(" 201")) {
        return None;
    }
    // Minimal chunked decoding (Chrome's devtools HTTP server
    // usually sends Content-Length, but be safe).
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        return Some(dechunk(body));
    }
    Some(body.to_string())
}

#[allow(clippy::while_let_loop)]
fn dechunk(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    loop {
        let Some((size_line, after)) = rest.split_once("\r\n") else {
            break;
        };
        let Ok(size) = usize::from_str_radix(size_line.trim(), 16) else {
            break;
        };
        if size == 0 || after.len() < size {
            break;
        }
        out.push_str(&after[..size]);
        rest = &after[size..];
        rest = rest.strip_prefix("\r\n").unwrap_or(rest);
    }
    out
}

fn http_get(port: u16, path: &str) -> Option<String> {
    http_request(port, "GET", path)
}

/// Capture tabs from a detected endpoint, grouped by
/// browser context (window association where CDP exposes
/// it). Internal/credential URLs are dropped here, again in
/// sanitize, and again at restore.
pub fn capture_session(endpoint: &CdpEndpoint, exe_path: &str) -> Option<BrowserSession> {
    let body = http_get(endpoint.port, "/json/list")?;
    let targets: serde_json::Value = serde_json::from_str(&body).ok()?;
    let arr = targets.as_array()?;
    let mut windows: Vec<(String, BrowserWindow)> = Vec::new();
    let mut total = 0usize;
    for t in arr {
        if t.get("type").and_then(|v| v.as_str()) != Some("page") {
            continue;
        }
        let url = t.get("url").and_then(|v| v.as_str()).unwrap_or("");
        if !restorable_url(url) || total >= MAX_TABS {
            continue;
        }
        let title = t
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or(url)
            .to_string();
        let ctx = t
            .get("browserContextId")
            .and_then(|v| v.as_str())
            .unwrap_or("default")
            .to_string();
        let win = match windows.iter_mut().find(|(c, _)| *c == ctx) {
            Some((_, w)) => w,
            None => {
                windows.push((ctx, BrowserWindow::default()));
                &mut windows.last_mut().unwrap().1
            }
        };
        let position = win.tabs.len();
        win.tabs.push(TabEntry {
            url: url.to_string(),
            title,
            position,
        });
        total += 1;
    }
    if total == 0 {
        return None;
    }
    Some(BrowserSession {
        browser: endpoint.browser.clone(),
        exe_path: exe_path.to_string(),
        windows: windows.into_iter().map(|(_, w)| w).collect(),
        partial: false,
        note: String::new(),
    })
}

/// URLs already open (for duplicate avoidance on restore).
pub fn open_urls(endpoint: &CdpEndpoint) -> Vec<String> {
    let Some(body) = http_get(endpoint.port, "/json/list") else {
        return Vec::new();
    };
    let Ok(targets) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    targets
        .as_array()
        .map(|arr| {
            arr.iter()
                .filter_map(|t| t.get("url").and_then(|v| v.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// Open one tab via CDP. URL is percent-encoded; only
/// restorable web URLs ever reach here.
pub fn open_tab(endpoint: &CdpEndpoint, url: &str) -> bool {
    if !restorable_url(url) {
        return false;
    }
    let path = format!("/json/new?{}", percent_encode(url));
    http_request(endpoint.port, "PUT", &path).is_some()
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encoding() {
        assert_eq!(
            percent_encode("https://example.com/a b?x=1&y=2"),
            "https%3A%2F%2Fexample.com%2Fa%20b%3Fx%3D1%26y%3D2"
        );
    }

    #[test]
    fn dechunk_works() {
        assert_eq!(
            dechunk("5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n"),
            "hello world"
        );
    }

    #[test]
    fn open_tab_rejects_internal() {
        let ep = CdpEndpoint {
            port: 1,
            browser: "Chrome".into(),
        };
        assert!(!open_tab(&ep, "chrome://settings"));
        assert!(!open_tab(&ep, "file:///C:/x"));
    }
}
