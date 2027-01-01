//! Bottom navigation: layout solver, keyboard mapping and
//! row rendering (audit H11/H12). Split from app.rs.

use crate::icons;
use crate::pages::Page;
use crate::theme;
use eframe::egui;
use std::collections::HashMap;

// ---- Nav layout + keyboard (audit H11/H12, §6) ----

/// Keyboard action while the notch is expanded.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum NavAction {
    Collapse,
    Prev,
    Next,
    /// Direct page index (number keys 1-9, 0 = tenth page).
    Index(usize),
}

/// Map a key press to a nav action. Ctrl/Alt/Cmd combos are
/// left alone (app shortcuts); Shift is allowed so number
/// keys still work on layouts where digits need it.
pub(crate) fn nav_key_action(key: egui::Key, modifiers: egui::Modifiers) -> Option<NavAction> {
    if modifiers.ctrl || modifiers.alt || modifiers.mac_cmd {
        return None;
    }
    Some(match key {
        egui::Key::Escape => NavAction::Collapse,
        egui::Key::ArrowLeft => NavAction::Prev,
        egui::Key::ArrowRight => NavAction::Next,
        egui::Key::Num1 => NavAction::Index(0),
        egui::Key::Num2 => NavAction::Index(1),
        egui::Key::Num3 => NavAction::Index(2),
        egui::Key::Num4 => NavAction::Index(3),
        egui::Key::Num5 => NavAction::Index(4),
        egui::Key::Num6 => NavAction::Index(5),
        egui::Key::Num7 => NavAction::Index(6),
        egui::Key::Num8 => NavAction::Index(7),
        egui::Key::Num9 => NavAction::Index(8),
        egui::Key::Num0 => NavAction::Index(9),
        _ => return None,
    })
}

/// Target page index for an action, wrapping at both ends.
/// None when there are no pages or a number key names a page
/// that is not visible (disabled pages vanish from nav).
pub(crate) fn nav_target_index(
    action: NavAction,
    current: Option<usize>,
    count: usize,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match action {
        NavAction::Collapse => None,
        NavAction::Index(i) => (i < count).then_some(i),
        NavAction::Prev => Some(match current {
            Some(0) | None => count - 1,
            Some(i) => i - 1,
        }),
        NavAction::Next => Some(match current {
            Some(i) if i + 1 < count => i + 1,
            _ => 0,
        }),
    }
}

/// Fitted nav geometry: one width per page, the spacing
/// between pills, and whether the active pill shows its
/// label (dropped when the row cannot fit it, audit H12).
pub(crate) struct NavLayout {
    pub(crate) widths: Vec<f32>,
    spacing: f32,
    pub(crate) show_label: bool,
}

/// Compute nav widths that always fit `available` (content
/// width = panel width - 2*PAD, so 324..=524 for the
/// 360..=560 panel range), for any active page/label.
///
/// The old fixed arithmetic overflowed: 13 pages with
/// "Notifications" active need more than the 404px content
/// width at the default size, and even "Music" overflowed
/// at 360px. Shrink order here: inactive pills 24 -> 23,
/// then active padding (47+label -> 39+label), then
/// inactive -> 22 -> 21.5, then drop the active label
/// (icon-only active pill, still accent-filled + named for
/// screen readers). At 440px the label survives for every
/// page; at 360px with all 13 pages it drops.
pub(crate) fn nav_layout(available: f32, label_widths: &[f32], active: usize) -> NavLayout {
    let n = label_widths.len();
    if n == 0 {
        return NavLayout {
            widths: Vec::new(),
            spacing: 0.0,
            show_label: false,
        };
    }
    let active = active.min(n - 1);
    let label_w = label_widths[active].max(0.0);
    let spacing = if n > 9 { 2.0 } else { 3.0 };
    let inactive_desired = if n > 11 {
        24.0
    } else if n > 10 {
        27.0
    } else if n > 9 {
        30.0
    } else {
        32.0
    };
    // Active pill: pad 12 + icon 17 + gap 6 + label + pad 12,
    // shrinkable to pad 8 on both sides.
    let active_full = 47.0 + label_w;
    let active_min_label = 39.0 + label_w;
    let gaps = spacing * (n as f32 - 1.0);
    let build = |inactive: f32, active_w: f32, show_label: bool| NavLayout {
        widths: (0..n)
            .map(|i| if i == active { active_w } else { inactive })
            .collect(),
        spacing,
        show_label,
    };
    if n == 1 {
        let show_label = active_full <= available;
        let w = if show_label {
            active_full
        } else {
            36.0f32.min(available.max(0.0))
        };
        return NavLayout {
            widths: vec![w],
            spacing,
            show_label,
        };
    }
    let others = (n - 1) as f32;
    if inactive_desired * others + gaps + active_full <= available {
        return build(inactive_desired, active_full, true);
    }
    // Label kept: shrink inactive pills and active padding.
    for inactive_floor in [23.0, 22.0, 21.5] {
        let inactive =
            ((available - gaps - active_full) / others).clamp(inactive_floor, inactive_desired);
        let active_w = available - gaps - inactive * others;
        if active_w >= active_min_label {
            return build(inactive, active_w.min(active_full), true);
        }
    }
    // Label dropped: active pill is a wider icon-only pill.
    let active_icon = (inactive_desired + 8.0).min(36.0);
    let inactive = ((available - gaps - active_icon) / others).clamp(18.0, inactive_desired);
    let mut layout = build(inactive, active_icon, false);
    if layout.widths.iter().sum::<f32>() + gaps > available {
        // Pathological width/page count: scale to fit rather
        // than spill (fit_widths does the same mid-animation).
        fit_widths(&mut layout.widths, layout.spacing, available);
    }
    layout
}

/// Scale widths down proportionally if they (plus spacing)
/// exceed `available`. Guards the animated row: mid-switch
/// the old active pill is still shrinking while the new one
/// grows, so target widths fitting is not enough.
pub(crate) fn fit_widths(widths: &mut [f32], spacing: f32, available: f32) {
    if widths.is_empty() {
        return;
    }
    // The centering spacer in nav_row is itself an item, so
    // egui adds one extra `spacing` before the first pill;
    // reserve it or an exactly-fitting row spills by spacing.
    let gaps = spacing * widths.len() as f32;
    let total: f32 = widths.iter().sum();
    let room = (available - gaps).max(0.0);
    if total > room && total > 0.0 {
        let scale = room / total;
        for w in widths.iter_mut() {
            *w *= scale;
        }
    }
}

pub(crate) struct NavRowOut {
    pub(crate) chosen: Option<Page>,
    pub(crate) ids: Vec<(Page, egui::Id)>,
    #[allow(dead_code)] // asserted by the headless render test
    pub(crate) rects: Vec<egui::Rect>,
}

/// Bottom icon-pill navigation row. The ACTIVE pill hugs its
/// icon+label when the row fits (nav_layout), inactive pills
/// are compact icon-only; widths spring between states on
/// switch and are clamped so the row never exceeds the
/// available width, even mid-animation or after a resize.
/// Every pill is focusable, named for screen readers
/// (audit H11), shows a focus ring, and activates with
/// Enter/Space when focused.
pub(crate) fn nav_row(
    ui: &mut egui::Ui,
    pages: &[Page],
    current: Page,
    nav_widths: &mut HashMap<Page, f32>,
    accent: egui::Color32,
    focus_page: Option<Page>,
) -> NavRowOut {
    let dt = ui.ctx().input(|i| i.stable_dt).clamp(0.001, 0.05);
    let label_widths: Vec<f32> = pages
        .iter()
        .map(|page| {
            ui.painter()
                .layout_no_wrap(
                    page.label().to_owned(),
                    egui::FontId::proportional(12.5),
                    theme::text(),
                )
                .size()
                .x
        })
        .collect();
    let active = pages.iter().position(|page| *page == current).unwrap_or(0);
    let layout = nav_layout(ui.available_width(), &label_widths, active);
    // Animate current widths toward targets.
    let mut animating = false;
    for (page, target) in pages.iter().zip(&layout.widths) {
        let cur = nav_widths.entry(*page).or_insert(*target);
        let next = *cur + (*target - *cur) * (1.0 - (-14.0 * dt).exp());
        if (next - *target).abs() < 0.4 {
            *cur = *target;
        } else {
            *cur = next;
            animating = true;
        }
    }
    if animating {
        ui.ctx().request_repaint();
    }
    let mut widths: Vec<f32> = pages
        .iter()
        .map(|page| nav_widths.get(page).copied().unwrap_or(36.0))
        .collect();
    fit_widths(&mut widths, layout.spacing, ui.available_width());
    let mut chosen = None;
    let mut ids = Vec::with_capacity(pages.len());
    let mut rects = Vec::with_capacity(pages.len());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = layout.spacing;
        // + one spacing: the spacer itself counts as an item.
        let est_w: f32 = widths.iter().sum::<f32>() + pages.len() as f32 * layout.spacing;
        ui.add_space(((ui.available_width() - est_w) / 2.0).max(0.0));
        for (i, page) in pages.iter().enumerate() {
            let selected = current == *page;
            let label_w = label_widths[i];
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(widths[i], 32.0), egui::Sense::click());
            if focus_page == Some(*page) {
                resp.request_focus();
            }
            ids.push((*page, resp.id));
            rects.push(rect);
            let hover = ui.ctx().animate_bool(resp.id.with("h"), resp.hovered());
            let fill = if selected {
                accent.gamma_multiply(0.22)
            } else {
                theme::card().gamma_multiply(0.4 + hover * 0.9)
            };
            ui.painter().rect_filled(rect, 16.0, fill);
            let fg = if selected { accent } else { theme::text_dim() };
            // Label only when the layout kept it AND the
            // animated pill is wide enough to hold it;
            // otherwise a centered icon (never clipped text).
            if selected && layout.show_label && widths[i] >= 35.0 + label_w {
                let group_w = 17.0 + 6.0 + label_w;
                let start_x = rect.center().x - group_w / 2.0;
                icons::draw(
                    ui.painter(),
                    egui::pos2(start_x + 8.5, rect.center().y),
                    page.icon(),
                    17.0,
                    fg,
                );
                let grow =
                    ((widths[i] - 32.0) / (layout.widths[i] - 32.0).max(1.0)).clamp(0.0, 1.0);
                ui.painter().text(
                    egui::pos2(start_x + 23.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    page.label(),
                    egui::FontId::proportional(12.5),
                    fg.gamma_multiply(grow),
                );
            } else {
                let icon_size: f32 = if selected { 17.0 } else { 18.0 };
                let icon_size = icon_size.min((widths[i] - 5.0).max(12.0));
                icons::draw(ui.painter(), rect.center(), page.icon(), icon_size, fg);
            }
            theme::focus_ring(ui.painter(), rect, 16.0, &resp, accent);
            // Accessible name + selected state (audit H11).
            // No hover tooltip (settled 1 Jan 2027: it drew
            // below the nav, outside the notch); the name is
            // for screen readers / keyboard focus, not hover.
            let name = page.label();
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, selected, name)
            });
            let resp = theme::pointer(resp);
            let key_activate = resp.has_focus()
                && ui.ctx().input(|input| {
                    input.key_pressed(egui::Key::Enter) || input.key_pressed(egui::Key::Space)
                });
            if (resp.clicked() || key_activate) && !selected {
                chosen = Some(*page);
            }
        }
    });
    NavRowOut { chosen, ids, rects }
}

#[cfg(test)]
mod nav_tests {
    use super::*;

    const ALL_PAGES: [Page; 13] = [
        Page::Music,
        Page::Notifications,
        Page::Devices,
        Page::Pen,
        Page::Timer,
        Page::Water,
        Page::Shortcuts,
        Page::Shelf,
        Page::Clipboard,
        Page::Notes,
        Page::Camera,
        Page::Capsule,
        Page::Settings,
    ];
    /// Approximate 12.5px label widths (Segoe UI); the solver
    /// must fit for ANY widths, so tests also use exaggerated
    /// ones. Notifications is the widest real label.
    const LABEL_W: [f32; 13] = [
        34.0, 82.0, 46.0, 22.0, 34.0, 36.0, 30.0, 32.0, 58.0, 34.0, 46.0, 48.0, 48.0,
    ];

    /// Audit H12: nav fits every panel width 360..=560 with
    /// every page active (content width = panel - 2*PAD).
    #[test]
    fn nav_layout_fits_all_widths_and_active_pages() {
        for label_widths in [LABEL_W, [120.0; 13]] {
            for panel_w in (360..=560).step_by(7) {
                let available = panel_w as f32 - 2.0 * theme::PAD;
                for active in 0..13 {
                    let layout = nav_layout(available, &label_widths, active);
                    let total: f32 = layout.widths.iter().sum::<f32>()
                        + layout.spacing * (layout.widths.len() as f32 - 1.0);
                    assert!(
                        total <= available + 0.01,
                        "panel {panel_w} active {active}: nav {total:.1} > {available:.1}"
                    );
                    assert_eq!(layout.widths.len(), 13);
                    if layout.show_label {
                        assert!(
                            layout.widths[active] >= 39.0 + label_widths[active] - 0.01,
                            "panel {panel_w} active {active}: label pill too narrow"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn nav_layout_label_kept_at_default_dropped_at_min() {
        // Default 440 panel (404 content): even Notifications
        // keeps its label with all 13 pages, inactive pills
        // shrink to the 21.5 floor.
        let layout = nav_layout(404.0, &LABEL_W, 1);
        assert!(layout.show_label);
        assert!(layout.widths[0] < 22.0 && layout.widths[0] >= 21.5);
        // Min 360 panel (324 content): label drops, row fits.
        let layout = nav_layout(324.0, &LABEL_W, 1);
        assert!(!layout.show_label);
        // Max 560 panel (524 content): nothing shrinks.
        let layout = nav_layout(524.0, &LABEL_W, 1);
        assert!(layout.show_label);
        assert_eq!(layout.widths[0], 24.0);
        assert_eq!(layout.widths[1], 47.0 + LABEL_W[1]);
        // Fewer visible pages (disabled pages vanish): label
        // survives even at minimum width.
        let layout = nav_layout(324.0, &LABEL_W[..6], 1);
        assert!(layout.show_label);
    }

    #[test]
    fn fit_widths_clamps_animated_overflow() {
        // Mid-switch: two pills near active width at once.
        let mut widths = vec![130.0, 120.0];
        widths.extend([24.0; 10]);
        fit_widths(&mut widths, 2.0, 404.0);
        let total: f32 = widths.iter().sum::<f32>() + 22.0;
        assert!(total <= 404.01, "total {total}");
        // Already fitting: untouched.
        let mut widths = vec![32.0, 24.0];
        fit_widths(&mut widths, 2.0, 404.0);
        assert_eq!(widths, vec![32.0, 24.0]);
    }

    #[test]
    fn nav_keyboard_mapping_and_wrapping() {
        let none = egui::Modifiers::default();
        assert_eq!(
            nav_key_action(egui::Key::Escape, none),
            Some(NavAction::Collapse)
        );
        assert_eq!(
            nav_key_action(egui::Key::ArrowRight, none),
            Some(NavAction::Next)
        );
        assert_eq!(
            nav_key_action(egui::Key::Num1, none),
            Some(NavAction::Index(0))
        );
        assert_eq!(
            nav_key_action(egui::Key::Num0, none),
            Some(NavAction::Index(9))
        );
        // Modified combos are not stolen.
        let ctrl = egui::Modifiers {
            ctrl: true,
            ..Default::default()
        };
        assert_eq!(nav_key_action(egui::Key::ArrowRight, ctrl), None);
        // Wrap both ends; number past visible pages ignored.
        assert_eq!(nav_target_index(NavAction::Next, Some(12), 13), Some(0));
        assert_eq!(nav_target_index(NavAction::Prev, Some(0), 13), Some(12));
        assert_eq!(nav_target_index(NavAction::Index(9), Some(0), 6), None);
        assert_eq!(nav_target_index(NavAction::Next, None, 0), None);
    }

    fn render_nav(
        ctx: &egui::Context,
        content_w: f32,
        current: Page,
        widths: &mut HashMap<Page, f32>,
        focus_page: Option<Page>,
        events: Vec<egui::Event>,
    ) -> (NavRowOut, Vec<egui::epaint::ClippedShape>) {
        let mut out = None;
        let full = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(content_w, 44.0),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        out = Some(nav_row(
                            ui,
                            &ALL_PAGES,
                            current,
                            widths,
                            egui::Color32::from_rgb(56, 189, 248),
                            focus_page,
                        ));
                    });
            },
        );
        (out.expect("nav rendered"), full.shapes)
    }

    /// Headless render (audit H12/§5): at min/default/max
    /// panel widths, with each page active in turn (widths
    /// carried over, so pills animate between states), every
    /// pill rect stays inside the content width and pills
    /// never overlap.
    #[test]
    fn nav_row_renders_inside_content_width() {
        for panel_w in [360.0, 440.0, 560.0] {
            let content_w = panel_w - 2.0 * theme::PAD;
            let ctx = egui::Context::default();
            let mut widths = HashMap::new();
            for current in ALL_PAGES {
                for _ in 0..3 {
                    let (out, shapes) =
                        render_nav(&ctx, content_w, current, &mut widths, None, Vec::new());
                    assert_eq!(out.rects.len(), ALL_PAGES.len());
                    assert_eq!(out.ids.len(), ALL_PAGES.len());
                    for rect in &out.rects {
                        assert!(
                            rect.min.x >= -0.01 && rect.max.x <= content_w + 0.01,
                            "panel {panel_w} {}: pill {rect:?} outside 0..={content_w}",
                            current.label()
                        );
                    }
                    for pair in out.rects.windows(2) {
                        assert!(pair[0].max.x <= pair[1].min.x + 0.01, "pills overlap");
                    }
                    assert!(!shapes.is_empty());
                }
            }
        }
    }

    /// Headless interaction: clicking a pill chooses its
    /// page; focusing a pill + Space chooses it too
    /// (keyboard path, audit H11).
    #[test]
    fn nav_row_click_and_space_choose_page() {
        let ctx = egui::Context::default();
        let mut widths = HashMap::new();
        let (out, _) = render_nav(&ctx, 404.0, Page::Music, &mut widths, None, Vec::new());
        let settings_center = out.rects[ALL_PAGES.len() - 1].center();
        let press = vec![
            egui::Event::PointerMoved(settings_center),
            egui::Event::PointerButton {
                pos: settings_center,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::default(),
            },
        ];
        let _ = render_nav(&ctx, 404.0, Page::Music, &mut widths, None, press);
        let release = vec![egui::Event::PointerButton {
            pos: settings_center,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        }];
        let (out, _) = render_nav(&ctx, 404.0, Page::Music, &mut widths, None, release);
        assert!(out.chosen == Some(Page::Settings));

        // Focus Devices, then Space activates it.
        let _ = render_nav(
            &ctx,
            404.0,
            Page::Music,
            &mut widths,
            Some(Page::Devices),
            Vec::new(),
        );
        let space = vec![egui::Event::Key {
            key: egui::Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }];
        let (out, _) = render_nav(&ctx, 404.0, Page::Music, &mut widths, None, space);
        assert!(out.chosen == Some(Page::Devices));
    }
}
