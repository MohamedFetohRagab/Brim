use crate::config::Config;
use crate::icons;
use crate::pages::Page;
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
                        "Comma-separated action ids: open, compose, call, sms, copy, copy-markdown, qr, search, reveal.",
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

/// Settings label for a page (nav labels differ for two).
fn page_settings_label(page: Page) -> &'static str {
    match page {
        Page::Water => "Water reminder",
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
        Page::Water => &mut cfg.show_water,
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
}
