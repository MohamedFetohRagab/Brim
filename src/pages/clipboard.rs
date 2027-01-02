use crate::config::{ClipboardPins, Config};
use crate::context::{classify, Classified, ContextAction, ContextKind};
use crate::context_ui;
use crate::icons;
use crate::state::{clip_pin_key, ClipCmd, ClipItem, ClipKind, ClipState};
use crate::theme;
use eframe::egui;
use std::collections::HashMap;
use std::sync::mpsc::Sender;

/// Clipboard page (31 Dec 2026): every copy — text, images,
/// files — captured by win/clipboard.rs and merged with the
/// Win+V history when Windows allows reading it. Click an
/// item to put it back on the
/// Windows clipboard, trash deletes it from history, Clear
/// All clears history. The pin is Brim-only: pinned items
/// float to the top here and the pin survives restarts
/// (clipboard-pins.json); Windows' own pin is untouched.
/// Thumbnails are shown at ~92x60 pt; 256 px covers HiDPI
/// and the cover-crop without uploading a native-size
/// (up to 4096x4096) texture per item (audit M2).
///
/// Smart Clipboard (Context Engine Phase C): text entries
/// are classified locally (cached per entry, see
/// `classified`) and show a kind chip + detail; expanding
/// an entry offers contextual actions (open / compose /
/// QR / copy as Markdown …). Sensitive-looking entries are
/// masked and get no actions. The capture pipeline, pins,
/// delete/clear, retention, tombstones and password-manager
/// opt-outs are untouched. Classification runs on the
/// entry preview the worker already capped (600 chars), so
/// actions operate on that text — see docs/CONTEXT-ENGINE.md.
/// With smart clipboard off in Settings, the page renders
/// exactly as before.
const MAX_THUMB_PX: u32 = 256;
/// Cache entries (successes + remembered failures), FIFO.
const MAX_THUMB_CACHE: usize = 24;
/// Classification cache entries, FIFO.
const MAX_CLASSIFY_CACHE: usize = 64;

pub struct ClipPageState {
    pub pins: ClipboardPins,
    /// Decoded image thumbnails by item id, bounded.
    /// `None` remembers a decode failure / oversize image so
    /// it is not re-decoded every frame (audit M2).
    tex: HashMap<String, Option<egui::TextureHandle>>,
    tex_order: std::collections::VecDeque<String>,
    /// Classification by item id, validated against the
    /// item content hash: classify once per entry, not
    /// every frame. Bounded FIFO like the thumb cache.
    classified: HashMap<String, (u64, Classified)>,
    classified_order: std::collections::VecDeque<String>,
    /// Entry expanded to show contextual actions.
    expanded_id: Option<String>,
    /// QR view inside the expanded entry:
    /// (item id, payload, matrix).
    qr: Option<(String, String, Vec<Vec<bool>>)>,
    /// Status/error line: (item id, text, is_error).
    message: Option<(String, String, bool)>,
}

/// Allocation-free equivalent of `state::clip_is_pinned`:
/// the state helper `format!`s two strings per item, which
/// this page would otherwise pay for every item every frame.
/// Pin keys are `"{id}:{hash:x}"`; either half may match.
fn is_pinned(item: &ClipItem, pins: &[String]) -> bool {
    pins.iter().any(|pin| {
        let by_id = pin.len() > item.id.len()
            && pin.starts_with(item.id.as_str())
            && pin.as_bytes()[item.id.len()] == b':';
        if by_id {
            return true;
        }
        if item.hash == 0 {
            return false;
        }
        // Suffix after the last ':' must be the canonical
        // lowercase-hex hash (what clip_pin_key writes).
        let Some((_, suffix)) = pin.rsplit_once(':') else {
            return false;
        };
        let hex_digits = (64 - item.hash.leading_zeros()).div_ceil(4) as usize;
        suffix.len() == hex_digits && u64::from_str_radix(suffix, 16).is_ok_and(|h| h == item.hash)
    })
}

impl Default for ClipPageState {
    fn default() -> Self {
        Self {
            pins: ClipboardPins::load(),
            tex: HashMap::new(),
            tex_order: std::collections::VecDeque::new(),
            classified: HashMap::new(),
            classified_order: std::collections::VecDeque::new(),
            expanded_id: None,
            qr: None,
            message: None,
        }
    }
}

impl ClipPageState {
    fn texture(
        &mut self,
        ctx: &egui::Context,
        id: &str,
        bytes: &[u8],
    ) -> Option<egui::TextureHandle> {
        if let Some(t) = self.tex.get(id) {
            return t.clone();
        }
        let tex = decode_thumb(ctx, id, bytes);
        // Bound the cache (audit P-1/M2): successes and
        // failures together, oldest out first.
        self.tex_order.push_back(id.to_string());
        while self.tex_order.len() > MAX_THUMB_CACHE {
            if let Some(old) = self.tex_order.pop_front() {
                self.tex.remove(&old);
            }
        }
        self.tex.insert(id.to_string(), tex.clone());
        tex
    }

    /// Classify a text entry once and cache it (keyed by
    /// id, validated by content hash so a re-copied item
    /// under the same id reclassifies). The raw preview is
    /// not retained beyond the `Classified` the actions
    /// need; `original` is cleared, and for sensitive
    /// entries `normalized`/`preview` are already masked
    /// by the classifier.
    fn classified(&mut self, item: &ClipItem) -> Classified {
        if let Some((hash, cached)) = self.classified.get(&item.id) {
            if *hash == item.hash {
                return cached.clone();
            }
        }
        let mut classified = classify(&item.preview);
        classified.original.clear();
        classified.original.shrink_to_fit();
        if !self.classified.contains_key(&item.id) {
            self.classified_order.push_back(item.id.clone());
            while self.classified_order.len() > MAX_CLASSIFY_CACHE {
                if let Some(old) = self.classified_order.pop_front() {
                    self.classified.remove(&old);
                }
            }
        }
        self.classified
            .insert(item.id.clone(), (item.hash, classified.clone()));
        classified
    }

    fn toggle_pin(&mut self, item: &ClipItem) {
        if is_pinned(item, &self.pins.keys) {
            let by_id = format!("{}:", item.id);
            let by_hash = format!(":{:x}", item.hash);
            self.pins
                .keys
                .retain(|k| !k.starts_with(&by_id) && !(item.hash != 0 && k.ends_with(&by_hash)));
        } else {
            self.pins.keys.push(clip_pin_key(item));
            self.pins.keys.truncate(50);
        }
        self.pins.save();
    }
}

/// Decode + downscale one thumbnail. Dimensions are read
/// from the header first so an oversize image is rejected
/// without a full decode; the uploaded texture is at most
/// MAX_THUMB_PX on its long side (audit M2).
fn decode_thumb(ctx: &egui::Context, id: &str, bytes: &[u8]) -> Option<egui::TextureHandle> {
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return None;
    }
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let img = if w > MAX_THUMB_PX || h > MAX_THUMB_PX {
        // Preserve aspect (cover-crop in the card uses it).
        let scale = MAX_THUMB_PX as f32 / w.max(h) as f32;
        let nw = ((w as f32 * scale).round() as u32).max(1);
        let nh = ((h as f32 * scale).round() as u32).max(1);
        image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let size = [img.width() as usize, img.height() as usize];
    Some(ctx.load_texture(
        format!("clip-{id}"),
        egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()),
        egui::TextureOptions::LINEAR,
    ))
}

pub fn ui(
    ui: &mut egui::Ui,
    state: &ClipState,
    page: &mut ClipPageState,
    cmd: &Sender<ClipCmd>,
    cfg: &Config,
    accent: egui::Color32,
) {
    let smart = cfg.smart_clipboard_enabled;
    // Header: title + count, Clear All pill top-right.
    ui.horizontal(|ui| {
        icons::ui_icon(ui, icons::CLIPBOARD, theme::ICON_LG - 1.0, accent);
        ui.add_space(theme::SPACE_XS / 2.0);
        theme::label(ui, theme::title("Clipboard"));
        if !state.items.is_empty() {
            theme::label(ui, theme::dim(&format!("· {}", state.items.len())));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !state.items.is_empty() {
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(96.0, 28.0), egui::Sense::click());
                let resp = theme::pointer(resp);
                let (hover, press) = theme::interaction(ui, &resp);
                theme::surface(
                    ui.painter(),
                    rect,
                    theme::RADIUS_MEDIUM,
                    theme::card_hover().gamma_multiply(0.35 + hover * 0.5),
                    hover,
                    press,
                );
                if hover > 0.01 {
                    ui.painter().rect_filled(
                        rect.shrink(press * 0.5),
                        theme::RADIUS_MEDIUM,
                        theme::danger().gamma_multiply(0.10 * hover),
                    );
                }
                theme::focus_ring(ui.painter(), rect, theme::RADIUS_MEDIUM, &resp, accent);
                icons::draw(
                    ui.painter(),
                    egui::pos2(rect.min.x + 18.0, rect.center().y),
                    icons::TRASH,
                    11.5,
                    theme::text_faint().lerp_to_gamma(theme::danger_soft(), hover),
                );
                ui.painter().text(
                    egui::pos2(rect.min.x + 29.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    "Clear All",
                    egui::FontId::proportional(theme::TYPE_LABEL),
                    theme::text_dim().lerp_to_gamma(theme::text(), hover),
                );
                if resp.clicked() {
                    page.expanded_id = None;
                    page.qr = None;
                    page.message = None;
                    page.classified.clear();
                    page.classified_order.clear();
                    let _ = cmd.send(ClipCmd::ClearAll);
                }
            }
        });
    });
    ui.add_space(theme::SPACE_SM - 2.0);

    // No status/diagnostic paragraph (31 Dec 2026 user
    // request — the capture-mode explanation looked bad).
    // Capture state stays in the log, not on the page.
    if state.items.is_empty() {
        let (title, body) = if !state.loaded {
            ("Loading…", "Reading clipboard")
        } else {
            (
                "Nothing copied yet",
                "Copy text, an image or files anywhere in Windows — it shows here and in Win+V. Private copies from password managers are never recorded.",
            )
        };
        theme::empty_state(ui, icons::CLIPBOARD, title, body, accent);
        return;
    }

    // Pinned-first order as indices into state.items — no
    // per-frame deep clone of every item incl. image bytes
    // (audit M2). Pin state is computed once per item here
    // and reused for the section headers and card edge.
    let pinned: Vec<bool> = state
        .items
        .iter()
        .map(|i| is_pinned(i, &page.pins.keys))
        .collect();
    let pinned_count = pinned.iter().filter(|p| **p).count();
    let mut order: Vec<usize> = Vec::with_capacity(state.items.len());
    order.extend((0..state.items.len()).filter(|&i| pinned[i]));
    order.extend((0..state.items.len()).filter(|&i| !pinned[i]));
    let mut use_id: Option<String> = None;
    let mut delete_id: Option<String> = None;
    let mut pin_idx: Option<usize> = None;
    let mut expand_toggle_id: Option<String> = None;
    let mut action_click: Option<(String, ContextAction)> = None;
    let mut qr_copy: Option<String> = None;
    let mut qr_close = false;

    egui::ScrollArea::vertical()
        .max_height(ui.available_height())
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);
            for (idx, &item_idx) in order.iter().enumerate() {
                let item = &state.items[item_idx];
                if idx == 0 && pinned_count > 0 {
                    theme::label(ui, theme::section("PINNED IN BRIM"));
                    ui.add_space(4.0);
                }
                if idx == pinned_count && pinned_count > 0 {
                    ui.add_space(2.0);
                    theme::label(ui, theme::section("HISTORY · SAME AS WIN+V"));
                    ui.add_space(4.0);
                }
                let pinned = pinned[item_idx];
                // Smart Clipboard: classify text entries
                // (cached). Images/files keep the legacy
                // presentation and actions.
                let classified = if smart && item.kind == ClipKind::Text {
                    Some(page.classified(item))
                } else {
                    None
                };
                let sensitive = classified
                    .as_ref()
                    .is_some_and(|c| c.kind == ContextKind::Sensitive);
                let expanded = classified.is_some()
                    && !sensitive
                    && page.expanded_id.as_deref() == Some(item.id.as_str());
                let qr_open = expanded && page.qr.as_ref().is_some_and(|(id, _, _)| id == &item.id);
                let base_h = if item.kind == ClipKind::Image {
                    76.0
                } else if classified.is_some() {
                    64.0
                } else {
                    52.0
                };
                // Expanded height fits the wrapped action
                // rows (4-5 actions wrap to two) plus an
                // optional status line; QR view is taller.
                let card_h = if qr_open {
                    base_h + 252.0
                } else if expanded {
                    let action_count = classified.as_ref().map_or(0, |c| {
                        context_ui::filtered_actions(c, &cfg.context_disabled_actions).len()
                    });
                    let mut extra = if action_count > 3 { 88.0 } else { 52.0 };
                    if page
                        .message
                        .as_ref()
                        .is_some_and(|(mid, _, _)| mid == &item.id)
                    {
                        extra += 20.0;
                    }
                    base_h + extra
                } else {
                    base_h
                };
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), card_h),
                    egui::Sense::click(),
                );
                let resp = theme::pointer(resp);
                let (hover, press) = theme::interaction(ui, &resp);
                theme::surface(
                    ui.painter(),
                    rect,
                    theme::RADIUS_MEDIUM,
                    theme::card().lerp_to_gamma(theme::card_hover(), hover),
                    hover,
                    press,
                );
                if pinned {
                    // Accent edge marks Brim-pinned items.
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())),
                        1.5,
                        accent,
                    );
                }
                theme::focus_ring(ui.painter(), rect, theme::RADIUS_MEDIUM, &resp, accent);

                // Kind icon / image thumbnail on the left.
                // Main-row center: pin/trash/chevron stay on
                // the entry row when the card expands below.
                let main_cy = rect.min.y + base_h / 2.0;
                let thumb_rect = if item.kind == ClipKind::Image {
                    egui::Rect::from_min_size(
                        egui::pos2(rect.min.x + 8.0, rect.min.y + 8.0),
                        egui::vec2(92.0, base_h - 16.0),
                    )
                } else {
                    egui::Rect::from_center_size(
                        egui::pos2(rect.min.x + 30.0, main_cy),
                        egui::vec2(44.0, base_h - 12.0),
                    )
                };
                let mut drew_image = false;
                if item.kind == ClipKind::Image {
                    if let Some(bytes) = &item.image_png {
                        if let Some(tex) = page.texture(ui.ctx(), &item.id, bytes) {
                            // Rounded corners + cover crop
                            // (31 Dec 2026: image is just the
                            // rounded image, no label beside it).
                            let size = tex.size_vec2();
                            let rect_aspect = thumb_rect.width() / thumb_rect.height();
                            let img_aspect = size.x / size.y.max(1.0);
                            let uv = if img_aspect > rect_aspect {
                                let w = rect_aspect / img_aspect;
                                egui::Rect::from_min_max(
                                    egui::pos2((1.0 - w) / 2.0, 0.0),
                                    egui::pos2((1.0 + w) / 2.0, 1.0),
                                )
                            } else {
                                let h = img_aspect / rect_aspect;
                                egui::Rect::from_min_max(
                                    egui::pos2(0.0, (1.0 - h) / 2.0),
                                    egui::pos2(1.0, (1.0 + h) / 2.0),
                                )
                            };
                            ui.painter().add(
                                egui::epaint::RectShape::filled(
                                    thumb_rect,
                                    theme::RADIUS_SMALL,
                                    egui::Color32::WHITE,
                                )
                                .with_texture(tex.id(), uv),
                            );
                            ui.painter().rect_stroke(
                                thumb_rect,
                                theme::RADIUS_SMALL,
                                egui::Stroke::new(1.0_f32, theme::border()),
                                egui::StrokeKind::Inside,
                            );
                            drew_image = true;
                        }
                    }
                }
                if !drew_image {
                    let glyph = match (&classified, item.kind) {
                        (Some(c), _) => context_ui::kind_icon(c.kind),
                        (None, ClipKind::Image) => icons::SEARCH,
                        (None, ClipKind::Files) => icons::SAFE,
                        (None, _) => icons::CLIPBOARD,
                    };
                    ui.painter().circle_filled(
                        thumb_rect.center(),
                        17.0,
                        accent.gamma_multiply(0.14),
                    );
                    icons::draw(ui.painter(), thumb_rect.center(), glyph, 17.0, accent);
                }

                // Preview: up to two lines, cropped. Image
                // items show NO text at all — the rounded
                // image speaks for itself (user request).
                // Smart text entries get a kind chip + detail
                // row above a one-line preview; sensitive
                // entries are masked, never previewed.
                let text_rect = egui::Rect::from_min_max(
                    egui::pos2(rect.min.x + 60.0, rect.min.y + 7.0),
                    egui::pos2(
                        rect.max.x - if classified.is_some() { 108.0 } else { 76.0 },
                        rect.min.y + base_h - 5.0,
                    ),
                );
                if let Some(c) = &classified {
                    let mut text_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(text_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    text_ui.spacing_mut().item_spacing.y = 3.0;
                    text_ui.horizontal(|ui| {
                        // Chip doubles as the expand toggle
                        // (sensitive entries have no actions,
                        // so their chip is display-only).
                        let chip = context_ui::kind_chip_ui(ui, c.kind, accent, !sensitive);
                        if chip.clicked() {
                            expand_toggle_id = Some(item.id.clone());
                        }
                        let detail = if sensitive {
                            Some("Hidden for safety".to_string())
                        } else {
                            c.detail.clone()
                        };
                        if let Some(detail) = detail {
                            theme::one_line(
                                ui,
                                egui::RichText::new(crate::arabic::shape(&detail))
                                    .size(theme::TYPE_FAINT)
                                    .color(theme::text_faint()),
                                ui.available_width(),
                            );
                        }
                    });
                    if sensitive {
                        theme::label(
                            &mut text_ui,
                            egui::RichText::new("••••••••")
                                .size(theme::TYPE_BODY)
                                .color(theme::text_dim()),
                        );
                    } else if cfg.context_show_preview {
                        let preview = context_ui::preview_text(c, cfg.context_max_preview_len);
                        theme::one_line(
                            &mut text_ui,
                            egui::RichText::new(crate::arabic::shape(&preview))
                                .size(theme::TYPE_BODY)
                                .color(theme::text()),
                            text_rect.width(),
                        );
                    }
                } else if item.kind != ClipKind::Image {
                    let mut preview = String::new();
                    for line in item
                        .preview
                        .lines()
                        .map(|l| l.trim())
                        .filter(|l| !l.is_empty())
                        .take(2)
                    {
                        if !preview.is_empty() {
                            preview.push('\n');
                        }
                        preview.push_str(line);
                    }
                    let mut text_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(text_rect)
                            .layout(egui::Layout::top_down(egui::Align::Min)),
                    );
                    text_ui.add(
                        egui::Label::new(
                            egui::RichText::new(crate::arabic::shape(&preview))
                                .size(theme::TYPE_BODY)
                                .color(theme::text()),
                        )
                        .truncate()
                        .selectable(false),
                    );
                }

                // Expand chevron (smart text, non-sensitive):
                // reveals contextual actions below the row.
                // Card-body click still copies the entry back,
                // exactly as before.
                if classified.is_some() && !sensitive {
                    let chev_rect = egui::Rect::from_center_size(
                        egui::pos2(rect.max.x - 84.0, main_cy),
                        egui::vec2(28.0, 28.0),
                    );
                    let chev_resp =
                        ui.interact(chev_rect, resp.id.with("expand"), egui::Sense::click());
                    let chev_resp = theme::pointer(chev_resp);
                    let chev_hover = ui
                        .ctx()
                        .animate_bool(resp.id.with("expandh"), chev_resp.hovered());
                    if expanded || chev_hover > 0.01 {
                        ui.painter().circle_filled(
                            chev_rect.center(),
                            13.0,
                            accent.gamma_multiply(0.12 + 0.12 * chev_hover),
                        );
                    }
                    let c = chev_rect.center();
                    let dir = if expanded { -1.0 } else { 1.0 };
                    let stroke = egui::Stroke::new(
                        1.8_f32,
                        theme::text_faint().lerp_to_gamma(accent, chev_hover),
                    );
                    ui.painter().line_segment(
                        [
                            egui::pos2(c.x - 5.0, c.y - 2.5 * dir),
                            egui::pos2(c.x, c.y + 2.5 * dir),
                        ],
                        stroke,
                    );
                    ui.painter().line_segment(
                        [
                            egui::pos2(c.x, c.y + 2.5 * dir),
                            egui::pos2(c.x + 5.0, c.y - 2.5 * dir),
                        ],
                        stroke,
                    );
                    if chev_resp.clicked() {
                        expand_toggle_id = Some(item.id.clone());
                    }
                }

                // Expanded contextual actions / QR view.
                if expanded {
                    if let Some(c) = &classified {
                        let area = egui::Rect::from_min_max(
                            egui::pos2(rect.min.x + 12.0, rect.min.y + base_h - 2.0),
                            egui::pos2(rect.max.x - 12.0, rect.max.y - 6.0),
                        );
                        let mut area_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(area)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        area_ui.spacing_mut().item_spacing.y = 6.0;
                        if qr_open {
                            if let Some((_, payload, matrix)) = &page.qr {
                                area_ui.horizontal(|ui| {
                                    let size = 168.0;
                                    ui.add_space(((ui.available_width() - size) / 2.0).max(0.0));
                                    context_ui::draw_qr(ui, matrix, size);
                                });
                                area_ui.horizontal(|ui| {
                                    if theme::button(
                                        ui,
                                        "Copy payload",
                                        theme::Btn::Secondary,
                                        accent,
                                        0.0,
                                    ) {
                                        qr_copy = Some(payload.clone());
                                    }
                                    if theme::button(ui, "Close QR", theme::Btn::Ghost, accent, 0.0)
                                    {
                                        qr_close = true;
                                    }
                                });
                            }
                        } else {
                            let actions =
                                context_ui::filtered_actions(c, &cfg.context_disabled_actions);
                            if actions.is_empty() {
                                theme::label(
                                    &mut area_ui,
                                    theme::faint("All actions disabled in Settings"),
                                );
                            } else if let Some(action) =
                                context_ui::action_buttons(&mut area_ui, &actions, accent)
                            {
                                action_click = Some((item.id.clone(), action));
                            }
                        }
                        if let Some((mid, text, is_error)) = &page.message {
                            if mid == &item.id {
                                theme::label(
                                    &mut area_ui,
                                    egui::RichText::new(text.clone()).size(12.0).color(
                                        if *is_error {
                                            theme::danger_soft()
                                        } else {
                                            theme::success_soft()
                                        },
                                    ),
                                );
                            }
                        }
                    }
                }

                // Pin + trash on the right, pointer cursor,
                // trash warms red on hover (notification style).
                let pin_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.max.x - 52.0, main_cy),
                    egui::vec2(28.0, 28.0),
                );
                let pin_resp = ui.interact(pin_rect, resp.id.with("pin"), egui::Sense::click());
                let pin_resp = theme::pointer(pin_resp);
                let pin_hover = ui
                    .ctx()
                    .animate_bool(resp.id.with("pinh"), pin_resp.hovered());
                if pinned || pin_hover > 0.01 {
                    ui.painter().circle_filled(
                        pin_rect.center(),
                        13.0,
                        accent.gamma_multiply(0.12 + 0.12 * pin_hover),
                    );
                }
                icons::draw(
                    ui.painter(),
                    pin_rect.center(),
                    icons::PIN,
                    16.5,
                    if pinned {
                        accent
                    } else {
                        theme::text_faint().lerp_to_gamma(accent, pin_hover)
                    },
                );
                if pin_resp.clicked() {
                    pin_idx = Some(item_idx);
                }

                let trash_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.max.x - 20.0, main_cy),
                    egui::vec2(28.0, 28.0),
                );
                let trash_resp =
                    ui.interact(trash_rect, resp.id.with("trash"), egui::Sense::click());
                let trash_resp = theme::pointer(trash_resp);
                let trash_hover = ui
                    .ctx()
                    .animate_bool(resp.id.with("trashh"), trash_resp.hovered());
                icons::draw(
                    ui.painter(),
                    trash_rect.center(),
                    icons::TRASH,
                    16.5,
                    theme::text_faint().lerp_to_gamma(theme::danger_soft(), trash_hover),
                );
                if trash_resp.clicked() {
                    delete_id = Some(item.id.clone());
                } else if pin_resp.clicked()
                    || expand_toggle_id.as_deref() == Some(item.id.as_str())
                    || action_click.as_ref().is_some_and(|(id, _)| id == &item.id)
                    || qr_copy.is_some()
                    || qr_close
                {
                    // A control inside the card handled the
                    // click; do not also copy the entry back.
                } else if resp.clicked() {
                    use_id = Some(item.id.clone());
                }
                ui.add_space(6.0);
            }
        });

    if let Some(idx) = pin_idx {
        if let Some(item) = state.items.get(idx) {
            page.toggle_pin(item);
        }
    }
    if let Some(id) = expand_toggle_id {
        if page.expanded_id.as_deref() == Some(id.as_str()) {
            page.expanded_id = None;
            page.qr = None;
            page.message = None;
        } else {
            page.expanded_id = Some(id);
            page.qr = None;
            page.message = None;
        }
    }
    if qr_close {
        page.qr = None;
    }
    if let Some(payload) = qr_copy {
        ui.ctx().copy_text(payload);
        if let Some(id) = page.expanded_id.clone() {
            page.message = Some((id, "Copied".to_string(), false));
        }
    }
    if let Some((id, action)) = action_click {
        match context_ui::execute(ui.ctx(), &action) {
            Ok(context_ui::ExecResult::Done) => {
                page.message = None;
            }
            Ok(context_ui::ExecResult::Copied) => {
                page.message = Some((id, "Copied".to_string(), false));
            }
            Ok(context_ui::ExecResult::ShowQr(payload)) => {
                match crate::context::qr::qr_matrix(&payload) {
                    Ok(matrix) => {
                        page.qr = Some((id, payload, matrix));
                        page.message = None;
                    }
                    Err(_) => {
                        page.message = Some((id, "Too long for a QR code".to_string(), true));
                    }
                }
            }
            Err(e) => {
                page.message = Some((id, e, true));
            }
        }
    }
    if let Some(id) = delete_id {
        if page.expanded_id.as_deref() == Some(id.as_str()) {
            page.expanded_id = None;
            page.qr = None;
            page.message = None;
        }
        page.classified.remove(&id);
        let _ = cmd.send(ClipCmd::Delete(id));
    } else if let Some(id) = use_id {
        let _ = cmd.send(ClipCmd::Use(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, hash: u64) -> ClipItem {
        ClipItem {
            id: id.into(),
            kind: ClipKind::Text,
            preview: String::new(),
            hash,
            image_png: None,
        }
    }

    #[test]
    fn pin_matching_matches_state_helper() {
        let pins = vec!["abc:2a".to_string(), "old:ff".to_string()];
        for it in [
            item("abc", 0),    // id match
            item("new", 0x2a), // hash match
            item("new", 0xff), // hash match, other pin
            item("new", 0),    // zero hash never matches
            item("ab", 0x2a0), // id prefix is not a match; hash differs
            item("abcd", 1),   // id extension is not a match
            item("x", 0x100),
        ] {
            assert_eq!(
                is_pinned(&it, &pins),
                crate::state::clip_is_pinned(&it, &pins),
                "id={} hash={:x}",
                it.id,
                it.hash
            );
        }
        // Non-canonical hash suffix (leading zero) does not match,
        // same as the format!-based helper.
        assert!(!is_pinned(&item("new", 0x2a), &["old:02a".to_string()]));
    }
}
