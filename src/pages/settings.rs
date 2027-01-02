use crate::config::Config;
use crate::icons;
use crate::pages::Page;
use crate::quick_controls::{self, ControlState};
use crate::state::ClipCmd;
use crate::theme;
use eframe::egui;
use std::sync::mpsc::Sender;

pub fn ui(
    ui: &mut egui::Ui,
    cfg: &mut Config,
    clip_cmd: &Sender<ClipCmd>,
    accent: egui::Color32,
) -> bool {
    let mut changed = false;
    egui::ScrollArea::vertical()
        .max_height(ui.available_height())
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 8.0);

            // Quick Controls (volume + brightness) sit at
            // the very top: the two system sliders people
            // reach for most, without leaving the notch.
            quick_controls_section(ui, accent);
            ui.add_space(theme::SPACE_MD);

            theme::label(ui, theme::section("Pages"));
            ui.add_space(3.0);
            theme::label(
                ui,
                theme::faint("Drag the grip to reorder. Settings stays last."),
            );
            ui.add_space(7.0);
            theme::card_frame().show(ui, |ui| {
                if pages_rows(ui, cfg, accent) {
                    changed = true;
                }
            });
            ui.add_space(theme::SPACE_MD);

            // Clipboard retention (audit H1): captured history
            // expires after this; pinned items are kept, and
            // password-manager opt-out copies are never
            // recorded at any setting.
            theme::label(ui, theme::section("Clipboard"));
            ui.add_space(7.0);
            theme::card_frame().show(ui, |ui| {
                choice_row_u32(
                    ui,
                    "Keep history",
                    &[(1, "24h"), (7, "7d"), (30, "30d"), (0, "Forever")],
                    &mut cfg.clipboard_retention_days,
                    accent,
                    &mut changed,
                );
                ui.add_space(3.0);
                theme::label(
                    ui,
                    theme::faint(
                        "Pinned items are kept. Copies marked private by password managers are never recorded.",
                    ),
                );
            });
            ui.add_space(theme::SPACE_MD);

            // Context Engine (Phase C): selection watching,
            // contextual card, smart clipboard. Everything
            // is local; turning sources off (or pausing)
            // stops the worker entirely — no hooks, no
            // polling. See docs/CONTEXT-ENGINE.md.
            theme::label(ui, theme::section("Context & Clipboard"));
            ui.add_space(7.0);
            theme::card_frame().show(ui, |ui| {
                icon_row(ui, icons::SEARCH, accent, "Smart selection", |ui| {
                    if theme::toggle(ui, &mut cfg.smart_selection_enabled, accent) {
                        changed = true;
                    }
                });
                theme::label(
                    ui,
                    theme::faint(
                        "Watch text selections in other apps and offer actions. Password fields and excluded apps are never read.",
                    ),
                );
                ui.add_space(7.0);
                icon_row(ui, icons::GRID, accent, "Contextual notch card", |ui| {
                    if theme::toggle(ui, &mut cfg.contextual_notch_enabled, accent) {
                        changed = true;
                    }
                });
                ui.add_space(7.0);
                icon_row(ui, icons::CLIPBOARD, accent, "Smart clipboard", |ui| {
                    if theme::toggle(ui, &mut cfg.smart_clipboard_enabled, accent) {
                        changed = true;
                    }
                });
                theme::label(
                    ui,
                    theme::faint(
                        "Kind chips and actions on the Clipboard page. Sensitive-looking entries stay masked.",
                    ),
                );
                ui.add_space(7.0);
                ui.separator();
                ui.add_space(7.0);
                icon_row(ui, icons::NOTE, accent, "Show text preview", |ui| {
                    if theme::toggle(ui, &mut cfg.context_show_preview, accent) {
                        changed = true;
                    }
                });
                ui.add_space(7.0);
                if slider_row_int(
                    ui,
                    accent,
                    "Selection delay",
                    &mut cfg.selection_debounce_ms,
                    100,
                    1000,
                    10,
                    " ms",
                ) {
                    changed = true;
                }
                ui.add_space(7.0);
                let mut min_len = cfg.context_min_selection_len as u64;
                if slider_row_int(
                    ui,
                    accent,
                    "Minimum selection",
                    &mut min_len,
                    2,
                    20,
                    1,
                    " chars",
                ) {
                    cfg.context_min_selection_len = min_len as usize;
                    changed = true;
                }
                ui.add_space(7.0);
                let mut max_preview = cfg.context_max_preview_len as u64;
                if slider_row_int(
                    ui,
                    accent,
                    "Preview length",
                    &mut max_preview,
                    20,
                    160,
                    5,
                    " chars",
                ) {
                    cfg.context_max_preview_len = max_preview as usize;
                    changed = true;
                }
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);
                theme::label(ui, theme::body("Excluded apps"));
                ui.add_space(4.0);
                if list_field(
                    ui,
                    &mut cfg.context_excluded_apps,
                    "excluded-apps",
                    "keepass.exe, 1password.exe",
                    accent,
                ) {
                    changed = true;
                }
                ui.add_space(3.0);
                theme::label(
                    ui,
                    theme::faint("Comma-separated process names. Selections in these apps are never read."),
                );
                ui.add_space(10.0);
                theme::label(ui, theme::body("Disabled actions"));
                ui.add_space(4.0);
                if list_field(
                    ui,
                    &mut cfg.context_disabled_actions,
                    "disabled-actions",
                    "search, qr",
                    accent,
                ) {
                    changed = true;
                }
                ui.add_space(3.0);
                theme::label(
                    ui,
                    theme::faint(
                        "Comma-separated action ids: open, compose, call, sms, copy, qr, search, reveal.",
                    ),
                );
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);
                icon_row(ui, icons::SNOOZE, accent, "Pause context monitoring", |ui| {
                    if theme::toggle(ui, &mut cfg.pause_context_monitoring, accent) {
                        changed = true;
                    }
                });
                theme::label(
                    ui,
                    theme::faint(
                        "Stops selection and clipboard-change watching until unpaused. Clipboard history capture is separate.",
                    ),
                );
                ui.add_space(10.0);
                if theme::button(
                    ui,
                    "Clear clipboard history",
                    theme::Btn::Destructive,
                    accent,
                    0.0,
                ) {
                    let _ = clip_cmd.send(ClipCmd::ClearAll);
                }
            });
            ui.add_space(theme::SPACE_MD);

            // Camera save folder (1 Jan 2027): picker +
            // current path; empty config = Pictures\\Brim.
            theme::label(ui, theme::section("Camera"));
            ui.add_space(7.0);
            theme::card_frame().show(ui, |ui| {
                theme::label(ui, theme::body("Save photos & videos to"));
                ui.add_space(4.0);
                let shown = crate::pages::camera::effective_folder(cfg);
                theme::label(ui, theme::faint(&shown));
                ui.add_space(7.0);
                ui.horizontal(|ui| {
                    if theme::button(ui, "Choose folder…", theme::Btn::Primary, accent, 0.0) {
                        if let Some(path) = crate::win::pick_folder() {
                            cfg.camera_folder = path;
                            changed = true;
                        }
                    }
                    if !cfg.camera_folder.is_empty()
                        && theme::button(ui, "Use default", theme::Btn::Secondary, accent, 0.0)
                    {
                        cfg.camera_folder = String::new();
                        changed = true;
                    }
                });
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);
                icon_row(ui, icons::CAMERA, accent, "Mirror preview", |ui| {
                    if theme::toggle(ui, &mut cfg.camera_mirror, accent) {
                        changed = true;
                    }
                });
                ui.add_space(7.0);
                icon_row(ui, icons::GRID, accent, "Grid overlay", |ui| {
                    if theme::toggle(ui, &mut cfg.camera_grid, accent) {
                        changed = true;
                    }
                });
                ui.add_space(7.0);
                ui.separator();
                ui.add_space(7.0);
                choice_row(
                    ui,
                    "Photo format",
                    &[(false, "JPG"), (true, "PNG")],
                    &mut cfg.camera_photo_png,
                    accent,
                    &mut changed,
                );
                ui.add_space(7.0);
                choice_row_u32(
                    ui,
                    "Video quality",
                    &[(0, "Auto"), (1, "1080p"), (2, "720p"), (3, "480p")],
                    &mut cfg.camera_video_quality,
                    accent,
                    &mut changed,
                );
                ui.add_space(7.0);
                choice_row_u32(
                    ui,
                    "Photo countdown",
                    &[(0, "Off"), (3, "3s"), (5, "5s")],
                    &mut cfg.camera_countdown,
                    accent,
                    &mut changed,
                );
            });
            ui.add_space(theme::SPACE_MD);

            // Notes customization (1 Jan 2027).
            theme::label(ui, theme::section("Notes options"));
            ui.add_space(7.0);
            theme::card_frame().show(ui, |ui| {
                theme::label(ui, theme::body("Card color"));
                ui.add_space(7.0);
                ui.horizontal_wrapped(|ui| {
                    let style_selected = !cfg.notes_color_explicit;
                    if theme::chip(ui, "Accent", style_selected, accent) && cfg.notes_color_explicit
                    {
                        cfg.notes_color_explicit = false;
                        changed = true;
                    }
                    for (name, rgb) in theme::ACCENTS {
                        let selected =
                            cfg.notes_color_explicit && cfg.notes_color == [rgb.0, rgb.1, rgb.2];
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
                        let resp = theme::pointer(resp).on_hover_text(*name);
                        let col = egui::Color32::from_rgb(rgb.0, rgb.1, rgb.2);
                        ui.painter().circle_filled(rect.center(), 12.0, col);
                        if selected {
                            ui.painter().circle_stroke(
                                rect.center(),
                                14.5,
                                egui::Stroke::new(2.0_f32, theme::text()),
                            );
                        }
                        if resp.clicked() && !selected {
                            cfg.notes_color = [rgb.0, rgb.1, rgb.2];
                            cfg.notes_color_explicit = true;
                            changed = true;
                        }
                    }
                });
                ui.add_space(7.0);
                if slider_row(
                    ui,
                    accent,
                    "Font size",
                    &mut cfg.notes_font_size,
                    11.0..=17.0,
                    " px",
                ) {
                    changed = true;
                }
                ui.add_space(7.0);
                choice_row_u32(
                    ui,
                    "Sort notes",
                    &[(0, "Pinned"), (1, "Newest"), (2, "Oldest")],
                    &mut cfg.notes_sort,
                    accent,
                    &mut changed,
                );
                ui.add_space(7.0);
                icon_row(ui, icons::BELL, accent, "Reminder sound", |ui| {
                    if theme::toggle(ui, &mut cfg.notes_reminder_sound, accent) {
                        changed = true;
                    }
                });
                ui.add_space(7.0);
                choice_row_i64(
                    ui,
                    "Default reminder",
                    &[
                        (0, "Off"),
                        (15, "15m"),
                        (60, "1h"),
                        (180, "3h"),
                        (1440, "Tomorrow"),
                    ],
                    &mut cfg.notes_default_reminder_mins,
                    accent,
                    &mut changed,
                );
            });
            ui.add_space(theme::SPACE_MD);

            theme::label(ui, theme::section("Appearance"));
            ui.add_space(7.0);
            theme::card_frame().show(ui, |ui| {
                theme::label(ui, theme::body("Style"));
                ui.add_space(7.0);
                ui.horizontal_wrapped(|ui| {
                    for (value, label, pal) in theme::STYLES {
                        let selected = cfg.style == *value;
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(112.0, 32.0), egui::Sense::click());
                        let resp = theme::pointer(resp);
                        let (hover, press) = theme::interaction(ui, &resp);
                        let bg = egui::Color32::from_rgba_unmultiplied(
                            pal.bg.0, pal.bg.1, pal.bg.2, 255,
                        );
                        let draw_rect = rect.shrink(press * 0.5);
                        ui.painter().rect_filled(draw_rect, 15.0, bg);
                        ui.painter().rect_stroke(
                            draw_rect,
                            15.0,
                            egui::Stroke::new(
                                if selected { 2.0_f32 } else { 1.0_f32 },
                                if selected {
                                    accent
                                } else {
                                    theme::border().lerp_to_gamma(theme::highlight(), hover)
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        theme::focus_ring(ui.painter(), rect, 15.0, &resp, accent);
                        let dot = egui::Color32::from_rgb(pal.accent.0, pal.accent.1, pal.accent.2);
                        ui.painter().circle_filled(
                            egui::pos2(rect.min.x + 15.0, rect.center().y),
                            6.0,
                            dot,
                        );
                        let fg = egui::Color32::from_rgba_unmultiplied(
                            pal.text.0, pal.text.1, pal.text.2, 255,
                        );
                        ui.painter().text(
                            egui::pos2(rect.min.x + 27.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            *label,
                            egui::FontId::proportional(theme::TYPE_CAPTION),
                            fg,
                        );
                        if resp.clicked() && !selected {
                            cfg.style = value.to_string();
                            theme::set_style(value);
                            changed = true;
                        }
                    }
                });
                ui.add_space(3.0);
                theme::label(ui, theme::faint("Tinted follows the album art."));
                ui.add_space(10.0);
                icon_row(
                    ui,
                    icons::GLOBE,
                    accent,
                    "Follow RustyFiles appearance",
                    |ui| {
                        if theme::toggle(ui, &mut cfg.follow_rustyfiles_look, accent) {
                            changed = true;
                        }
                    },
                );
                ui.add_space(10.0);
                // v19 accent picker (back by request): swatches
                // override the style accent on every style.
                theme::label(ui, theme::body("Accent color"));
                ui.add_space(7.0);
                ui.horizontal_wrapped(|ui| {
                    // "Style" = follow the selected style's accent.
                    let style_selected = !cfg.accent_explicit;
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(58.0, 30.0), egui::Sense::click());
                    let resp = theme::pointer(resp).on_hover_text("Use the style's accent");
                    let (hover, press) = theme::interaction(ui, &resp);
                    theme::surface(
                        ui.painter(),
                        rect,
                        15.0,
                        theme::card_hover().gamma_multiply(0.55 + hover * 0.45),
                        hover,
                        press,
                    );
                    if style_selected {
                        ui.painter().rect_stroke(
                            rect.shrink(press * 0.5),
                            15.0,
                            egui::Stroke::new(2.0_f32, accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    theme::focus_ring(ui.painter(), rect, 15.0, &resp, accent);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Style",
                        egui::FontId::proportional(theme::TYPE_CAPTION),
                        theme::text(),
                    );
                    if resp.clicked() && cfg.accent_explicit {
                        cfg.accent_explicit = false;
                        changed = true;
                    }
                    for (name, rgb) in theme::ACCENTS {
                        let selected = cfg.accent_explicit && cfg.accent == [rgb.0, rgb.1, rgb.2];
                        let (rect, resp) =
                            ui.allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::click());
                        let resp = theme::pointer(resp).on_hover_text(*name);
                        let (hover, press) = theme::interaction(ui, &resp);
                        let col = egui::Color32::from_rgb(rgb.0, rgb.1, rgb.2);
                        ui.painter().circle_filled(
                            rect.center(),
                            12.0 + hover * 0.8 - press * 0.8,
                            col,
                        );
                        ui.painter().circle_stroke(
                            rect.center(),
                            12.0 + hover * 0.8 - press * 0.8,
                            egui::Stroke::new(theme::BORDER_W_THIN, theme::border()),
                        );
                        if selected {
                            ui.painter().circle_stroke(
                                rect.center(),
                                14.5,
                                egui::Stroke::new(2.0_f32, theme::text()),
                            );
                        } else if hover > 0.01 {
                            ui.painter().circle_stroke(
                                rect.center(),
                                14.5,
                                egui::Stroke::new(
                                    1.0_f32,
                                    theme::highlight().gamma_multiply(hover),
                                ),
                            );
                        }
                        if resp.has_focus() {
                            ui.painter().circle_stroke(
                                rect.center(),
                                14.5,
                                egui::Stroke::new(1.5_f32, accent),
                            );
                        }
                        if resp.clicked() && !selected {
                            cfg.accent = [rgb.0, rgb.1, rgb.2];
                            cfg.accent_explicit = true;
                            changed = true;
                        }
                    }
                });
                ui.add_space(10.0);
                // v19 idle/sleep GIF upload.
                theme::label(ui, theme::body("Idle GIF"));
                ui.add_space(3.0);
                theme::label(
                    ui,
                    theme::faint(if cfg.idle_gif_name.is_empty() {
                        "When idle, the default mascot shows. Upload a GIF and it plays instead."
                    } else {
                        "Your GIF plays in the pill when idle."
                    }),
                );
                ui.add_space(7.0);
                ui.horizontal(|ui| {
                    if pill_button(
                        ui,
                        if cfg.idle_gif_name.is_empty() {
                            "Upload GIF…"
                        } else {
                            "Change GIF…"
                        },
                        accent,
                    ) {
                        if let Some(path) = crate::win::pick_gif() {
                            match crate::idle_gif::store_idle_gif(std::path::Path::new(&path)) {
                                Ok(name) => {
                                    cfg.idle_gif_name = name;
                                    cfg.idle_gif_version += 1;
                                    changed = true;
                                }
                                Err(e) => {
                                    ui.memory_mut(|m| {
                                        m.data.insert_temp(egui::Id::new("brim-gif-error"), e)
                                    });
                                }
                            }
                        }
                    }
                    if !cfg.idle_gif_name.is_empty() {
                        ui.add_space(theme::SPACE_SM);
                        if pill_button(ui, "Remove", accent) {
                            crate::idle_gif::remove_idle_gif(&cfg.idle_gif_name);
                            cfg.idle_gif_name.clear();
                            cfg.idle_gif_version += 1;
                            changed = true;
                        }
                    }
                });
                if let Some(err) =
                    ui.memory(|m| m.data.get_temp::<String>(egui::Id::new("brim-gif-error")))
                {
                    ui.add_space(5.0);
                    theme::label(
                        ui,
                        egui::RichText::new(err)
                            .size(theme::TYPE_CAPTION)
                            .color(theme::danger_soft()),
                    );
                }
                ui.add_space(7.0);
                if slider_row(
                    ui,
                    accent,
                    "Width",
                    &mut cfg.expanded_width,
                    360.0..=560.0,
                    " px",
                ) {
                    changed = true;
                }
                ui.add_space(7.0);
                if slider_row(
                    ui,
                    accent,
                    "Height",
                    &mut cfg.expanded_height,
                    200.0..=400.0,
                    " px",
                ) {
                    changed = true;
                }
            });
            ui.add_space(theme::SPACE_MD);

            theme::label(ui, theme::section("Clock"));
            ui.add_space(7.0);
            theme::card_frame().show(ui, |ui| {
                ui.horizontal(|ui| {
                    icons::ui_icon(ui, icons::CLOCK, theme::ICON_MD, accent);
                    ui.add_space(theme::SPACE_XS);
                    theme::label(ui, theme::body("Time format"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for (value, label) in
                            [("24h", "24h"), ("12h", "12h"), ("windows", "Windows")]
                        {
                            let selected = cfg.clock_format == value;
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(if value == "windows" { 72.0 } else { 44.0 }, 26.0),
                                egui::Sense::click(),
                            );
                            let resp = theme::pointer(resp);
                            let (hover, press) = theme::interaction(ui, &resp);
                            theme::surface(
                                ui.painter(),
                                rect,
                                13.0,
                                if selected {
                                    accent.gamma_multiply(0.24 + hover * 0.07)
                                } else {
                                    theme::card_hover().gamma_multiply(0.45 + hover * 0.55)
                                },
                                hover,
                                press,
                            );
                            if selected {
                                ui.painter().rect_stroke(
                                    rect.shrink(press * 0.5),
                                    13.0,
                                    egui::Stroke::new(theme::BORDER_W, accent.gamma_multiply(0.55)),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            theme::focus_ring(ui.painter(), rect, 13.0, &resp, accent);
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                label,
                                egui::FontId::proportional(theme::TYPE_DIM),
                                if selected {
                                    accent
                                } else {
                                    theme::text_dim().lerp_to_gamma(theme::text(), hover)
                                },
                            );
                            if resp.clicked() && !selected {
                                cfg.clock_format = value.to_string();
                                changed = true;
                            }
                            ui.add_space(theme::SPACE_XS);
                        }
                    });
                });
            });
            ui.add_space(theme::SPACE_MD);

            theme::label(ui, theme::section("Behavior"));
            ui.add_space(7.0);
            theme::card_frame().show(ui, |ui| {
                icon_row(ui, icons::SNOOZE, accent, "Auto-hide when idle", |ui| {
                    if theme::toggle(ui, &mut cfg.auto_hide, accent) {
                        cfg.auto_hide_explicit = true;
                        changed = true;
                    }
                });
                if cfg.auto_hide {
                    ui.add_space(7.0);
                    if slider_row(
                        ui,
                        accent,
                        "Hide after",
                        &mut cfg.auto_hide_delay_secs,
                        2.0..=30.0,
                        " s",
                    ) {
                        changed = true;
                    }
                }
                ui.add_space(7.0);
                ui.separator();
                ui.add_space(7.0);
                if slider_row(
                    ui,
                    accent,
                    "Notification peek",
                    &mut cfg.notification_peek_secs,
                    0.5..=5.0,
                    " s",
                ) {
                    changed = true;
                }
                ui.add_space(7.0);
                icon_row(
                    ui,
                    icons::LIGHTNING,
                    accent,
                    "Battery / charging peek",
                    |ui| {
                        if theme::toggle(ui, &mut cfg.battery_peek, accent) {
                            changed = true;
                        }
                    },
                );
                ui.add_space(7.0);
                ui.separator();
                ui.add_space(7.0);
                icon_row(
                    ui,
                    icons::BELL,
                    accent,
                    "Hide message text in pop-ups",
                    |ui| {
                        if theme::toggle(ui, &mut cfg.private_notifications, accent) {
                            changed = true;
                        }
                    },
                );
                ui.add_space(7.0);
                icon_row(ui, icons::MIC, accent, "Mic-in-use indicator", |ui| {
                    if theme::toggle(ui, &mut cfg.mic_indicator, accent) {
                        changed = true;
                    }
                });
                ui.add_space(7.0);
                ui.separator();
                ui.add_space(7.0);
                icon_row(ui, icons::SETTINGS, accent, "Start with Windows", |ui| {
                    if theme::toggle(ui, &mut cfg.start_with_windows, accent) {
                        changed = true;
                        crate::win::set_start_with_windows(cfg.start_with_windows);
                    }
                });
            });
            ui.add_space(10.0);
            theme::label(
                ui,
                theme::faint(&format!(
                    "Brim {} · Settings: {}",
                    env!("CARGO_PKG_VERSION"),
                    crate::config::config_path().display()
                )),
            );
            ui.add_space(theme::SPACE_XS);
        });
    if changed {
        cfg.clamp();
    }
    changed
}

/// Top-of-Settings volume + brightness sliders.
///
/// Reads happen once when Settings opens (detected by a
/// gap since this section last rendered — it only renders
/// while Settings is the open page) and once after a
/// change settles. No polling while the page sits open;
/// the cached values render instantly on reopen.
fn quick_controls_section(ui: &mut egui::Ui, accent: egui::Color32) {
    let ctx = ui.ctx().clone();
    let now = ui.input(|i| i.time);
    let seen_id = egui::Id::new("brim-quick-controls-last-seen");
    let last_seen: Option<f64> = ctx.data_mut(|d| d.get_temp(seen_id));
    if last_seen.is_none_or(|last| now - last > 0.75) {
        quick_controls::refresh(&ctx);
    }
    ctx.data_mut(|d| d.insert_temp(seen_id, now));

    let state = quick_controls::snapshot(&ctx);

    theme::label(ui, theme::section("Quick controls"));
    ui.add_space(7.0);
    theme::card_frame().show(ui, |ui| {
        let volume_icon = match state.volume {
            ControlState::Ready { muted: true, .. } => icons::MUTE,
            _ => icons::VOLUME,
        };
        let out = quick_slider_row(
            ui,
            accent,
            volume_icon,
            "Volume",
            state.volume,
            "No output device found.",
        );
        apply_quick_out(ui, out, true);
        ui.add_space(2.0);
        let out = quick_slider_row(
            ui,
            accent,
            icons::BRIGHTNESS,
            "Brightness",
            state.brightness,
            "Brightness isn't available on this display.",
        );
        apply_quick_out(ui, out, false);
    });
}

/// What one slider row wants done this frame.
struct QuickSliderOut {
    set_to: Option<f32>,
    /// Drag/click ended: read the actual value back now.
    confirm_now: bool,
    /// Scroll/key step: read back once the burst settles.
    confirm_after_settle: bool,
}

fn apply_quick_out(ui: &mut egui::Ui, out: QuickSliderOut, is_volume: bool) {
    let ctx = ui.ctx().clone();
    if let Some(percent) = out.set_to {
        if is_volume {
            quick_controls::set_volume(&ctx, percent);
        } else {
            quick_controls::set_brightness(&ctx, percent);
        }
    }
    let settle_id = egui::Id::new(("brim-quick-settle", is_volume));
    if out.confirm_now {
        ctx.data_mut(|d| d.insert_temp(settle_id, None::<f64>));
        if is_volume {
            quick_controls::confirm_volume(&ctx);
        } else {
            quick_controls::confirm_brightness(&ctx);
        }
    } else if out.confirm_after_settle {
        // (Re)arm the settle timer; a continuous scroll
        // burst keeps pushing the single read-back out.
        let now = ui.input(|i| i.time);
        ctx.data_mut(|d| d.insert_temp(settle_id, Some(now)));
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    } else {
        let armed: Option<f64> = ctx.data_mut(|d| d.get_temp(settle_id)).flatten();
        if let Some(since) = armed {
            if ui.input(|i| i.time) - since >= 0.45 {
                ctx.data_mut(|d| d.insert_temp(settle_id, None::<f64>));
                if is_volume {
                    quick_controls::confirm_volume(&ctx);
                } else {
                    quick_controls::confirm_brightness(&ctx);
                }
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
            }
        }
    }
}

/// One shadcn-style slider row: icon beside a clean bar
/// (muted track, accent fill, white thumb) with the
/// percent at the end. Drag or click on the bar, scroll
/// while hovering it (the Settings page itself does not
/// scroll then), or focus it and use arrow keys.
/// Unsupported hardware renders the same row disabled
/// with an explanatory note underneath.
fn quick_slider_row(
    ui: &mut egui::Ui,
    accent: egui::Color32,
    icon: icons::Icon,
    name: &str,
    state: ControlState,
    unsupported_note: &str,
) -> QuickSliderOut {
    let mut out = QuickSliderOut {
        set_to: None,
        confirm_now: false,
        confirm_after_settle: false,
    };
    let enabled = state.is_ready();
    let percent = state.percent().unwrap_or(0.0);

    let row_w = ui.available_width();
    let (row_rect, _) = ui.allocate_exact_size(egui::vec2(row_w, 36.0), egui::Sense::hover());
    let track = egui::Rect::from_min_max(
        egui::pos2(row_rect.min.x + 30.0, row_rect.center().y - 3.0),
        egui::pos2(row_rect.max.x - 48.0, row_rect.center().y + 3.0),
    );
    // Generous hit area: the whole row height, so the bar
    // is easy to grab and to hover-scroll.
    let hit = egui::Rect::from_min_max(
        egui::pos2(track.min.x - 6.0, row_rect.min.y),
        egui::pos2(track.max.x + 6.0, row_rect.max.y),
    );
    let resp = ui.interact(
        hit,
        ui.id().with(("quick-slider", name)),
        if enabled {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::hover()
        },
    );
    let resp = if enabled { theme::pointer(resp) } else { resp };
    let (hover, _press) = theme::interaction(ui, &resp);
    let active = enabled && (resp.hovered() || resp.dragged() || resp.has_focus());

    if enabled {
        // Scroll over the bar adjusts it instead of
        // scrolling Settings: claim the delta before the
        // surrounding ScrollArea (which reads it after its
        // content) can use it. Raw delta = one step per
        // wheel notch, proportional for trackpads; zeroing
        // the smooth delta each hovered frame also stops
        // the smoothed remainder from scrolling the page.
        if resp.hovered() {
            let raw_y = ui.input(|i| i.raw_scroll_delta.y);
            if raw_y != 0.0 {
                ui.ctx().input_mut(|i| {
                    i.smooth_scroll_delta = egui::Vec2::ZERO;
                });
                let next = quick_controls::apply_scroll(percent, raw_y);
                if (next - percent).abs() >= 0.01 {
                    out.set_to = Some(next);
                    out.confirm_after_settle = true;
                }
            } else if ui.input(|i| i.smooth_scroll_delta.y) != 0.0 {
                ui.ctx().input_mut(|i| {
                    i.smooth_scroll_delta = egui::Vec2::ZERO;
                });
            }
        }
        // Drag / click-to-position.
        if resp.dragged() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let next = quick_controls::percent_from_track_x(pos.x, track.min.x, track.width());
                if (next - percent).abs() >= 0.05 {
                    out.set_to = Some(next);
                }
            }
        }
        if resp.drag_stopped() || resp.clicked() {
            out.confirm_now = true;
        }
        // Keyboard: arrows step like the wheel, Home/End
        // jump to the ends.
        if resp.has_focus() {
            let step = ui.input(|i| {
                if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp) {
                    Some(quick_controls::SCROLL_PERCENT_PER_NOTCH)
                } else if i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown)
                {
                    Some(-quick_controls::SCROLL_PERCENT_PER_NOTCH)
                } else if i.key_pressed(egui::Key::Home) {
                    Some(-100.0)
                } else if i.key_pressed(egui::Key::End) {
                    Some(100.0)
                } else {
                    None
                }
            });
            if let Some(step) = step {
                let next = quick_controls::clamp_percent(percent + step);
                if (next - percent).abs() >= 0.01 {
                    out.set_to = Some(next);
                    out.confirm_after_settle = true;
                }
            }
        }
    }

    // Icon beside the bar.
    let icon_color = if enabled {
        accent
    } else {
        theme::text_faint().gamma_multiply(0.7)
    };
    icons::draw(
        ui.painter(),
        egui::pos2(row_rect.min.x + 10.0, row_rect.center().y),
        icon,
        theme::ICON_LG,
        icon_color,
    );

    // Track + accent fill.
    let shown = out.set_to.unwrap_or(percent);
    let thumb_x = track.min.x + shown / 100.0 * track.width();
    let track_fill = theme::card_hover().gamma_multiply(1.6);
    ui.painter().rect_filled(track, 3.0, track_fill);
    if shown > 0.0 {
        let fill = egui::Rect::from_min_max(track.min, egui::pos2(thumb_x, track.max.y));
        ui.painter().rect_filled(
            fill,
            3.0,
            if enabled {
                accent
            } else {
                theme::text_faint().gamma_multiply(0.45)
            },
        );
    }

    // Thumb: white, accent rim, soft shadow; grows a
    // touch and gains a halo on hover/drag/focus.
    let thumb_center = egui::pos2(thumb_x, row_rect.center().y);
    if active {
        ui.painter().circle_filled(
            thumb_center,
            13.0,
            accent.gamma_multiply(0.16 + hover * 0.08),
        );
    }
    let thumb_r = if resp.dragged() { 9.0 } else { 8.0 };
    ui.painter().circle_filled(
        thumb_center + egui::vec2(0.0, 1.0),
        thumb_r,
        egui::Color32::from_black_alpha(48),
    );
    ui.painter().circle_filled(
        thumb_center,
        thumb_r,
        if enabled {
            egui::Color32::WHITE
        } else {
            theme::text_faint().gamma_multiply(0.55)
        },
    );
    ui.painter().circle_stroke(
        thumb_center,
        thumb_r,
        egui::Stroke::new(1.5_f32, if enabled { accent } else { theme::border() }),
    );
    theme::focus_ring(ui.painter(), hit, 10.0, &resp, accent);

    // Percent at the end of the bar.
    let value_text = match state {
        ControlState::Loading => "…".to_string(),
        ControlState::Unsupported => "—".to_string(),
        ControlState::Ready { .. } => format!("{}%", shown.round() as i64),
    };
    ui.painter().text(
        egui::pos2(row_rect.max.x, row_rect.center().y),
        egui::Align2::RIGHT_CENTER,
        value_text,
        egui::FontId::proportional(theme::TYPE_DIM),
        if enabled {
            theme::text_dim()
        } else {
            theme::text_faint()
        },
    );

    let accessible = name.to_owned();
    resp.widget_info(|| egui::WidgetInfo::slider(enabled, shown as f64, accessible.clone()));

    if state == ControlState::Unsupported {
        theme::label(ui, theme::faint(unsupported_note));
        ui.add_space(2.0);
    }
    out
}

/// Settings label for a page (nav labels differ for two).
fn page_settings_label(page: Page) -> &'static str {
    match page {
        Page::Shortcuts => "Shortcuts",
        other => other.label(),
    }
}

fn page_show_flag(cfg: &mut Config, page: Page) -> &mut bool {
    match page {
        Page::Music => &mut cfg.show_music,
        Page::Notifications => &mut cfg.show_notifications,
        Page::Devices => &mut cfg.show_devices,
        Page::Pen => &mut cfg.show_pen,
        Page::Timer => &mut cfg.show_timer,
        Page::Shortcuts => &mut cfg.show_shortcuts,
        Page::Shelf => &mut cfg.show_shelf,
        Page::Clipboard => &mut cfg.show_clipboard,
        Page::Notes => &mut cfg.show_notes,
        Page::Camera => &mut cfg.show_camera,
        Page::Capsule => &mut cfg.show_capsule,
        // Settings is never in the reorderable list.
        Page::Settings => &mut cfg.show_music,
    }
}

/// Pages list with drag-and-drop reordering (1 Jan 2027).
/// Drag starts only from the grip handle, so the show/hide
/// toggle on the same row still just toggles. Disabled
/// pages stay listed and reorderable. The handle is also
/// keyboard-focusable: ArrowUp/ArrowDown move the row.
/// Returns true when order or a toggle changed (persisted
/// by the caller through the normal cfg_changed path).
fn pages_rows(ui: &mut egui::Ui, cfg: &mut Config, accent: egui::Color32) -> bool {
    let mut changed = false;
    let order = Page::normalized_order(&cfg.page_order);
    let drag_id = egui::Id::new("brim-page-dragging");
    let rects_id = egui::Id::new("brim-page-row-rects");
    let mut dragging: Option<String> =
        ui.memory(|m| m.data.get_temp::<Option<String>>(drag_id).flatten());
    // Row rects from the previous frame decide the drop
    // target while dragging (live reorder).
    let prev_rects: Vec<(String, egui::Rect)> = ui
        .memory(|m| m.data.get_temp::<Vec<(String, egui::Rect)>>(rects_id))
        .unwrap_or_default();
    let pointer_y = ui.input(|i| i.pointer.interact_pos().map(|pos| pos.y));
    let mut current_rects: Vec<(String, egui::Rect)> = Vec::with_capacity(order.len());
    let row_w = ui.available_width();
    let last = order.len() - 1;
    for (i, page) in order.into_iter().enumerate() {
        let id = page.id().to_string();
        let is_dragging = dragging.as_deref() == Some(id.as_str());
        let (row_rect, _) = ui.allocate_exact_size(egui::vec2(row_w, 30.0), egui::Sense::hover());
        current_rects.push((id.clone(), row_rect));
        if is_dragging {
            ui.painter()
                .rect_filled(row_rect, 10.0, accent.gamma_multiply(0.18));
            ui.painter().rect_stroke(
                row_rect,
                10.0,
                egui::Stroke::new(1.0_f32, accent.gamma_multiply(0.65)),
                egui::StrokeKind::Inside,
            );
        }
        let mut row_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(row_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        row_ui.spacing_mut().item_spacing.x = theme::SPACE_XS;
        // Grip handle: the only drag source on the row.
        let (grip_rect, grip) =
            row_ui.allocate_exact_size(egui::vec2(24.0, 30.0), egui::Sense::click_and_drag());
        let grip = grip.on_hover_cursor(if is_dragging {
            egui::CursorIcon::Grabbing
        } else {
            egui::CursorIcon::Grab
        });
        let grip_color = if is_dragging || grip.hovered() || grip.has_focus() {
            accent
        } else {
            theme::text_faint()
        };
        for dx in [-3.5_f32, 3.5] {
            for dy in [-7.0_f32, 0.0, 7.0] {
                row_ui.painter().circle_filled(
                    grip_rect.center() + egui::vec2(dx, dy),
                    1.7,
                    grip_color,
                );
            }
        }
        theme::focus_ring(row_ui.painter(), grip_rect, 8.0, &grip, accent);
        let grip_name = format!("Reorder {}", page_settings_label(page));
        grip.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, grip_name.clone())
        });
        if grip.drag_started() {
            dragging = Some(id.clone());
        }
        if grip.drag_stopped() && is_dragging {
            dragging = None;
        }
        // Keyboard reorder while the handle is focused.
        if grip.has_focus() {
            let (up, down) = row_ui.input(|input| {
                (
                    input.key_pressed(egui::Key::ArrowUp),
                    input.key_pressed(egui::Key::ArrowDown),
                )
            });
            if up && i > 0 {
                let mut ids: Vec<String> = Page::normalized_order(&cfg.page_order)
                    .iter()
                    .map(|p| p.id().to_string())
                    .collect();
                if crate::pages::move_in_order(&mut ids, &id, i - 1) {
                    cfg.page_order = ids;
                    changed = true;
                }
            }
            if down && i < last {
                let mut ids: Vec<String> = Page::normalized_order(&cfg.page_order)
                    .iter()
                    .map(|p| p.id().to_string())
                    .collect();
                if crate::pages::move_in_order(&mut ids, &id, i + 1) {
                    cfg.page_order = ids;
                    changed = true;
                }
            }
        }
        // Live reorder: pointer y over previous-frame rows.
        if is_dragging && grip.dragged() {
            if let Some(y) = pointer_y {
                if !prev_rects.is_empty() {
                    let target = prev_rects
                        .iter()
                        .filter(|(_, rect)| y > rect.center().y)
                        .count()
                        .min(last);
                    let mut ids: Vec<String> = Page::normalized_order(&cfg.page_order)
                        .iter()
                        .map(|p| p.id().to_string())
                        .collect();
                    if crate::pages::move_in_order(&mut ids, &id, target) {
                        cfg.page_order = ids;
                        changed = true;
                    }
                }
            }
        }
        icons::ui_icon(&mut row_ui, page.icon(), theme::ICON_MD, accent);
        theme::label(&mut row_ui, theme::body(page_settings_label(page)));
        row_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::toggle(ui, page_show_flag(cfg, page), accent) {
                changed = true;
            }
        });
        if i != last {
            ui.add_space(2.0);
            ui.separator();
            ui.add_space(2.0);
        }
    }
    ui.memory_mut(|m| {
        m.data.insert_temp(drag_id, dragging);
        m.data.insert_temp(rects_id, current_rects);
    });
    changed
}

fn slider_row(
    ui: &mut egui::Ui,
    accent: egui::Color32,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        theme::label(ui, theme::body(label));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let shown = if suffix == " s" {
                format!("{value:.1}{suffix}")
            } else {
                format!("{}{suffix}", value.round() as i64)
            };
            theme::label(ui, theme::dim(&shown));
            if theme::slider(ui, value, range, accent).changed() {
                changed = true;
            }
        });
    });
    changed
}

/// Integer slider row (Context Engine settings): value
/// snaps to `step`, shown with its suffix.
#[allow(clippy::too_many_arguments)]
fn slider_row_int(
    ui: &mut egui::Ui,
    accent: egui::Color32,
    label: &str,
    value: &mut u64,
    min: u64,
    max: u64,
    step: u64,
    suffix: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        theme::label(ui, theme::body(label));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            theme::label(ui, theme::dim(&format!("{value}{suffix}")));
            let mut f = *value as f32;
            if theme::slider(ui, &mut f, min as f32..=max as f32, accent).changed() {
                let raw = f.round() as u64;
                let snapped = (((raw + step / 2) / step) * step).clamp(min, max);
                if snapped != *value {
                    *value = snapped;
                    changed = true;
                }
            }
        });
    });
    changed
}

/// Comma-separated list editor (excluded apps / disabled
/// actions). The text buffer lives in egui temp data and
/// commits to config on focus loss or Enter, so typing
/// does not restart the context worker per keystroke.
fn list_field(
    ui: &mut egui::Ui,
    list: &mut Vec<String>,
    id: &str,
    hint: &str,
    accent: egui::Color32,
) -> bool {
    let joined = list.join(", ");
    let data_id = egui::Id::new(("context-list-field", id));
    // (buffer, last committed joined value)
    let mut state: (String, String) = ui
        .ctx()
        .data_mut(|d| d.get_temp(data_id))
        .unwrap_or_else(|| (joined.clone(), joined.clone()));
    if state.1 != joined {
        // Config changed elsewhere; resync the buffer.
        state = (joined.clone(), joined.clone());
    }
    let resp = theme::input_h(
        ui,
        &mut state.0,
        hint,
        ui.available_width(),
        1,
        accent,
        34.0,
    );
    let enter = resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let mut changed = false;
    if resp.lost_focus() || enter {
        let parsed: Vec<String> = state
            .0
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if parsed != *list {
            *list = parsed;
            changed = true;
        }
        let joined = list.join(", ");
        state = (joined.clone(), joined);
    }
    ui.ctx().data_mut(|d| d.insert_temp(data_id, state));
    changed
}

fn icon_row(
    ui: &mut egui::Ui,
    glyph: crate::icons::Icon,
    accent: egui::Color32,
    label: &str,
    add: impl FnOnce(&mut egui::Ui),
) {
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        icons::ui_icon(ui, glyph, theme::ICON_MD, accent);
        ui.add_space(theme::SPACE_XS);
        theme::label(ui, theme::body(label));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            add(ui);
        });
    });
}

fn pill_button(ui: &mut egui::Ui, label: &str, accent: egui::Color32) -> bool {
    let w = 28.0 + label.chars().count() as f32 * 7.0;
    let (rect, resp) =
        ui.allocate_exact_size(egui::vec2(w, theme::CONTROL_H), egui::Sense::click());
    let resp = theme::pointer(resp);
    let (hover, press) = theme::interaction(ui, &resp);
    theme::surface(
        ui.painter(),
        rect,
        15.0,
        accent.gamma_multiply(0.20 + hover * 0.16),
        hover,
        press,
    );
    theme::focus_ring(ui.painter(), rect, 15.0, &resp, accent);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        egui::FontId::proportional(theme::TYPE_LABEL),
        theme::text(),
    );
    resp.clicked()
}

fn choice_row(
    ui: &mut egui::Ui,
    label: &str,
    options: &[(bool, &str)],
    value: &mut bool,
    accent: egui::Color32,
    changed: &mut bool,
) {
    ui.horizontal(|ui| {
        theme::label(ui, theme::body(label));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let labels: Vec<&str> = options.iter().map(|o| o.1).collect();
            let sel = options.iter().position(|o| o.0 == *value).unwrap_or(0);
            if let Some(i) = theme::segmented(ui, &labels, sel, accent) {
                *value = options[i].0;
                *changed = true;
            }
        });
    });
}
fn choice_row_u32(
    ui: &mut egui::Ui,
    label: &str,
    options: &[(u32, &str)],
    value: &mut u32,
    accent: egui::Color32,
    changed: &mut bool,
) {
    ui.horizontal(|ui| {
        theme::label(ui, theme::body(label));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let labels: Vec<&str> = options.iter().map(|o| o.1).collect();
            let sel = options.iter().position(|o| o.0 == *value).unwrap_or(0);
            if let Some(i) = theme::segmented(ui, &labels, sel, accent) {
                *value = options[i].0;
                *changed = true;
            }
        });
    });
}
fn choice_row_i64(
    ui: &mut egui::Ui,
    label: &str,
    options: &[(i64, &str)],
    value: &mut i64,
    accent: egui::Color32,
    changed: &mut bool,
) {
    ui.horizontal(|ui| {
        theme::label(ui, theme::body(label));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let labels: Vec<&str> = options.iter().map(|o| o.1).collect();
            let sel = options.iter().position(|o| o.0 == *value).unwrap_or(0);
            if let Some(i) = theme::segmented(ui, &labels, sel, accent) {
                *value = options[i].0;
                *changed = true;
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pages rows render in persisted order (Capsule third
    /// by default), disabled pages included.
    #[test]
    fn pages_rows_render_in_order_with_disabled() {
        let ctx = egui::Context::default();
        let mut cfg = Config {
            show_capsule: false,
            ..Default::default()
        };
        let accent = egui::Color32::from_rgb(56, 189, 248);
        let mut texts: Vec<(f32, String)> = Vec::new();
        for _ in 0..3 {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(404.0, 600.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.set_max_size(egui::vec2(404.0, 600.0));
                            let _ = pages_rows(ui, &mut cfg, accent);
                        });
                },
            );
            texts = out
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) => Some((t.pos.y, t.galley.text().to_string())),
                    _ => None,
                })
                .collect();
        }
        let y_of = |name: &str| {
            texts
                .iter()
                .find(|(_, t)| t == name)
                .map(|(y, _)| *y)
                .unwrap_or_else(|| panic!("missing {name} in {texts:?}"))
        };
        assert!(y_of("Music") < y_of("Notifications"));
        assert!(y_of("Notifications") < y_of("Capsule"));
        assert!(y_of("Capsule") < y_of("Devices"));
    }

    /// Render one quick slider row headless for `frames`
    /// (time advancing), returning the last frame's output
    /// and every text drawn in it.
    fn run_quick_row(
        ctx: &egui::Context,
        state: ControlState,
        frames: Vec<Vec<egui::Event>>,
    ) -> (QuickSliderOut, Vec<String>) {
        let accent = egui::Color32::from_rgb(56, 189, 248);
        let captured = std::cell::RefCell::new(None);
        let mut texts = Vec::new();
        for (i, events) in frames.into_iter().enumerate() {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(404.0, 120.0),
                    )),
                    time: Some(i as f64 * 0.016),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.set_max_size(egui::vec2(404.0, 120.0));
                            let row = quick_slider_row(
                                ui,
                                accent,
                                icons::VOLUME,
                                "Volume",
                                state,
                                "No output device found.",
                            );
                            *captured.borrow_mut() = Some(row);
                        });
                },
            );
            texts = out
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect();
        }
        (captured.into_inner().expect("row rendered"), texts)
    }

    #[test]
    fn quick_slider_ready_shows_percent() {
        let ctx = egui::Context::default();
        let state = ControlState::Ready {
            percent: 65.0,
            muted: false,
        };
        let (out, texts) = run_quick_row(&ctx, state, vec![vec![]]);
        assert!(out.set_to.is_none());
        assert!(texts.iter().any(|t| t == "65%"), "{texts:?}");
    }

    #[test]
    fn quick_slider_unsupported_is_disabled_with_note() {
        let ctx = egui::Context::default();
        // Scrolling a disabled row must not produce a set.
        let hover = egui::pos2(200.0, 18.0);
        let (out, texts) = run_quick_row(
            &ctx,
            ControlState::Unsupported,
            vec![
                vec![egui::Event::PointerMoved(hover)],
                vec![
                    egui::Event::PointerMoved(hover),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: egui::vec2(0.0, 1.0),
                        modifiers: egui::Modifiers::default(),
                    },
                ],
            ],
        );
        assert!(out.set_to.is_none());
        assert!(
            texts.iter().any(|t| t == "No output device found."),
            "{texts:?}"
        );
    }

    #[test]
    fn quick_slider_scroll_over_bar_steps_two_percent() {
        let ctx = egui::Context::default();
        let state = ControlState::Ready {
            percent: 65.0,
            muted: false,
        };
        let hover = egui::pos2(200.0, 18.0);
        let wheel = |delta_y: f32| {
            vec![
                egui::Event::PointerMoved(hover),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, delta_y),
                    modifiers: egui::Modifiers::default(),
                },
            ]
        };
        // Wheel up one notch: +2%, confirm after settle.
        let (out, _) = run_quick_row(
            &ctx,
            state,
            vec![vec![egui::Event::PointerMoved(hover)], wheel(1.0)],
        );
        assert_eq!(out.set_to, Some(67.0));
        assert!(out.confirm_after_settle);
        assert!(!out.confirm_now);
        // Wheel down one notch: -2%.
        let ctx = egui::Context::default();
        let (out, _) = run_quick_row(
            &ctx,
            state,
            vec![vec![egui::Event::PointerMoved(hover)], wheel(-1.0)],
        );
        assert_eq!(out.set_to, Some(63.0));
    }

    #[test]
    fn quick_slider_click_on_bar_jumps_and_confirms() {
        let ctx = egui::Context::default();
        let state = ControlState::Ready {
            percent: 20.0,
            muted: false,
        };
        // Track spans x 30..=356 at this width; x for 80%
        // is 30 + 0.8 * 326 = 290.8.
        let pos = egui::pos2(290.8, 18.0);
        let button = |pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        let (out, _) = run_quick_row(
            &ctx,
            state,
            vec![
                vec![egui::Event::PointerMoved(pos), button(true)],
                vec![button(false)],
            ],
        );
        let set_to = out.set_to.expect("click sets a value");
        assert!((set_to - 80.0).abs() < 0.5, "set_to={set_to}");
        assert!(out.confirm_now);
    }
}
