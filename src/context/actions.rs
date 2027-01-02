//! Action registry for classified content.
//!
//! [`actions_for`] is a pure function: it *describes* actions,
//! it never runs them. The UI/executor layer (later phases)
//! decides what a click means for each [`ActionExecution`]
//! variant. Sensitive content gets an empty list, so there is
//! no code path that offers to open/search/share a secret.

use super::classify::{fmt_coord, map_info, parse_url, Classified, ContextKind};
use super::qr::MAX_QR_BYTES;

/// What running an action would do. The payload is ready to
/// hand to the executor (URI, text to copy, path, query).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActionExecution {
    /// Open a URI (https:, mailto:, tel:, sms:, geo:, maps…).
    OpenUri(String),
    /// Put text on the clipboard.
    CopyText(String),
    /// Show a locally generated QR code for this payload.
    ShowQr(String),
    /// Open a file/folder path.
    OpenPath(String),
    /// Reveal a path in its parent folder (Explorer /select).
    RevealPath(String),
    /// Search the web for this query (executor picks engine).
    SearchWeb(String),
}

/// One offered action. `icon` is a stable icon *id* (e.g.
/// `"copy"`, `"qr-code"`) for the UI layer to map to its own
/// icon set — no emoji, no rendering here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextAction {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub execution: ActionExecution,
}

fn action(
    id: &'static str,
    label: &'static str,
    icon: &'static str,
    execution: ActionExecution,
) -> ContextAction {
    ContextAction {
        id,
        label,
        icon,
        execution,
    }
}

fn copy(id: &'static str, label: &'static str, text: String) -> ContextAction {
    action(id, label, "copy", ActionExecution::CopyText(text))
}

/// Add a QR action only when the payload fits the local QR
/// size limit, so the UI never offers a code that cannot be
/// generated/scanned.
fn push_qr(actions: &mut Vec<ContextAction>, payload: &str) {
    if !payload.is_empty() && payload.len() <= MAX_QR_BYTES {
        actions.push(action(
            "qr",
            "Show QR code",
            "qr-code",
            ActionExecution::ShowQr(payload.to_string()),
        ));
    }
}

/// The actions to offer for `c`, most useful first.
pub fn actions_for(c: &Classified) -> Vec<ContextAction> {
    let value = c.normalized.as_str();
    let mut actions = Vec::new();
    match c.kind {
        ContextKind::Sensitive => {
            // Nothing. No open, no copy, no search, no QR.
        }
        ContextKind::Url => {
            actions.push(action(
                "open",
                "Open link",
                "external-link",
                ActionExecution::OpenUri(value.to_string()),
            ));
            actions.push(copy("copy", "Copy link", value.to_string()));
            push_qr(&mut actions, value);
            let host = c.detail.as_deref().unwrap_or("link");
            actions.push(copy(
                "copy-markdown",
                "Copy as Markdown link",
                format!("[{host}]({value})"),
            ));
        }
        ContextKind::MapUrl => {
            actions.push(action(
                "open",
                "Open in maps",
                "map-pin",
                ActionExecution::OpenUri(value.to_string()),
            ));
            actions.push(copy("copy", "Copy link", value.to_string()));
            push_qr(&mut actions, value);
            // Re-derive coordinates/query from the URL itself
            // rather than parsing the human-readable detail.
            if let Some(info) = parse_url(value).and_then(|u| map_info(&u)) {
                if let Some((lat, lon)) = info.coords {
                    let coords = format!("{}, {}", fmt_coord(lat), fmt_coord(lon));
                    actions.push(copy("copy-coords", "Copy coordinates", coords));
                    if info.provider != "Google Maps" {
                        actions.push(action(
                            "open-google-maps",
                            "Open in Google Maps",
                            "map-pin",
                            ActionExecution::OpenUri(format!(
                                "https://www.google.com/maps/search/?api=1&query={},{}",
                                fmt_coord(lat),
                                fmt_coord(lon)
                            )),
                        ));
                    }
                } else if let Some(query) = info.query {
                    actions.push(copy("copy-query", "Copy place name", query));
                }
            }
        }
        ContextKind::Email => {
            actions.push(action(
                "compose",
                "Write email",
                "mail",
                ActionExecution::OpenUri(format!("mailto:{value}")),
            ));
            actions.push(copy("copy", "Copy email address", value.to_string()));
            push_qr(&mut actions, &format!("mailto:{value}"));
        }
        ContextKind::Phone => {
            actions.push(action(
                "call",
                "Call",
                "phone",
                ActionExecution::OpenUri(format!("tel:{value}")),
            ));
            actions.push(action(
                "sms",
                "Send SMS",
                "message",
                ActionExecution::OpenUri(format!("sms:{value}")),
            ));
            actions.push(copy("copy", "Copy number", value.to_string()));
            push_qr(&mut actions, &format!("tel:{value}"));
        }
        ContextKind::Coordinates => {
            // normalized is "lat, lon"
            let compact = value.replace(' ', "");
            actions.push(action(
                "open-maps",
                "Open in maps",
                "map-pin",
                ActionExecution::OpenUri(format!(
                    "https://www.google.com/maps/search/?api=1&query={compact}"
                )),
            ));
            actions.push(copy("copy", "Copy coordinates", value.to_string()));
            push_qr(&mut actions, &format!("geo:{compact}"));
        }
        ContextKind::Address => {
            actions.push(action(
                "open-maps",
                "Open in maps",
                "map-pin",
                ActionExecution::OpenUri(format!(
                    "https://www.google.com/maps/search/?api=1&query={}",
                    percent_encode(value)
                )),
            ));
            actions.push(copy("copy", "Copy address", value.to_string()));
            push_qr(
                &mut actions,
                &format!("geo:0,0?q={}", percent_encode(value)),
            );
        }
        ContextKind::Code => {
            actions.push(copy("copy", "Copy code", value.to_string()));
            let lang = c
                .detail
                .as_deref()
                .map(|d| d.to_ascii_lowercase())
                .filter(|d| d != "code")
                .unwrap_or_default();
            actions.push(copy(
                "copy-markdown",
                "Copy as Markdown code block",
                format!("```{lang}\n{value}\n```"),
            ));
        }
        ContextKind::FilePath => {
            actions.push(action(
                "open",
                "Open",
                "folder-open",
                ActionExecution::OpenPath(value.to_string()),
            ));
            actions.push(action(
                "reveal",
                "Show in folder",
                "eye",
                ActionExecution::RevealPath(value.to_string()),
            ));
            actions.push(copy("copy", "Copy path", value.to_string()));
            if let Some(uri) = file_uri(value) {
                actions.push(copy("copy-file-uri", "Copy as file URI", uri));
            }
        }
        ContextKind::Text => {
            actions.push(copy("copy", "Copy text", value.to_string()));
            // Searching is an explicit user action only; it is
            // offered, never performed automatically.
            let query: String = value.chars().take(200).collect();
            actions.push(action(
                "search",
                "Search the web",
                "search",
                ActionExecution::SearchWeb(query),
            ));
            push_qr(&mut actions, value);
        }
    }
    actions
}

/// RFC 3986 percent-encoding for query values.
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

/// `C:\a b\f.txt` -> `file:///C:/a%20b/f.txt`;
/// `\\server\share\f` -> `file://server/share/f`.
/// Environment-variable paths have no URI form here.
fn file_uri(path: &str) -> Option<String> {
    if path.starts_with('%') {
        return None;
    }
    let encode_segments = |p: &str| -> String {
        p.split('/')
            .map(|seg| {
                seg.bytes()
                    .map(|b| match b {
                        b'A'..=b'Z'
                        | b'a'..=b'z'
                        | b'0'..=b'9'
                        | b'-'
                        | b'_'
                        | b'.'
                        | b'~'
                        | b':' => (b as char).to_string(),
                        _ => format!("%{b:02X}"),
                    })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("/")
    };
    if let Some(rest) = path.strip_prefix("\\\\") {
        Some(format!(
            "file://{}",
            encode_segments(&rest.replace('\\', "/"))
        ))
    } else {
        Some(format!(
            "file:///{}",
            encode_segments(&path.replace('\\', "/"))
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::classify;

    fn ids(input: &str) -> Vec<&'static str> {
        actions_for(&classify(input)).iter().map(|a| a.id).collect()
    }

    #[test]
    fn sensitive_has_no_actions() {
        assert!(actions_for(&classify("password: correcthorsebatterystaple")).is_empty());
        assert!(actions_for(&classify("4242 4242 4242 4242")).is_empty());
    }

    #[test]
    fn url_actions() {
        assert_eq!(
            ids("https://example.com/docs"),
            ["open", "copy", "qr", "copy-markdown"]
        );
        let actions = actions_for(&classify("https://example.com/docs"));
        assert_eq!(
            actions[3].execution,
            ActionExecution::CopyText("[example.com](https://example.com/docs)".into())
        );
    }

    #[test]
    fn map_actions_include_coordinates() {
        let actions = actions_for(&classify(
            "https://www.openstreetmap.org/#map=15/30.0444/31.2357",
        ));
        let ids: Vec<_> = actions.iter().map(|a| a.id).collect();
        assert_eq!(
            ids,
            ["open", "copy", "qr", "copy-coords", "open-google-maps"]
        );
        assert_eq!(
            actions[3].execution,
            ActionExecution::CopyText("30.0444, 31.2357".into())
        );
    }

    #[test]
    fn email_phone_coordinate_actions() {
        assert_eq!(ids("a@example.com"), ["compose", "copy", "qr"]);
        assert_eq!(ids("+20 100 123 4567"), ["call", "sms", "copy", "qr"]);
        let coords = actions_for(&classify("30.0444, 31.2357"));
        assert_eq!(
            coords[0].execution,
            ActionExecution::OpenUri(
                "https://www.google.com/maps/search/?api=1&query=30.0444,31.2357".into()
            )
        );
        assert_eq!(
            coords[2].execution,
            ActionExecution::ShowQr("geo:30.0444,31.2357".into())
        );
    }

    #[test]
    fn code_path_text_actions() {
        let code = actions_for(&classify("fn main() {\n    println!(\"hi\");\n}"));
        assert_eq!(code[0].id, "copy");
        match &code[1].execution {
            ActionExecution::CopyText(t) => assert!(t.starts_with("```rust\n")),
            other => panic!("unexpected {other:?}"),
        }

        let path = actions_for(&classify(r"C:\Users\me\My File.txt"));
        let path_ids: Vec<_> = path.iter().map(|a| a.id).collect();
        assert_eq!(path_ids, ["open", "reveal", "copy", "copy-file-uri"]);
        assert_eq!(
            path[3].execution,
            ActionExecution::CopyText("file:///C:/Users/me/My%20File.txt".into())
        );

        assert_eq!(ids("just some words"), ["copy", "search", "qr"]);
    }

    #[test]
    fn address_actions_encode_query() {
        let actions = actions_for(&classify("221B Baker Street, London"));
        match &actions[0].execution {
            ActionExecution::OpenUri(uri) => {
                assert!(
                    uri.contains("query=221B%20Baker%20Street%2C%20London"),
                    "{uri}"
                )
            }
            other => panic!("unexpected {other:?}"),
        }
    }
}
