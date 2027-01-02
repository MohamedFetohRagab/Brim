//! Text classification for the Context Engine.
//!
//! Everything is hand-rolled string inspection: no `url` crate
//! (the grammar we need is small) and deliberately no phone
//! number crate (libphonenumber-style data tables are heavy for
//! a notch app, and guessing a country from digit count alone
//! would be wrong often enough to be harmful — see
//! [`classify_phone`]).

/// What a piece of text most likely is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContextKind {
    Url,
    MapUrl,
    Email,
    Phone,
    Coordinates,
    Address,
    Code,
    FilePath,
    Text,
    Sensitive,
}

/// Result of [`classify`].
#[derive(Debug, Clone, PartialEq)]
pub struct Classified {
    pub kind: ContextKind,
    /// The input exactly as passed in.
    pub original: String,
    /// Canonical form actions should operate on (trimmed,
    /// scheme/host lower-cased, phone reduced to `+digits`,
    /// coordinates reformatted, ...). For
    /// [`ContextKind::Sensitive`] this is masked on purpose so
    /// it cannot leak through copy/log paths by accident;
    /// `original` still holds the input for the caller that
    /// already had it.
    pub normalized: String,
    /// Short, single-line, display-safe summary (truncated;
    /// masked for sensitive input).
    pub preview: String,
    /// 0.0..=1.0. Heuristic kinds (address, code, national
    /// phone numbers) deliberately stay well below 1.0.
    pub confidence: f32,
    /// Extra human-readable detail where it can be known
    /// reliably: map provider + extracted coordinates/query,
    /// phone country from an explicit calling code, guessed
    /// code language, file extension, why something looks
    /// sensitive. `None` when it would be a guess.
    pub detail: Option<String>,
}

/// Mask shown instead of sensitive content.
pub(crate) const MASK: &str = "••••••••";

/// Heuristics only inspect this many leading bytes (on a char
/// boundary), keeping classification O(1)-ish for huge inputs.
const ANALYSIS_LIMIT: usize = 8192;

fn analysis_sample(s: &str) -> &str {
    if s.len() <= ANALYSIS_LIMIT {
        return s;
    }
    let mut end = ANALYSIS_LIMIT;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn preview_of(normalized: &str) -> String {
    let line = normalized
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let mut out: String = line.chars().take(80).collect();
    if line.chars().count() > 80 {
        out.push('…');
    }
    out
}

fn make(
    kind: ContextKind,
    original: &str,
    normalized: String,
    confidence: f32,
    detail: Option<String>,
) -> Classified {
    let preview = if kind == ContextKind::Sensitive {
        MASK.to_string()
    } else {
        preview_of(&normalized)
    };
    Classified {
        kind,
        original: original.to_string(),
        normalized,
        preview,
        confidence,
        detail,
    }
}

/// Classify `input`. Never fails; anything unrecognised is
/// [`ContextKind::Text`]. Order matters: sensitive detection
/// runs first so a secret is never offered external actions,
/// and specific grammars (paths, URLs, email, coordinates,
/// phone) run before the code/address heuristics.
pub fn classify(input: &str) -> Classified {
    let s = input.trim();
    if s.is_empty() {
        return make(ContextKind::Text, input, String::new(), 0.0, None);
    }

    if let Some(why) = sensitive_reason(s) {
        return make(
            ContextKind::Sensitive,
            input,
            MASK.to_string(),
            0.9,
            Some(why.to_string()),
        );
    }

    if let Some((normalized, confidence, detail)) = classify_file_path(s) {
        return make(ContextKind::FilePath, input, normalized, confidence, detail);
    }

    let lower_prefix: String = s.chars().take(8).collect::<String>().to_ascii_lowercase();
    if let Some(rest) = strip_prefix_ci(s, "mailto:") {
        let addr = rest.split('?').next().unwrap_or("").trim();
        if is_email(addr) {
            return make(
                ContextKind::Email,
                input,
                addr.to_ascii_lowercase(),
                0.98,
                None,
            );
        }
    }
    if lower_prefix.starts_with("tel:") || lower_prefix.starts_with("sms:") {
        let rest = &s[4..];
        if let Some((normalized, confidence, detail)) = classify_phone(rest.trim()) {
            return make(ContextKind::Phone, input, normalized, confidence, detail);
        }
    }

    if let Some(url) = parse_url(s) {
        if let Some(map) = map_info(&url) {
            let detail = match (&map.coords, &map.query) {
                (Some((lat, lon)), _) => {
                    format!(
                        "{} · {}, {}",
                        map.provider,
                        fmt_coord(*lat),
                        fmt_coord(*lon)
                    )
                }
                (None, Some(q)) => format!("{} · {}", map.provider, q),
                (None, None) => map.provider.to_string(),
            };
            return make(
                ContextKind::MapUrl,
                input,
                url.normalized,
                0.97,
                Some(detail),
            );
        }
        return make(
            ContextKind::Url,
            input,
            url.normalized,
            url.confidence,
            Some(url.host),
        );
    }

    if is_email(s) {
        return make(
            ContextKind::Email,
            input,
            s.to_ascii_lowercase(),
            0.97,
            None,
        );
    }

    if let Some((lat, lon)) = parse_standalone_coordinates(s) {
        let normalized = format!("{}, {}", fmt_coord(lat), fmt_coord(lon));
        return make(ContextKind::Coordinates, input, normalized, 0.95, None);
    }

    if let Some((normalized, confidence, detail)) = classify_phone(s) {
        return make(ContextKind::Phone, input, normalized, confidence, detail);
    }

    if let Some((language, confidence)) = code_guess(analysis_sample(s)) {
        return make(
            ContextKind::Code,
            input,
            s.to_string(),
            confidence,
            Some(language.unwrap_or("Code").to_string()),
        );
    }

    if let Some(confidence) = address_confidence(analysis_sample(s)) {
        let normalized = s.split_whitespace().collect::<Vec<_>>().join(" ");
        return make(ContextKind::Address, input, normalized, confidence, None);
    }

    make(ContextKind::Text, input, s.to_string(), 0.5, None)
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

// ----------------------------------------------------------------
// Sensitive detection
// ----------------------------------------------------------------

/// Why `s` looks sensitive, if it does. Conservative in the
/// privacy direction (a false positive only hides actions),
/// but tuned so ordinary URLs, hashes of code snippets and
/// sentences mentioning "password" are not flagged.
fn sensitive_reason(s: &str) -> Option<&'static str> {
    let sample = analysis_sample(s);
    let lower = sample.to_ascii_lowercase();

    if lower.contains("-----begin") && lower.contains("private key-----") {
        return Some("Private key");
    }
    if let Some(rest) = strip_prefix_ci(sample, "bearer ") {
        if rest.trim().len() >= 16 && !rest.trim().contains(char::is_whitespace) {
            return Some("Bearer token");
        }
    }
    // URL with an embedded password: scheme://user:pass@host
    if let Some(scheme_end) = sample.find("://") {
        let after = &sample[scheme_end + 3..];
        let authority = after.split(['/', '?', '#']).next().unwrap_or("");
        if let Some(at) = authority.rfind('@') {
            if authority[..at].contains(':') {
                return Some("URL with embedded password");
            }
        }
    }
    // Labelled secrets: password: …, api_key=…, "token": "…"
    // (also catches ?token=… in URLs). The value must look like
    // a value, not code (`let token = get_token();`).
    const LABELS: [&str; 10] = [
        "password",
        "passwd",
        "api_key",
        "apikey",
        "api-key",
        "access_token",
        "auth_token",
        "client_secret",
        "secret_key",
        "token",
    ];
    for label in LABELS {
        let mut from = 0;
        while let Some(pos) = lower[from..].find(label) {
            let idx = from + pos + label.len();
            let tail = lower[idx..].trim_start_matches(['"', '\'', ' ']);
            if let Some(value) = tail.strip_prefix([':', '=']) {
                let value = value.trim().trim_matches(['"', '\'', ',', ';']);
                let first = value.split_whitespace().next().unwrap_or("");
                if first.len() >= 8
                    && !first.contains('(')
                    && !matches!(first, "required" | "optional" | "field" | "input")
                {
                    return Some("Labelled secret");
                }
            }
            from = idx;
        }
    }

    let single_token = !s.contains(char::is_whitespace);
    if single_token {
        const TOKEN_PREFIXES: [&str; 9] = [
            "ghp_",
            "gho_",
            "github_pat_",
            "sk_live_",
            "rk_live_",
            "xoxb-",
            "xoxp-",
            "AIza",
            "sk-",
        ];
        if s.len() >= 20 && TOKEN_PREFIXES.iter().any(|p| s.starts_with(p)) {
            return Some("API token");
        }
        if s.len() == 20
            && s.starts_with("AKIA")
            && s[4..]
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
        {
            return Some("AWS access key");
        }
        // JWT: three base64url segments, header starts eyJ.
        if s.starts_with("eyJ") && s.matches('.').count() == 2 && s.len() >= 40 {
            return Some("JWT");
        }
        // Long opaque secret: base64/base64url-ish, mixed
        // letters+digits, no dots/colons (so URLs and file
        // names are excluded). Plain hex is only flagged at
        // 64+ chars so git SHAs (40) stay usable.
        let opaque = s.len() >= 40
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-'))
            && s.chars().any(|c| c.is_ascii_digit())
            && s.chars().any(|c| c.is_ascii_alphabetic());
        let hex_only = s.chars().all(|c| c.is_ascii_hexdigit());
        if opaque && (!hex_only || s.len() >= 64) && !is_uuid(s) {
            return Some("Long secret-looking token");
        }
    }

    // Card-like: 13-19 digits (spaces/dashes allowed), Luhn ok.
    if s.chars()
        .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-'))
    {
        let digits: Vec<u32> = s.chars().filter_map(|c| c.to_digit(10)).collect();
        if (13..=19).contains(&digits.len()) && luhn_ok(&digits) {
            return Some("Card-like number");
        }
    }
    None
}

fn is_uuid(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(&parts)
            .all(|(len, p)| p.len() == *len && p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn luhn_ok(digits: &[u32]) -> bool {
    let mut sum = 0u32;
    for (i, d) in digits.iter().rev().enumerate() {
        let mut v = *d;
        if i % 2 == 1 {
            v *= 2;
            if v > 9 {
                v -= 9;
            }
        }
        sum += v;
    }
    sum.is_multiple_of(10)
}

// ----------------------------------------------------------------
// URLs and map URLs (manual parse; no url crate needed)
// ----------------------------------------------------------------

pub(crate) struct ParsedUrl {
    pub normalized: String,
    pub host: String,
    pub path: String,
    pub query: Option<String>,
    pub fragment: Option<String>,
    pub confidence: f32,
}

/// Parse an http/https URL (or a bare `www.…` host). Returns
/// `None` for anything with spaces/controls, a missing or
/// malformed host, or a bad port — those fall through to Text.
pub(crate) fn parse_url(s: &str) -> Option<ParsedUrl> {
    if s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let (scheme, rest, confidence) = if let Some(r) = strip_prefix_ci(s, "https://") {
        ("https", r, 0.98)
    } else if let Some(r) = strip_prefix_ci(s, "http://") {
        ("http", r, 0.98)
    } else if strip_prefix_ci(s, "www.").is_some() {
        // Bare www. host: treat as https, slightly less sure.
        return parse_url(&format!("https://{s}")).map(|mut u| {
            u.confidence = 0.82;
            u
        });
    } else {
        return None;
    };

    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let tail = &rest[authority_end..];
    // Userinfo without a password (user@host) is kept out of
    // the normalized form; with a password it was already
    // classified Sensitive.
    let hostport = match authority.rfind('@') {
        Some(at) => &authority[at + 1..],
        None => authority,
    };
    let (host, port) = split_host_port(hostport)?;
    if !valid_host(&host) {
        return None;
    }
    let host = host.to_ascii_lowercase();
    let default_port = matches!((scheme, port), ("https", Some(443)) | ("http", Some(80)));
    let port_part = match port {
        Some(p) if !default_port => format!(":{p}"),
        _ => String::new(),
    };

    let (path_query, fragment) = match tail.split_once('#') {
        Some((pq, f)) => (pq, Some(f.to_string())),
        None => (tail, None),
    };
    let (path, query) = match path_query.split_once('?') {
        Some((p, q)) => (p.to_string(), Some(q.to_string())),
        None => (path_query.to_string(), None),
    };

    Some(ParsedUrl {
        normalized: format!("{scheme}://{host}{port_part}{tail}"),
        host,
        path,
        query,
        fragment,
        confidence,
    })
}

fn split_host_port(hostport: &str) -> Option<(String, Option<u16>)> {
    if let Some(rest) = hostport.strip_prefix('[') {
        // IPv6 literal: [::1] or [::1]:8080
        let (addr, after) = rest.split_once(']')?;
        if addr.is_empty() || !addr.chars().all(|c| c.is_ascii_hexdigit() || c == ':') {
            return None;
        }
        let port = if after.is_empty() {
            None
        } else {
            Some(after.strip_prefix(':')?.parse::<u16>().ok()?)
        };
        return Some((format!("[{addr}]"), port));
    }
    match hostport.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
            let port: u16 = port.parse().ok()?;
            if port == 0 {
                return None;
            }
            Some((host.to_string(), Some(port)))
        }
        Some(_) => None, // colon but not a numeric port
        None => Some((hostport.to_string(), None)),
    }
}

fn valid_host(host: &str) -> bool {
    if host == "localhost" || (host.starts_with('[') && host.ends_with(']')) {
        return true;
    }
    if host.is_empty() || host.len() > 253 || host.starts_with('.') || host.ends_with('.') {
        return false;
    }
    // IPv4
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() == 4
        && labels
            .iter()
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_digit()))
    {
        return labels
            .iter()
            .all(|l| l.parse::<u16>().is_ok_and(|v| v <= 255));
    }
    if labels.len() < 2 {
        return false;
    }
    let tld = labels[labels.len() - 1];
    if tld.len() < 2 || !tld.chars().all(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    labels.iter().all(|l| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

pub(crate) struct MapInfo {
    pub provider: &'static str,
    pub coords: Option<(f64, f64)>,
    pub query: Option<String>,
}

fn is_google_host(host: &str) -> bool {
    let l: Vec<&str> = host.split('.').collect();
    matches!(
        l.as_slice(),
        ["google", _] | [_, "google", _] | ["google", "co", _] | [_, "google", "co", _]
    )
}

/// Recognise map URLs from the four big providers and pull out
/// coordinates or the search query when present.
pub(crate) fn map_info(url: &ParsedUrl) -> Option<MapInfo> {
    let host = url.host.as_str();
    let path = url.path.as_str();
    let params = query_params(url.query.as_deref());
    let param = |names: &[&str]| -> Option<String> {
        params
            .iter()
            .find(|(k, _)| names.contains(&k.as_str()))
            .map(|(_, v)| v.clone())
            .filter(|v| !v.is_empty())
    };
    // A q/query/destination value is either "lat,lon" or text.
    let query_or_coords = |value: Option<String>| -> (Option<(f64, f64)>, Option<String>) {
        match value {
            Some(v) => match parse_coords(&v) {
                Some(c) => (Some(c), None),
                None => (None, Some(v)),
            },
            None => (None, None),
        }
    };

    if host == "maps.app.goo.gl" || (host == "goo.gl" && path.starts_with("/maps")) {
        return Some(MapInfo {
            provider: "Google Maps",
            coords: None,
            query: None,
        });
    }
    if is_google_host(host) && (host.starts_with("maps.") || path.starts_with("/maps")) {
        // …/maps/place/X/@lat,lon,17z  and  …!3dlat!4dlon
        let mut coords = path.split('@').nth(1).and_then(|t| {
            parse_coords(t.split(',').take(2).collect::<Vec<_>>().join(",").as_str())
        });
        if coords.is_none() {
            if let (Some(lat), Some(lon)) = (extract_after(path, "!3d"), extract_after(path, "!4d"))
            {
                coords = valid_coords(lat, lon);
            }
        }
        let (q_coords, query) = query_or_coords(param(&["q", "query", "destination", "center"]));
        return Some(MapInfo {
            provider: "Google Maps",
            coords: coords.or(q_coords),
            query,
        });
    }
    if (host == "bing.com" || host == "www.bing.com") && path.starts_with("/maps") {
        // cp=lat~lon, q=/where1= search text
        let coords = param(&["cp"]).and_then(|v| parse_coords(&v.replace('~', ",")));
        let (q_coords, query) = query_or_coords(param(&["q", "where1"]));
        return Some(MapInfo {
            provider: "Bing Maps",
            coords: coords.or(q_coords),
            query,
        });
    }
    if host == "openstreetmap.org" || host == "www.openstreetmap.org" {
        // #map=zoom/lat/lon, or ?mlat=&mlon=, or ?query=
        let mut coords = None;
        if let Some(frag) = &url.fragment {
            if let Some(rest) = frag.strip_prefix("map=") {
                let parts: Vec<&str> = rest.split('/').collect();
                if parts.len() >= 3 {
                    coords = parse_coords(&format!("{},{}", parts[1], parts[2]));
                }
            }
        }
        if coords.is_none() {
            if let (Some(lat), Some(lon)) = (param(&["mlat"]), param(&["mlon"])) {
                coords = parse_coords(&format!("{lat},{lon}"));
            }
        }
        let (q_coords, query) = query_or_coords(param(&["query", "q"]));
        return Some(MapInfo {
            provider: "OpenStreetMap",
            coords: coords.or(q_coords),
            query,
        });
    }
    if host == "maps.apple.com" {
        // ?ll=lat,lon or ?q=text
        let coords = param(&["ll", "coordinate"]).and_then(|v| parse_coords(&v));
        let (q_coords, query) = query_or_coords(param(&["q", "address", "daddr"]));
        return Some(MapInfo {
            provider: "Apple Maps",
            coords: coords.or(q_coords),
            query,
        });
    }
    None
}

fn extract_after(s: &str, marker: &str) -> Option<f64> {
    let rest = s.split(marker).nth(1)?;
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-'))
        .collect();
    num.parse().ok()
}

pub(crate) fn query_params(query: Option<&str>) -> Vec<(String, String)> {
    let Some(query) = query else {
        return Vec::new();
    };
    query
        .split('&')
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(k, true), percent_decode(v, true))
        })
        .collect()
}

/// Minimal percent-decoding; invalid sequences are left as-is.
pub(crate) fn percent_decode(s: &str, plus_as_space: bool) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            b'+' if plus_as_space => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ----------------------------------------------------------------
// Email, coordinates, phone
// ----------------------------------------------------------------

fn is_email(s: &str) -> bool {
    if s.len() > 254 || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((local, domain)) = s.split_once('@') else {
        return false;
    };
    if local.is_empty()
        || local.len() > 64
        || local.starts_with('.')
        || local.ends_with('.')
        || local.contains("..")
        || !local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+' | '%' | '!'))
    {
        return false;
    }
    valid_host(&domain.to_ascii_lowercase())
}

pub(crate) fn valid_coords(lat: f64, lon: f64) -> Option<(f64, f64)> {
    if lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
        && !(lat == 0.0 && lon == 0.0)
    {
        Some((lat, lon))
    } else {
        None
    }
}

/// Parse "lat, lon" (also `;`/`~` separated, optional ° and
/// N/S/E/W hemisphere letters). Range-checked.
pub(crate) fn parse_coords(s: &str) -> Option<(f64, f64)> {
    let mut parts = s.split([',', ';', '~']);
    let lat = parse_coord_part(parts.next()?, true)?;
    let lon = parse_coord_part(parts.next()?, false)?;
    if parts.next().is_some() {
        return None;
    }
    valid_coords(lat, lon)
}

fn parse_coord_part(part: &str, is_lat: bool) -> Option<f64> {
    let p = part.trim().trim_end_matches('°').trim();
    let (num, hemi) = match p.chars().last() {
        Some(c @ ('N' | 'S' | 'E' | 'W' | 'n' | 's' | 'e' | 'w')) => (
            p[..p.len() - 1].trim().trim_end_matches('°').trim(),
            Some(c.to_ascii_uppercase()),
        ),
        _ => (p, None),
    };
    if let Some(h) = hemi {
        // Hemisphere must match the axis.
        if is_lat != matches!(h, 'N' | 'S') {
            return None;
        }
    }
    let mut value: f64 = num.parse().ok()?;
    if matches!(hemi, Some('S' | 'W')) {
        value = -value.abs();
    }
    Some(value)
}

/// Standalone coordinates need a decimal point or a hemisphere
/// marker, so a plain pair of integers ("30, 31" — a list, a
/// score) is not claimed as a location.
fn parse_standalone_coordinates(s: &str) -> Option<(f64, f64)> {
    if s.lines().count() > 1 {
        return None;
    }
    let has_decimal = s.contains('.');
    let has_hemi = s.chars().any(|c| matches!(c, 'N' | 'S' | 'E' | 'W'));
    if !has_decimal && !has_hemi {
        return None;
    }
    parse_coords(s)
}

pub(crate) fn fmt_coord(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".to_string()
    } else {
        s.to_string()
    }
}

/// Conservative phone detection.
///
/// - International (`+…`): 7–15 digits (E.164 bounds). The
///   country is only reported for a small table of unambiguous
///   calling codes — never inferred from digit count.
/// - National formatted numbers: separators/parentheses are
///   required and grouping must look phone-like. A bare run of
///   digits is *not* a phone number (it could be an ID, an
///   order number, a date…), and no country is claimed.
fn classify_phone(s: &str) -> Option<(String, f32, Option<String>)> {
    if s.lines().count() > 1
        || s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '+' | ' ' | '-' | '(' | ')' | '.'))
    {
        return None;
    }
    let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    if !(7..=15).contains(&digits.len()) {
        return None;
    }
    if let Some(rest) = s.strip_prefix('+') {
        if rest.contains('+') || digits.starts_with('0') {
            return None;
        }
        let detail = calling_code_country(&digits).map(|(code, name)| format!("+{code} · {name}"));
        let confidence = if digits.len() >= 8 { 0.95 } else { 0.8 };
        return Some((format!("+{digits}"), confidence, detail));
    }
    if s.contains('+') {
        return None;
    }
    // National: needs visible formatting.
    let has_parens = s.contains('(') && s.contains(')');
    let groups: Vec<&str> = s
        .split(|c: char| !c.is_ascii_digit())
        .filter(|g| !g.is_empty())
        .collect();
    if groups.len() < 2 {
        return None; // bare digits: ambiguous, leave as Text
    }
    if groups.iter().any(|g| g.len() > 5) {
        return None;
    }
    // Date-like 2027-01-02 is not a phone number.
    if groups.len() == 3
        && groups[0].len() == 4
        && (groups[0].starts_with("19") || groups[0].starts_with("20"))
        && groups[1].len() == 2
        && groups[2].len() == 2
    {
        return None;
    }
    if groups.len() == 2 && digits.len() > 8 && !has_parens {
        return None;
    }
    Some((digits, 0.7, None))
}

/// Small table of calling codes whose country is unambiguous.
/// `+1` is North America generally (US/CA/…), `+7` is omitted
/// (Russia/Kazakhstan). Longest prefix wins.
fn calling_code_country(digits: &str) -> Option<(&'static str, &'static str)> {
    const CODES: [(&str, &str); 16] = [
        ("971", "United Arab Emirates"),
        ("966", "Saudi Arabia"),
        ("974", "Qatar"),
        ("965", "Kuwait"),
        ("20", "Egypt"),
        ("44", "United Kingdom"),
        ("33", "France"),
        ("49", "Germany"),
        ("34", "Spain"),
        ("39", "Italy"),
        ("31", "Netherlands"),
        ("90", "Türkiye"),
        ("81", "Japan"),
        ("82", "South Korea"),
        ("86", "China"),
        ("91", "India"),
    ];
    for (code, name) in CODES {
        if digits.starts_with(code) && digits.len() > code.len() + 5 {
            return Some((code, name));
        }
    }
    if digits.starts_with('1') && digits.len() == 11 {
        return Some(("1", "North America"));
    }
    if digits.starts_with("61") && digits.len() == 11 {
        return Some(("61", "Australia"));
    }
    if digits.starts_with("55") && digits.len() >= 12 {
        return Some(("55", "Brazil"));
    }
    if digits.starts_with("52") && digits.len() == 12 {
        return Some(("52", "Mexico"));
    }
    None
}

// ----------------------------------------------------------------
// Windows file paths
// ----------------------------------------------------------------

fn classify_file_path(s: &str) -> Option<(String, f32, Option<String>)> {
    if s.lines().count() > 1 {
        return None;
    }
    // file:// URI -> Windows path
    if let Some(rest) = strip_prefix_ci(s, "file://") {
        let decoded = percent_decode(rest, false);
        let normalized = if let Some(local) = decoded.strip_prefix('/') {
            // file:///C:/Users/… -> C:\Users\…
            let bytes = local.as_bytes();
            if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
                local.replace('/', "\\")
            } else {
                format!("\\{}", local.replace('/', "\\"))
            }
        } else {
            // file://server/share/… -> \\server\share\…
            format!("\\\\{}", decoded.replace('/', "\\"))
        };
        let detail = path_detail(&normalized);
        return Some((normalized, 0.95, detail));
    }
    // Drive path C:\… or C:/…
    let bytes = s.as_bytes();
    if bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/')
        && valid_path_chars(s)
    {
        let mut normalized = s.replace('/', "\\");
        normalized.replace_range(0..1, &s[0..1].to_ascii_uppercase());
        let detail = path_detail(&normalized);
        return Some((normalized, 0.97, detail));
    }
    // UNC \\server\share\…
    if let Some(rest) = s.strip_prefix("\\\\") {
        let mut parts = rest.split('\\');
        let server = parts.next().unwrap_or("");
        let share = parts.next().unwrap_or("");
        if !server.is_empty()
            && !share.is_empty()
            && server
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
            && valid_path_chars(s)
        {
            let detail = path_detail(s);
            return Some((s.to_string(), 0.95, detail));
        }
        return None;
    }
    // %USERPROFILE%\… style environment-variable paths.
    if let Some(after_percent) = s.strip_prefix('%') {
        if let Some((var, rest)) = after_percent.split_once('%') {
            if !var.is_empty()
                && var
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                && (rest.starts_with('\\') || rest.starts_with('/'))
                && valid_path_chars(s)
            {
                let detail = path_detail(s);
                return Some((s.replace('/', "\\"), 0.85, detail));
            }
        }
    }
    None
}

fn valid_path_chars(s: &str) -> bool {
    !s.chars()
        .any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
}

fn path_detail(path: &str) -> Option<String> {
    if path.ends_with('\\') {
        return Some("Folder".to_string());
    }
    let name = path.rsplit('\\').next().unwrap_or("");
    match name.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty()
                && (1..=10).contains(&ext.len())
                && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            Some(format!(".{} file", ext.to_ascii_lowercase()))
        }
        _ => None,
    }
}

// ----------------------------------------------------------------
// Code and address heuristics (deliberately conservative)
// ----------------------------------------------------------------

/// Score-based code detection. Returns a language guess (when
/// the signals are specific) and confidence. Plain prose with a
/// semicolon or an equation stays Text.
fn code_guess(sample: &str) -> Option<(Option<&'static str>, f32)> {
    let s = sample.trim();
    if s.len() < 8 {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    let lines: Vec<&str> = s.lines().collect();
    let mut score = 0i32;

    // Strong, language-specific signals.
    let language: Option<&'static str> = if lower.contains("select ")
        && (lower.contains(" from ") || lower.contains(" where "))
        || lower.contains("insert into ")
        || lower.contains("create table ")
    {
        score += 5;
        Some("SQL")
    } else if s.starts_with("<?php") {
        score += 5;
        Some("PHP")
    } else if s.starts_with('<')
        && (lower.contains("<html")
            || lower.contains("<div")
            || lower.contains("<body")
            || lower.contains("</"))
    {
        score += 5;
        Some("HTML")
    } else if (s.starts_with('{') || s.starts_with('[')) && lower.contains("\":") {
        score += 4;
        Some("JSON")
    } else if lower.contains("#include") || lower.contains("int main(") {
        score += 5;
        Some(if lower.contains("std::") || lower.contains("cout") {
            "C++"
        } else {
            "C"
        })
    } else if lower.contains("public class ") || lower.contains("system.out.") {
        score += 5;
        Some("Java")
    } else if lower.contains("fn ") && (lower.contains("let ") || lower.contains("println!"))
        || lower.contains("impl ")
        || lower.contains("println!")
    {
        score += 5;
        Some("Rust")
    } else if lower.contains("package main") || lower.contains("func main(") {
        score += 5;
        Some("Go")
    } else if (lower.contains("def ") && lower.contains(':'))
        || lower.contains("import ")
            && (lower.contains("print(") || lines.iter().any(|l| l.trim_end().ends_with(':')))
    {
        score += 4;
        Some("Python")
    } else if lower.contains("console.log")
        || lower.contains("=>")
        || lower.contains("function ")
        || lower.contains("const ")
        || lower.contains("require(")
    {
        score += 4;
        Some(
            if lower.contains("interface ")
                || lower.contains(": string")
                || lower.contains(": number")
                || lower.contains(": boolean")
            {
                "TypeScript"
            } else {
                "JavaScript"
            },
        )
    } else if lines.iter().any(|l| {
        let t = l.trim_start();
        t.starts_with("$ ")
            || t.starts_with("sudo ")
            || t.starts_with("git ")
            || t.starts_with("cargo ")
            || t.starts_with("cd ")
            || t.starts_with("ls ")
            || t.starts_with("bun ")
            || t.starts_with("npm ")
    }) && (lines.len() > 1 || s.contains(" -") || s.contains(" && "))
    {
        score += 4;
        Some("Shell")
    } else if s.contains('{')
        && s.contains('}')
        && lower.contains(": ")
        && (lower.contains("color") || lower.contains("margin") || lower.contains("display"))
    {
        score += 4;
        Some("CSS")
    } else {
        None
    };

    // Generic code shape.
    for needle in ["();", ");", "};", "==", "!=", "&&", "||", "::", "->", " = "] {
        if s.contains(needle) {
            score += 1;
        }
    }
    if s.contains('{') && s.contains('}') {
        score += 1;
    }
    if lines.len() > 1 {
        let indented = lines
            .iter()
            .filter(|l| l.starts_with("  ") || l.starts_with('\t'))
            .count();
        if indented >= 1 {
            score += 1;
        }
        if lines.iter().filter(|l| l.trim_end().ends_with(';')).count() >= 2 {
            score += 2;
        }
    }

    if score >= 5 {
        let confidence = (0.7 + 0.03 * score as f32).min(0.95);
        Some((language, confidence))
    } else {
        None
    }
}

/// Conservative postal-address detection: a house number next
/// to a street suffix, or a PO Box. "Cairo, Egypt" and prose
/// mentioning a street stay Text; confidence stays low.
fn address_confidence(sample: &str) -> Option<f32> {
    let s = sample.trim();
    if s.len() > 200 || s.lines().count() > 3 {
        return None;
    }
    let lower = s.to_ascii_lowercase();
    if (lower.contains("p.o. box") || lower.contains("po box"))
        && s.chars().any(|c| c.is_ascii_digit())
    {
        return Some(0.75);
    }
    const SUFFIXES: [&str; 22] = [
        "street",
        "st",
        "road",
        "rd",
        "avenue",
        "ave",
        "boulevard",
        "blvd",
        "lane",
        "ln",
        "drive",
        "dr",
        "court",
        "ct",
        "place",
        "pl",
        "square",
        "sq",
        "highway",
        "hwy",
        "terrace",
        "way",
    ];
    let tokens: Vec<String> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();
    for (i, token) in tokens.iter().enumerate() {
        if SUFFIXES.contains(&token.as_str()) && i > 0 {
            // House number within the three tokens before the
            // street name, e.g. "221b baker street".
            let window = &tokens[i.saturating_sub(3)..i];
            let has_number = window
                .iter()
                .any(|t| t.chars().next().is_some_and(|c| c.is_ascii_digit()));
            if has_number {
                let has_postal = tokens
                    .iter()
                    .any(|t| t.len() == 5 && t.chars().all(|c| c.is_ascii_digit()));
                return Some(if s.contains(',') && has_postal {
                    0.8
                } else if s.contains(',') {
                    0.7
                } else {
                    0.6
                });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(input: &str) -> ContextKind {
        classify(input).kind
    }

    #[test]
    fn valid_and_invalid_urls() {
        let c = classify("https://Example.COM:443/path?q=1#top");
        assert_eq!(c.kind, ContextKind::Url);
        assert_eq!(c.normalized, "https://example.com/path?q=1#top");
        assert_eq!(c.detail.as_deref(), Some("example.com"));
        assert_eq!(kind("http://localhost:3000/x"), ContextKind::Url);
        assert_eq!(kind("www.example.com/docs"), ContextKind::Url);
        assert_eq!(
            classify("www.example.com/docs").normalized,
            "https://www.example.com/docs"
        );
        for bad in [
            "https://",
            "http://exa mple.com",
            "https://.com",
            "https://example",
            "https://example.com:99999",
            "ftp://example.com/file",
            "example.com/no-scheme",
        ] {
            assert_eq!(kind(bad), ContextKind::Text, "{bad}");
        }
    }

    #[test]
    fn map_urls_extract_provider_and_coords() {
        let g = classify("https://www.google.com/maps/place/Cairo/@30.0444,31.2357,12z");
        assert_eq!(g.kind, ContextKind::MapUrl);
        assert_eq!(g.detail.as_deref(), Some("Google Maps · 30.0444, 31.2357"));

        let gq = classify("https://maps.google.com/maps?q=Eiffel+Tower");
        assert_eq!(gq.kind, ContextKind::MapUrl);
        assert_eq!(gq.detail.as_deref(), Some("Google Maps · Eiffel Tower"));

        let bing = classify("https://www.bing.com/maps?cp=30.0444~31.2357&lvl=12");
        assert_eq!(bing.kind, ContextKind::MapUrl);
        assert!(bing.detail.unwrap().starts_with("Bing Maps · 30.0444"));

        let osm = classify("https://www.openstreetmap.org/#map=15/30.0444/31.2357");
        assert_eq!(osm.kind, ContextKind::MapUrl);
        assert!(osm.detail.unwrap().starts_with("OpenStreetMap · 30.0444"));

        let apple = classify("https://maps.apple.com/?ll=30.0444,31.2357");
        assert_eq!(apple.kind, ContextKind::MapUrl);
        assert!(apple.detail.unwrap().starts_with("Apple Maps · 30.0444"));

        // A normal Google page is not a map.
        assert_eq!(
            kind("https://www.google.com/search?q=maps"),
            ContextKind::Url
        );
    }

    #[test]
    fn email_validation() {
        let c = classify("First.Last+tag@Example.COM");
        assert_eq!(c.kind, ContextKind::Email);
        assert_eq!(c.normalized, "first.last+tag@example.com");
        assert_eq!(
            kind("mailto:someone@example.com?subject=Hi"),
            ContextKind::Email
        );
        for bad in [
            "not-an-email@",
            "@example.com",
            "a..b@example.com",
            "a@example",
            "a b@example.com",
        ] {
            assert_eq!(kind(bad), ContextKind::Text, "{bad}");
        }
    }

    #[test]
    fn phone_conservative() {
        let eg = classify("+20 100 123 4567");
        assert_eq!(eg.kind, ContextKind::Phone);
        assert_eq!(eg.normalized, "+201001234567");
        assert_eq!(eg.detail.as_deref(), Some("+20 · Egypt"));

        let us = classify("(555) 123-4567");
        assert_eq!(us.kind, ContextKind::Phone);
        assert_eq!(us.detail, None); // no country from formatting

        // Ambiguous bare digits and dates are not phone numbers.
        assert_eq!(kind("01001234567"), ContextKind::Text);
        assert_eq!(kind("1234567"), ContextKind::Text);
        assert_eq!(kind("2027-01-02"), ContextKind::Text);
        assert_eq!(kind("+0123456789"), ContextKind::Text);
        assert_eq!(kind("tel:+442071234567"), ContextKind::Phone);
    }

    #[test]
    fn coordinates_validated() {
        let c = classify("30.0444, 31.2357");
        assert_eq!(c.kind, ContextKind::Coordinates);
        assert_eq!(c.normalized, "30.0444, 31.2357");
        assert_eq!(kind("30.0444° N, 31.2357° E"), ContextKind::Coordinates);
        assert_eq!(kind("-33.8688, 151.2093"), ContextKind::Coordinates);
        for bad in ["91.0, 31.0", "30.0, 181.0", "30, 31", "0.0, 0.0", "30.0,"] {
            assert_ne!(kind(bad), ContextKind::Coordinates, "{bad}");
        }
    }

    #[test]
    fn windows_paths() {
        let c = classify(r"C:\Users\me\Documents\notes.txt");
        assert_eq!(c.kind, ContextKind::FilePath);
        assert_eq!(c.detail.as_deref(), Some(".txt file"));
        assert_eq!(kind("c:/Users/me/file.rs"), ContextKind::FilePath);
        assert_eq!(
            classify("c:/Users/me/file.rs").normalized,
            r"C:\Users\me\file.rs"
        );
        assert_eq!(
            kind(r"\\server\share\folder\file.pdf"),
            ContextKind::FilePath
        );
        let f = classify("file:///C:/Users/me/My%20File.txt");
        assert_eq!(f.kind, ContextKind::FilePath);
        assert_eq!(f.normalized, r"C:\Users\me\My File.txt");
        assert_eq!(
            kind(r"%USERPROFILE%\Downloads\a.zip"),
            ContextKind::FilePath
        );
        // Not paths:
        assert_eq!(kind("C: relative"), ContextKind::Text);
        assert_eq!(kind(r"C:\bad<name>.txt"), ContextKind::Text);
    }

    #[test]
    fn code_heuristics() {
        let rust = classify("fn main() {\n    println!(\"hi\");\n}");
        assert_eq!(rust.kind, ContextKind::Code);
        assert_eq!(rust.detail.as_deref(), Some("Rust"));
        assert_eq!(
            classify("const add = (a, b) => a + b;").detail.as_deref(),
            Some("JavaScript")
        );
        assert_eq!(
            classify("SELECT * FROM users WHERE id = 1;")
                .detail
                .as_deref(),
            Some("SQL")
        );
        assert_eq!(
            classify("def greet(name):\n    print(name)")
                .detail
                .as_deref(),
            Some("Python")
        );
        // Prose is not code.
        assert_eq!(
            kind("Hello world, this is a sentence; it has a semicolon."),
            ContextKind::Text
        );
        assert_eq!(kind("x = 5"), ContextKind::Text);
    }

    #[test]
    fn address_conservative() {
        let c = classify("221B Baker Street, London");
        assert_eq!(c.kind, ContextKind::Address);
        assert!(c.confidence < 0.85);
        assert_eq!(
            kind("123 Main St, Springfield, IL 62704"),
            ContextKind::Address
        );
        assert_eq!(kind("Cairo, Egypt"), ContextKind::Text);
        assert_eq!(
            kind("I live on Baker Street and I like it a lot"),
            ContextKind::Text
        );
    }

    #[test]
    fn sensitive_detection() {
        for (input, _why) in [
            ("password: correcthorsebatterystaple", "labelled"),
            ("api_key=abcd1234efgh5678", "labelled"),
            ("ghp_1234567890abcdefghijklmnopqrstuv", "token"),
            ("Bearer abcdefghijklmnopqrstuvwxyz012345", "bearer"),
            ("4242 4242 4242 4242", "card"),
            ("https://user:hunter2pass@example.com/", "url password"),
            ("https://example.com/reset?token=abcdef123456", "url token"),
        ] {
            let c = classify(input);
            assert_eq!(c.kind, ContextKind::Sensitive, "{input}");
            assert_eq!(c.normalized, MASK);
            assert_eq!(c.preview, MASK);
            assert!(!c.preview.contains("hunter2"));
        }
        // Not sensitive: git SHA, UUID, prose about passwords,
        // a short numeric code.
        assert_ne!(
            kind("da39a3ee5e6b4b0d3255bfef95601890afd80709"),
            ContextKind::Sensitive
        );
        assert_ne!(
            kind("550e8400-e29b-41d4-a716-446655440000"),
            ContextKind::Sensitive
        );
        assert_eq!(kind("I forgot my password again today"), ContextKind::Text);
        assert_eq!(kind("123456"), ContextKind::Text);
        // A card-like number that fails Luhn is not flagged.
        assert_ne!(kind("4242 4242 4242 4241"), ContextKind::Sensitive);
    }

    #[test]
    fn plain_text_and_empty() {
        assert_eq!(kind("Just a normal sentence."), ContextKind::Text);
        assert_eq!(kind(""), ContextKind::Text);
        assert_eq!(kind("   \n  "), ContextKind::Text);
        let c = classify("  hello   world  ");
        assert_eq!(c.original, "  hello   world  ");
        assert_eq!(c.normalized, "hello   world");
    }
}
