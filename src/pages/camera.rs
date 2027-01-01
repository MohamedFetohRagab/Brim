//! Camera page (1 Jan 2027): large rounded preview with a
//! vertical button column on its right — take picture,
//! record/stop, open saved folder. Camera only runs while
//! this page is open (app sends Start/Stop); permission
//! denial / no camera shows as a clear message here.
use crate::state::*;
use crate::theme::*;
use crate::win;
use eframe::egui;

#[derive(Default)]
pub struct CameraPageState {
    pub texture: Option<egui::TextureHandle>,
    pub frame_size: (u32, u32),
    /// Seq of the frame currently in `texture`; a repaint
    /// with the same seq does not re-upload (audit M3).
    uploaded_seq: u64,
    /// Photo countdown deadline (egui time), if running.
    pub countdown_until: Option<f64>,
}

/// Effective save folder: config value or Pictures\Brim.
pub fn effective_folder(cfg: &crate::config::Config) -> String {
    if !cfg.camera_folder.trim().is_empty() {
        return cfg.camera_folder.clone();
    }
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    if home.is_empty() {
        "Brim".into()
    } else {
        format!("{home}\\Pictures\\Brim")
    }
}

pub fn ui(
    ui: &mut egui::Ui,
    page: &mut CameraPageState,
    cam: &CameraState,
    cfg: &crate::config::Config,
    accent: egui::Color32,
    cmd_tx: &std::sync::mpsc::Sender<CameraCmd>,
) {
    // Upload latest preview frame only when its sequence
    // number changed (audit M3: previously every repaint —
    // hover animation, countdown — re-copied the RGBA into
    // a ColorImage and re-uploaded ~0.9 MB to the GPU).
    let new_frame = page.texture.is_none() || cam.frame_seq != page.uploaded_seq;
    if new_frame {
        if let Some((w, h, rgba)) = &cam.frame {
            if *w > 0 && *h > 0 && rgba.len() == (w * h * 4) as usize {
                let image =
                    egui::ColorImage::from_rgba_unmultiplied([*w as usize, *h as usize], rgba);
                match &mut page.texture {
                    Some(tex) => tex.set(image, egui::TextureOptions::LINEAR),
                    None => {
                        page.texture = Some(ui.ctx().load_texture(
                            "brim-camera",
                            image,
                            egui::TextureOptions::LINEAR,
                        ))
                    }
                }
                page.frame_size = (*w, *h);
                page.uploaded_seq = cam.frame_seq;
            }
        }
    }

    if let Some(until) = page.countdown_until {
        let now = ui.ctx().input(|i| i.time);
        if now >= until {
            page.countdown_until = None;
            let _ = cmd_tx.send(CameraCmd::Photo);
        } else {
            ui.ctx().request_repaint();
        }
    }
    let avail = ui.available_size();
    let col_w = 52.0;
    let preview_w = (avail.x - col_w - 10.0).max(120.0);
    let preview_h = (avail.y - 34.0).max(80.0);

    ui.horizontal(|ui| {
        // Preview (rounded) or status message.
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(preview_w, preview_h), egui::Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, egui::CornerRadius::same(16), card());
        if let Some(tex) = &page.texture {
            if cam.status.starts_with("Camera on") || cam.recording {
                // Cover-crop via UV, drawn exactly into the
                // rounded preview rect (overflow hidden):
                // the mesh used to be larger than the rect and
                // spilled past the border radius (1 Jan 2027).
                let (fw, fh) = page.frame_size;
                let rect_aspect = rect.width() / rect.height().max(1.0);
                let img_aspect = if fw > 0 && fh > 0 {
                    fw as f32 / fh as f32
                } else {
                    rect_aspect
                };
                let (mut u0, mut u1, v0, v1) = if img_aspect > rect_aspect {
                    let w = rect_aspect / img_aspect;
                    ((1.0 - w) / 2.0, (1.0 + w) / 2.0, 0.0, 1.0)
                } else {
                    let h = img_aspect / rect_aspect;
                    (0.0, 1.0, (1.0 - h) / 2.0, (1.0 + h) / 2.0)
                };
                if cfg.camera_mirror {
                    std::mem::swap(&mut u0, &mut u1);
                }
                let uv = egui::Rect::from_min_max(egui::pos2(u0, v0), egui::pos2(u1, v1));
                painter.add(
                    egui::epaint::RectShape::filled(
                        rect,
                        egui::CornerRadius::same(16),
                        egui::Color32::WHITE,
                    )
                    .with_texture(tex.id(), uv),
                );
                painter.rect_stroke(
                    rect,
                    egui::CornerRadius::same(16),
                    egui::Stroke::new(1.0_f32, border()),
                    egui::StrokeKind::Inside,
                );
                if cfg.camera_grid {
                    let grid = egui::Color32::from_white_alpha(70);
                    for i in 1..3 {
                        let x = rect.min.x + rect.width() * i as f32 / 3.0;
                        let y = rect.min.y + rect.height() * i as f32 / 3.0;
                        painter.line_segment(
                            [egui::pos2(x, rect.min.y), egui::pos2(x, rect.max.y)],
                            egui::Stroke::new(1.0_f32, grid),
                        );
                        painter.line_segment(
                            [egui::pos2(rect.min.x, y), egui::pos2(rect.max.x, y)],
                            egui::Stroke::new(1.0_f32, grid),
                        );
                    }
                }
                if let Some(until) = page.countdown_until {
                    let left = (until - ui.ctx().input(|i| i.time)).ceil() as i64;
                    if left > 0 {
                        painter.circle_filled(
                            rect.center(),
                            30.0,
                            egui::Color32::from_black_alpha(140),
                        );
                        painter.text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            left.to_string(),
                            egui::FontId::proportional(34.0),
                            egui::Color32::WHITE,
                        );
                    }
                }
                if cam.recording {
                    painter.circle_filled(
                        rect.left_top() + egui::vec2(18.0, 18.0),
                        6.0,
                        egui::Color32::from_rgb(220, 38, 38),
                    );
                    painter.text(
                        rect.left_top() + egui::vec2(30.0, 18.0),
                        egui::Align2::LEFT_CENTER,
                        "REC",
                        egui::FontId::proportional(12.0),
                        egui::Color32::WHITE,
                    );
                }
            } else {
                status_text(&painter, rect, cam);
            }
        } else {
            status_text(&painter, rect, cam);
        }

        // Vertical button column on the right of preview.
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if round_btn(ui, crate::icons::CAMERA, accent, "Take picture") {
                if cfg.camera_countdown > 0 {
                    page.countdown_until =
                        Some(ui.ctx().input(|i| i.time) + cfg.camera_countdown as f64);
                } else {
                    let _ = cmd_tx.send(CameraCmd::Photo);
                }
            }
            let (icon, tip, col) = if cam.recording {
                (
                    crate::icons::SQUARE,
                    "Stop recording",
                    egui::Color32::from_rgb(220, 38, 38),
                )
            } else {
                (crate::icons::VIDEO, "Record video", accent)
            };
            if round_btn(ui, icon, col, tip) {
                let _ = cmd_tx.send(CameraCmd::ToggleRecord);
            }
            if round_btn(ui, crate::icons::FOLDER, accent, "Open saved folder") {
                win::open_folder(&effective_folder(cfg));
            }
        });
    });

    // Status line: last saved / recording / errors.
    let line = if cam.last_saved.is_empty() {
        cam.status.as_str()
    } else {
        cam.last_saved.as_str()
    };
    if !line.is_empty() && line != "Camera on" {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(line).size(11.0).color(text_dim()));
    }
}

fn status_text(painter: &egui::Painter, rect: egui::Rect, cam: &CameraState) {
    let msg = if cam.status.is_empty() {
        "Starting camera…"
    } else {
        cam.status.as_str()
    };
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        msg,
        egui::FontId::proportional(13.0),
        text_dim(),
    );
}

fn round_btn(
    ui: &mut egui::Ui,
    icon: crate::icons::Icon,
    accent: egui::Color32,
    tip: &str,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(44.0, 44.0), egui::Sense::click());
    let hovered = resp.hovered();
    let bg = if hovered { accent } else { card() };
    let fg = if hovered {
        egui::Color32::WHITE
    } else {
        text()
    };
    ui.painter().circle_filled(rect.center(), 22.0, bg);
    crate::icons::draw(ui.painter(), rect.center(), icon, 20.0, fg);
    if hovered {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.on_hover_text(tip).clicked()
}
