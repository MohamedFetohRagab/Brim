//! Context Engine Phase C: shared UI + action execution.
//!
//! Used by the contextual notch card (app.rs) and the
//! Smart Clipboard page (pages/clipboard.rs). The pure
//! classification/action registry stays in `crate::context`;
//! this module is the only place a `ContextAction` is
//! actually run, and only from an explicit button click —
//! nothing here fires on classify, hover or selection.
//!
//! Privacy: sensitive content has no actions (registry
//! guarantee) and its preview is masked; this module never
//! renders `Classified::original`, never logs payloads, and
//! URI opening goes through the scheme allowlist in
//! `win::open_uri`.

use crate::context::{actions_for, ActionExecution, Classified, ContextAction, ContextKind};
use crate::icons::{self, Icon};
use crate::theme;
use eframe::egui;

/// Short chip text for clipboard entries.
pub fn kind_chip(kind: ContextKind) -> &'static str {
    match kind {
        ContextKind::Url => "URL",
        ContextKind::MapUrl => "MAP",
        ContextKind::Email => "EMAIL",
        ContextKind::Phone => "PHONE",
        ContextKind::Coordinates => "COORDS",
        ContextKind::Address => "ADDRESS",
        ContextKind::Code => "CODE",
        ContextKind::FilePath => "PATH",
        ContextKind::Text => "TEXT",
        ContextKind::Sensitive => "PRIVATE",
    }
}

pub fn kind_icon(kind: ContextKind) -> Icon {
    match kind {
        ContextKind::Url => icons::GLOBE,
        ContextKind::MapUrl | ContextKind::Coordinates | ContextKind::Address => icons::PIN,
        ContextKind::Email => icons::NOTE,
        ContextKind::Phone => icons::BELL,
        ContextKind::Code => icons::PEN,
        ContextKind::FilePath => icons::FOLDER,
        ContextKind::Text => icons::CLIPBOARD,
        ContextKind::Sensitive => icons::SAFE,
    }
}

/// Map the registry's stable icon ids onto Brim's icon set.
/// `None` = text-only button (label carries the meaning).
fn action_icon(icon: &str) -> Option<Icon> {
    match icon {
        "copy" => Some(icons::CLIPBOARD),
        "qr-code" => Some(icons::GRID),
        "external-link" => Some(icons::GLOBE),
        "map-pin" => Some(icons::PIN),
        "mail" | "message" => Some(icons::NOTE),
        "phone" => Some(icons::BELL),
        "folder-open" => Some(icons::FOLDER),
        "eye" | "search" => Some(icons::SEARCH),
        _ => None,
    }
}

/// Button-sized label per action id (the registry label is
/// the full description, used as hover text).
fn short_label(action: &ContextAction) -> &'static str {
    match action.id {
        "open" => "Open",
        "open-maps" | "open-google-maps" => "Maps",
        "compose" => "Email",
        "call" => "Call",
        "sms" => "SMS",
        "copy" => "Copy",
        "copy-coords" => "Coords",
        "copy-query" => "Place name",
        "copy-file-uri" => "File URI",
        "qr" => "QR code",
        "reveal" => "Reveal",
        "search" => "Search",
        _ => action.label,
    }
}

/// Actions for `classified` minus the user's disabled ids
/// (Settings > Context & Clipboard). Sensitive content
/// already yields an empty list from the registry.
pub fn filtered_actions(classified: &Classified, disabled: &[String]) -> Vec<ContextAction> {
    actions_for(classified)
        .into_iter()
        .filter(|a| !disabled.iter().any(|d| d.eq_ignore_ascii_case(a.id)))
        .collect()
}

/// Actions for the contextual NOTCH only (user feedback,
/// 2 Jan 2027): the pill stays exactly as-is and shows
/// ONLY the genuinely useful specific action(s) — no
/// header, no content preview, no generic copy/search.
/// Link -> Open + QR, email -> Compose, phone -> Call.
/// Ordinary text and code have no useful notch action, so
/// they return empty and NOTHING is shown at all. The
/// Smart Clipboard page keeps the full registry via
/// `filtered_actions`.
pub fn notch_actions(classified: &Classified, disabled: &[String]) -> Vec<ContextAction> {
    let keep: &[&str] = match classified.kind {
        ContextKind::Url | ContextKind::MapUrl => &["open", "qr"],
        ContextKind::Email => &["compose"],
        ContextKind::Phone => &["call"],
        ContextKind::Coordinates | ContextKind::Address => &["open-maps", "qr"],
        ContextKind::FilePath => &["open", "reveal"],
        ContextKind::Text | ContextKind::Code | ContextKind::Sensitive => return Vec::new(),
    };
    filtered_actions(classified, disabled)
        .into_iter()
        .filter(|a| keep.contains(&a.id))
        .collect()
}

/// Icon+label geometry for action buttons. The icon and
/// label are ONE group, centred as a unit in the button
/// (2 Jan 2027 user screenshot: the icon sat far left and
/// the label off-centre because drawing started at a fixed
/// 12px left inset while the width formula reserved only
/// 6px on the right). Widths below reserve exactly
/// group + equal side padding, and `draw_icon_label`
/// re-centres from the measured label, so the group stays
/// centred even while the press-shrink animates. Totals
/// are unchanged from before (38px over the label with an
/// icon), so Open/Copy/QR code still fit one row beside
/// the QR panel.
const ACTION_ICON: f32 = 14.0;
const ACTION_ICON_GAP: f32 = 5.0;
const ACTION_PAD: f32 = 19.0; // both sides together (9.5 each)
const COMPACT_ICON: f32 = 13.0;
const COMPACT_ICON_GAP: f32 = 5.0;
const COMPACT_PAD: f32 = 20.0; // both sides together (10 each)

/// Draw `icon` (if any) close to `label`, the pair centred
/// horizontally and vertically inside `rect`.
#[allow(clippy::too_many_arguments)]
fn draw_icon_label(
    ui: &egui::Ui,
    rect: egui::Rect,
    icon: Option<Icon>,
    icon_size: f32,
    gap: f32,
    label: &str,
    font: egui::FontId,
    fg: egui::Color32,
) {
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, fg);
    let icon_w = if icon.is_some() { icon_size + gap } else { 0.0 };
    let group_w = icon_w + galley.size().x;
    let start_x = rect.center().x - group_w / 2.0;
    if let Some(icon) = icon {
        icons::draw(
            ui.painter(),
            egui::pos2(start_x + icon_size / 2.0, rect.center().y),
            icon,
            icon_size,
            fg,
        );
    }
    ui.painter().galley(
        egui::pos2(start_x + icon_w, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
}

/// Compact single-row action buttons sized to live inside
/// the collapsed pill (22px tall, no wrapping).
fn compact_button_width(ui: &egui::Ui, action: &ContextAction) -> f32 {
    let label = short_label(action);
    let text_w = ui
        .painter()
        .layout_no_wrap(
            label.to_string(),
            egui::FontId::proportional(12.0),
            theme::text(),
        )
        .size()
        .x;
    let icon_w = if action_icon(action.icon).is_some() {
        COMPACT_ICON + COMPACT_ICON_GAP
    } else {
        0.0
    };
    text_w + icon_w + COMPACT_PAD
}

pub fn notch_action_buttons(
    ui: &mut egui::Ui,
    actions: &[ContextAction],
    accent: egui::Color32,
) -> Option<ContextAction> {
    // Perfectly centered where the clock normally sits
    // (user, 2 Jan 2027): measure exact button widths,
    // never estimate, and offset by half the remainder.
    let gap = 6.0;
    let total: f32 = actions
        .iter()
        .map(|a| compact_button_width(ui, a))
        .sum::<f32>()
        + gap * actions.len().saturating_sub(1) as f32;
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(gap, 0.0);
        ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
        for (i, action) in actions.iter().enumerate() {
            if compact_action_button(ui, action, accent, i == 0) {
                clicked = Some(action.clone());
            }
        }
    });
    clicked
}

fn compact_action_button(
    ui: &mut egui::Ui,
    action: &ContextAction,
    accent: egui::Color32,
    primary: bool,
) -> bool {
    let label = short_label(action);
    let font = egui::FontId::proportional(12.0);
    let icon = action_icon(action.icon);
    let w = compact_button_width(ui, action);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 22.0), egui::Sense::click());
    let resp = theme::pointer(resp).on_hover_text(action.label);
    let (hover, press) = theme::interaction(ui, &resp);
    let r = rect.shrink(press * 0.6);
    let (fill, fg) = if primary {
        (
            accent.gamma_multiply(0.92 + hover * 0.13 - press * 0.08),
            theme::on_accent(accent),
        )
    } else {
        (
            theme::card().lerp_to_gamma(accent.gamma_multiply(0.18), hover),
            theme::text(),
        )
    };
    ui.painter().rect_filled(r, 11.0, fill);
    if !primary {
        ui.painter().rect_stroke(
            r,
            11.0,
            egui::Stroke::new(1.0_f32, theme::border()),
            egui::StrokeKind::Inside,
        );
    }
    draw_icon_label(ui, r, icon, COMPACT_ICON, COMPACT_ICON_GAP, label, font, fg);
    theme::focus_ring(ui.painter(), rect, 11.0, &resp, accent);
    let enabled = ui.is_enabled();
    let name = action.label.to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name.clone()));
    resp.clicked()
}

/// Truncate to `max` chars with an ellipsis. Char-based,
/// never splits a UTF-8 boundary.
pub fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Display preview for a classified value. Sensitive
/// previews are already masked by the classifier; the
/// original is never used for display anywhere.
pub fn preview_text(classified: &Classified, max_len: usize) -> String {
    if classified.kind == ContextKind::Sensitive {
        return classified.preview.clone();
    }
    truncate_chars(&classified.preview, max_len.max(4))
}

/// What a finished action means for the calling surface.
pub enum ExecResult {
    /// External app/URI opened; surface may dismiss.
    Done,
    /// Text copied; surface shows "Copied" briefly.
    Copied,
    /// Caller renders this payload as a QR code.
    ShowQr(String),
}

/// Run one action from an explicit click. Errors are
/// short user-facing strings for the card/page message
/// line; payloads are never included in them.
pub fn execute(ctx: &egui::Context, action: &ContextAction) -> Result<ExecResult, String> {
    match &action.execution {
        ActionExecution::OpenUri(uri) => {
            if crate::win::open_uri(uri) {
                Ok(ExecResult::Done)
            } else {
                Err("Could not open that link".to_string())
            }
        }
        ActionExecution::SearchWeb(query) => {
            if crate::win::open_uri(&search_url(query)) {
                Ok(ExecResult::Done)
            } else {
                Err("Could not open search".to_string())
            }
        }
        ActionExecution::CopyText(text) => {
            ctx.copy_text(text.clone());
            Ok(ExecResult::Copied)
        }
        ActionExecution::ShowQr(payload) => Ok(ExecResult::ShowQr(payload.clone())),
        ActionExecution::OpenPath(path) => {
            let path = expand_env_path(path);
            if !std::path::Path::new(&path).exists() {
                return Err("That path does not exist".to_string());
            }
            if crate::win::open_path(&path) {
                Ok(ExecResult::Done)
            } else {
                Err("Could not open that path".to_string())
            }
        }
        ActionExecution::RevealPath(path) => {
            let path = expand_env_path(path);
            if !std::path::Path::new(&path).exists() {
                return Err("That path does not exist".to_string());
            }
            if crate::win::reveal_path(&path) {
                Ok(ExecResult::Done)
            } else {
                Err("Could not reveal that path".to_string())
            }
        }
    }
}

fn search_url(query: &str) -> String {
    let mut out = String::from("https://www.google.com/search?q=");
    for b in query.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Expand `%VAR%` segments from the environment so a
/// classified `%USERPROFILE%\file.txt` can be checked and
/// opened. Unknown variables are left as-is, which makes
/// the existence check fail closed instead of guessing.
fn expand_env_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut rest = path;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) if end > 0 => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(value) => out.push_str(&value),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Wrapped row of action buttons (icon + short label; full
/// registry label as hover text). First action is primary.
/// Returns the clicked action, if any.
pub fn action_buttons(
    ui: &mut egui::Ui,
    actions: &[ContextAction],
    accent: egui::Color32,
) -> Option<ContextAction> {
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (i, action) in actions.iter().enumerate() {
            if action_button(ui, action, accent, i == 0) {
                clicked = Some(action.clone());
            }
        }
    });
    clicked
}

/// Exact width `action_button` will allocate (label +
/// optional icon + padding), so callers can fit a card to
/// the wrapped rows instead of reserving a guessed height
/// (2 Jan 2027: the guessed 88px left a huge empty gap
/// under one-row action bars in Smart Clipboard).
fn action_button_width(ui: &egui::Ui, action: &ContextAction) -> f32 {
    let font = egui::FontId::proportional(12.5);
    let text_w = ui
        .painter()
        .layout_no_wrap(short_label(action).to_string(), font, theme::text())
        .size()
        .x;
    let icon_w = if action_icon(action.icon).is_some() {
        ACTION_ICON + ACTION_ICON_GAP
    } else {
        0.0
    };
    // Same total as before (label + 38 with an icon) keeps
    // Open/Copy/QR code in one row beside the QR panel
    // (2 Jan 2027 user feedback: never stack them in a
    // column); only the inside distribution changed.
    text_w + icon_w + if icon_w > 0.0 { ACTION_PAD } else { 18.0 }
}

/// Height of the wrapped action-button rows at `width`
/// (30px rows, 6px gaps — mirrors `action_buttons`).
pub fn action_buttons_height(ui: &egui::Ui, actions: &[ContextAction], width: f32) -> f32 {
    if actions.is_empty() {
        return 0.0;
    }
    let mut rows = 1u32;
    let mut x = 0.0f32;
    for action in actions {
        let w = action_button_width(ui, action);
        if x > 0.0 && x + 6.0 + w > width {
            rows += 1;
            x = w;
        } else {
            x += if x > 0.0 { 6.0 } else { 0.0 } + w;
        }
    }
    rows as f32 * 30.0 + (rows - 1) as f32 * 6.0
}

fn action_button(
    ui: &mut egui::Ui,
    action: &ContextAction,
    accent: egui::Color32,
    primary: bool,
) -> bool {
    let label = short_label(action);
    let font = egui::FontId::proportional(12.5);
    let icon = action_icon(action.icon);
    let w = action_button_width(ui, action);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 30.0), egui::Sense::click());
    let resp = theme::pointer(resp).on_hover_text(action.label);
    let (hover, press) = theme::interaction(ui, &resp);
    let r = rect.shrink(press * 0.6);
    let (fill, fg) = if primary {
        (
            accent.gamma_multiply(0.92 + hover * 0.13 - press * 0.08),
            theme::on_accent(accent),
        )
    } else {
        (
            theme::card().lerp_to_gamma(accent.gamma_multiply(0.18), hover),
            theme::text(),
        )
    };
    ui.painter().rect_filled(r, 9.0, fill);
    if !primary {
        ui.painter().rect_stroke(
            r,
            9.0,
            egui::Stroke::new(1.0_f32, theme::border()),
            egui::StrokeKind::Inside,
        );
    }
    draw_icon_label(ui, r, icon, ACTION_ICON, ACTION_ICON_GAP, label, font, fg);
    theme::focus_ring(ui.painter(), rect, 9.0, &resp, accent);
    let enabled = ui.is_enabled();
    let name = action.label.to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name.clone()));
    resp.clicked()
}

/// Small kind chip (URL / EMAIL / …). Returns the response
/// so callers can make it a click target (clipboard page
/// expand toggle); pass `clickable=false` for display only.
pub fn kind_chip_ui(
    ui: &mut egui::Ui,
    kind: ContextKind,
    accent: egui::Color32,
    clickable: bool,
) -> egui::Response {
    let label = kind_chip(kind);
    let font = egui::FontId::proportional(10.0);
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), accent)
        .size()
        .x;
    let sense = if clickable {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(text_w + 16.0, 18.0), sense);
    let resp = if clickable {
        theme::pointer(resp)
    } else {
        resp
    };
    let (hover, _) = theme::interaction(ui, &resp);
    let color = if kind == ContextKind::Sensitive {
        theme::danger_soft()
    } else {
        accent
    };
    ui.painter()
        .rect_filled(rect, 9.0, color.gamma_multiply(0.16 + hover * 0.10));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        color,
    );
    resp
}

/// Draw a QR matrix (from `context::qr::qr_matrix`, no
/// quiet zone) as a white rounded square of `size` points,
/// adding the standard 4-module quiet zone. Modules are
/// painted as merged horizontal runs to keep shape count
/// low for dense codes.
pub fn draw_qr(ui: &mut egui::Ui, matrix: &[Vec<bool>], size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 10.0, egui::Color32::WHITE);
    let n = matrix.len();
    if n == 0 {
        return;
    }
    let cell = size / (n + 8) as f32;
    let origin = rect.min + egui::vec2(4.0 * cell, 4.0 * cell);
    for (y, row) in matrix.iter().enumerate() {
        let mut x = 0;
        while x < row.len() {
            if row[x] {
                let start = x;
                while x < row.len() && row[x] {
                    x += 1;
                }
                let run = egui::Rect::from_min_size(
                    origin + egui::vec2(start as f32 * cell, y as f32 * cell),
                    egui::vec2((x - start) as f32 * cell, cell),
                );
                // Hairline overlap so module seams do not
                // show at fractional DPI scales.
                painter.rect_filled(run.expand(0.25), 0.0, egui::Color32::BLACK);
            } else {
                x += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::classify;

    #[test]
    fn disabled_actions_are_filtered() {
        let c = classify("https://example.com/docs");
        let all = filtered_actions(&c, &[]);
        assert_eq!(all.len(), 3);
        let some = filtered_actions(&c, &["QR".to_string(), "search".to_string()]);
        assert!(some.iter().all(|a| a.id != "qr"));
        assert_eq!(some.len(), 2);
        // Sensitive: nothing, whatever the settings.
        let s = classify("password: correcthorsebatterystaple");
        assert!(filtered_actions(&s, &[]).is_empty());
        assert_eq!(preview_text(&s, 80), "••••••••");
    }

    #[test]
    fn notch_actions_are_specific_only() {
        let ids = |input: &str| {
            notch_actions(&classify(input), &[])
                .iter()
                .map(|a| a.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            ids("https://github.com/MohamedFetohRagab/Brim"),
            ["open", "qr"]
        );
        assert_eq!(ids("a@example.com"), ["compose"]);
        assert_eq!(ids("+20 100 123 4567"), ["call"]);
        assert_eq!(ids("30.0444, 31.2357"), ["open-maps", "qr"]);
        // Ordinary text / code / sensitive: nothing at all.
        assert!(ids("just some ordinary words here").is_empty());
        assert!(ids("fn main() {\n    println!(\"hi\");\n}").is_empty());
        assert!(ids("password: correcthorsebatterystaple").is_empty());
        // Disabled settings still respected.
        assert!(notch_actions(&classify("a@example.com"), &["compose".into()]).is_empty());
    }

    #[test]
    fn truncate_is_char_safe() {
        assert_eq!(truncate_chars("hello", 10), "hello");
        assert_eq!(truncate_chars("héllo wörld", 5), "héll…");
        assert_eq!(truncate_chars("القاهرة", 3), "ال…");
    }

    #[test]
    fn search_url_encodes_query() {
        assert_eq!(
            search_url("a b&c=d"),
            "https://www.google.com/search?q=a%20b%26c%3Dd"
        );
    }

    #[test]
    fn env_path_expansion_fails_closed() {
        std::env::set_var("BRIM_TEST_HOME", r"C:\Users\test");
        assert_eq!(
            expand_env_path(r"%BRIM_TEST_HOME%\file.txt"),
            r"C:\Users\test\file.txt"
        );
        // Unknown var stays literal -> existence check fails.
        assert_eq!(
            expand_env_path(r"%BRIM_NO_SUCH_VAR%\file.txt"),
            r"%BRIM_NO_SUCH_VAR%\file.txt"
        );
        assert_eq!(expand_env_path(r"C:\plain\path"), r"C:\plain\path");
    }
}
