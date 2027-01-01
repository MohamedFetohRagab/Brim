//! Single design system for every page: sizes, colors, spacing, radii.
//! Notch proportions modeled on the Dynamic-Island style: a small
//! collapsed pill flush to the top edge that springs open.
//! Geometry/palette adopted from Notchi (MIT, NiAlCa — see
//! README attribution): 150x30 r14 closed, 310x60 r19 peek,
//! 220x36 r16 HUD, 420-wide page r32, black island, white
//! 0.96/0.62/0.50 text, 0.07 border, 0.08/0.15 surfaces.

use eframe::egui;

pub const COLLAPSED_W: f32 = 150.0;
pub const COLLAPSED_H: f32 = 30.0;
pub const PEEK_W: f32 = 340.0;
pub const PEEK_H: f32 = 68.0;
/// HUD peeks (volume/brightness/caps/language/mic). v10: was
/// 220x36, but inner padding (16,12) left only 188x12 of
/// content height, clipping text/icons vertically.
pub const HUD_W: f32 = 260.0;
pub const HUD_H: f32 = 48.0;
pub const EXPANDED_W: f32 = 440.0;
pub const EXPANDED_H: f32 = 268.0;

/// v9 animation architecture: ONE fixed-size transparent window,
/// sized for the largest expanded notch (Settings sliders max
/// 560x400) plus shoulder/bottom margin. The pill is animated
/// purely in the painter inside it — the OS window is never
/// resized per frame (that was the collapse jank: Windows
/// compositor + DPI rounding on every viewport resize).
/// Clicks outside the pill pass through via WS_EX_TRANSPARENT
/// toggling + a pill-shaped window region (v10; v9's
/// HTTRANSPARENT subclass never forwarded clicks to other apps).
pub const WIN_W: f32 = 608.0;
pub const WIN_H: f32 = 408.0;

pub const RADIUS_COLLAPSED: f32 = 14.0;
pub const RADIUS_EXPANDED: f32 = 32.0;
pub const RADIUS_CARD: f32 = 18.0;

// ---- Design tokens (Stage 1 UI polish) ----
// One spacing/radius/border/type scale for every page, so
// components stop inventing their own numbers. Values match
// the proportions the user already approved; this is
// consistency, not a redesign.
pub const SPACE_XS: f32 = 4.0;
pub const SPACE_SM: f32 = 8.0;
pub const SPACE_MD: f32 = 12.0;
pub const SPACE_LG: f32 = 16.0;
pub const RADIUS_SMALL: f32 = 10.0;
pub const RADIUS_MEDIUM: f32 = 14.0;
pub const RADIUS_LARGE: f32 = 16.0;
pub const BORDER_W: f32 = 1.0;
pub const BORDER_W_THIN: f32 = 0.5;
pub const TYPE_TITLE: f32 = 15.5;
pub const TYPE_BODY: f32 = 13.0;
pub const TYPE_DIM: f32 = 12.0;
pub const TYPE_FAINT: f32 = 11.0;
pub const TYPE_SECTION: f32 = 10.5;
pub const TYPE_CAPTION: f32 = 11.5;
pub const TYPE_LABEL: f32 = 12.5;
pub const ICON_SM: f32 = 14.0;
pub const ICON_MD: f32 = 17.0;
pub const ICON_LG: f32 = 19.0;
pub const CONTROL_H: f32 = 30.0;
/// Shared semantic colors (were hard-coded per page).
pub fn danger() -> egui::Color32 {
    egui::Color32::from_rgb(255, 69, 58)
}
pub fn danger_soft() -> egui::Color32 {
    egui::Color32::from_rgb(255, 99, 88)
}
pub fn success() -> egui::Color32 {
    egui::Color32::from_rgb(34, 197, 94)
}
pub fn success_soft() -> egui::Color32 {
    egui::Color32::from_rgb(74, 222, 128)
}
pub fn warning() -> egui::Color32 {
    egui::Color32::from_rgb(255, 159, 10)
}
/// Top-edge highlight for glass/acrylic depth: a brighter
/// rim than the border, used sparingly (pill outline, cards).
pub fn highlight() -> egui::Color32 {
    let b = palette().border;
    c((b.0, b.1, b.2, ((b.3 as u16 * 9) / 5).min(132) as u8))
}

pub const PAD: f32 = 18.0;
pub const NAV_H: f32 = 44.0;

// ---- v15 whole-notch styles ----
// One palette drives bg/card/border/text everywhere, so the
// Settings style selector re-skins the entire notch at once.
// Glass is semi-transparent dark + bright rim/highlight.
// Acrylic (v15 revision, user: "كان شكله جامد اوي") enables the
// real Windows acrylic backdrop (DWM system backdrop /
// SetWindowCompositionAttribute, see win::set_acrylic) and uses
// a more translucent tint so the blurred desktop shows through;
// other styles turn the backdrop off.
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: (u8, u8, u8, u8),
    pub card: (u8, u8, u8, u8),
    pub card_hover: (u8, u8, u8, u8),
    pub border: (u8, u8, u8, u8),
    pub text: (u8, u8, u8, u8),
    pub dim: (u8, u8, u8, u8),
    pub faint: (u8, u8, u8, u8),
    pub accent: (u8, u8, u8),
}
pub const STYLES: &[(&str, &str, Palette)] = &[
    // v16: every style is (near-)opaque and self-coherent.
    // Research conclusion: DWM system backdrop (Acrylic/Mica)
    // needs a non-layered window, dark-mode attribute set first,
    // and transparent clear; our fixed WS_EX_LAYERED click-through
    // window + pill region makes DWM paint the backdrop over the
    // WHOLE 608x408 window (user screenshot: gray wash + diagonal
    // mesh lines). So Acrylic/Glass are redesigned as solid
    // frosted variants that actually look good in egui.
    (
        "classic",
        "Dark",
        Palette {
            bg: (11, 12, 15, 255),
            card: (255, 255, 255, 20),
            card_hover: (255, 255, 255, 36),
            border: (255, 255, 255, 23),
            text: (255, 255, 255, 248),
            dim: (255, 255, 255, 170),
            faint: (255, 255, 255, 132),
            accent: (255, 181, 71),
        },
    ),
    // v21 Glass, after the wyspa/Ripple Island screenshot the
    // user sent: warm translucent tinted glass, bright rim,
    // soft white cards. Their glass is rustyfiles' HyperGlass
    // blur engine; ours cannot blur (layered click-through
    // window), so this is a near-opaque warm tint plus an
    // album-art-colour gradient painted in the pill (app.rs)
    // and on the music page — the tint follows the song.
    (
        "glass",
        "Tinted",
        Palette {
            bg: (40, 27, 30, 242),
            card: (255, 246, 240, 25),
            card_hover: (255, 246, 240, 43),
            border: (255, 232, 222, 56),
            text: (255, 255, 255, 252),
            dim: (255, 240, 235, 205),
            faint: (255, 232, 224, 165),
            accent: (251, 191, 36),
        },
    ),
    (
        "light",
        "Light",
        Palette {
            bg: (243, 245, 248, 255),
            card: (15, 23, 42, 16),
            card_hover: (15, 23, 42, 29),
            border: (15, 23, 42, 36),
            text: (15, 23, 42, 250),
            dim: (51, 65, 85, 220),
            // Audit H11/§6: was (90,105,128,205) = 3.45:1
            // on bg (fails AA for 11px). This is 5.26:1 on
            // bg and 4.70:1 on a card, still lighter than dim.
            faint: (78, 93, 114, 238),
            // Was (2,132,199): neither white (4.10:1) nor
            // dark (4.43:1) text on it met AA, and it was
            // 3.75:1 on the Light bg. This is 4.92:1 under
            // white text and 4.50:1 on bg (audit §6).
            accent: (2, 118, 182),
        },
    ),
];
static CURRENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn set_style(name: &str) {
    let i = STYLES.iter().position(|(n, _, _)| *n == name).unwrap_or(0);
    CURRENT.store(i, std::sync::atomic::Ordering::Relaxed);
}
pub fn palette() -> Palette {
    STYLES[CURRENT
        .load(std::sync::atomic::Ordering::Relaxed)
        .min(STYLES.len() - 1)]
    .2
}
pub fn current_style() -> &'static str {
    STYLES[CURRENT
        .load(std::sync::atomic::Ordering::Relaxed)
        .min(STYLES.len() - 1)]
    .0
}
pub fn is_acrylic() -> bool {
    current_style() == "acrylic"
}
pub fn is_glass() -> bool {
    current_style() == "glass"
}
pub fn style_accent() -> egui::Color32 {
    let a = palette().accent;
    egui::Color32::from_rgb(a.0, a.1, a.2)
}
/// Premultiply in gamma space. egui 0.31's `from_rgba_unmultiplied`
/// converts through linear space, which made faint white cards
/// render about three times brighter than designed.
fn c(t: (u8, u8, u8, u8)) -> egui::Color32 {
    let m = |v: u8| ((v as u16 * t.3 as u16 + 127) / 255) as u8;
    egui::Color32::from_rgba_premultiplied(m(t.0), m(t.1), m(t.2), t.3)
}
pub fn bg() -> egui::Color32 {
    c(palette().bg)
}
pub fn card() -> egui::Color32 {
    c(palette().card)
}
pub fn card_hover() -> egui::Color32 {
    c(palette().card_hover)
}
pub fn border() -> egui::Color32 {
    c(palette().border)
}
pub fn text() -> egui::Color32 {
    c(palette().text)
}
pub fn text_dim() -> egui::Color32 {
    c(palette().dim)
}
pub fn text_faint() -> egui::Color32 {
    c(palette().faint)
}

/// WCAG relative luminance of an opaque color.
pub fn relative_luminance(color: egui::Color32) -> f32 {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(color.r()) + 0.7152 * lin(color.g()) + 0.0722 * lin(color.b())
}

/// WCAG contrast ratio (1.0..=21.0) between two opaque colors.
pub fn contrast_ratio(a: egui::Color32, b: egui::Color32) -> f32 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Foreground that stays readable on a filled accent surface:
/// whichever of dark/white contrasts more (audit §6: the old
/// luminance threshold put white on Blue at 3.68:1 and on Red
/// at 2.77:1; picking the better side is >= ~4.5:1 for any
/// accent, verified for the whole ACCENTS list in tests).
pub fn on_accent(accent: egui::Color32) -> egui::Color32 {
    let dark = egui::Color32::from_rgb(18, 22, 28);
    if contrast_ratio(accent, dark) >= contrast_ratio(accent, egui::Color32::WHITE) {
        dark
    } else {
        egui::Color32::WHITE
    }
}

/// Animated (hover, press) amounts in 0..=1 for a response.
/// One place, so every control eases at the same rate.
pub fn interaction(ui: &egui::Ui, resp: &egui::Response) -> (f32, f32) {
    (
        ui.ctx().animate_bool(resp.id.with("h"), resp.hovered()),
        ui.ctx()
            .animate_bool(resp.id.with("p"), resp.is_pointer_button_down_on()),
    )
}

/// The shared surface recipe: fill, hairline rim that brightens
/// on hover, and a restrained top-edge highlight (the glass
/// cue; no gradient wash, no fake blur). `press` insets the
/// surface by half a point so controls feel pressed, not moved.
pub fn surface(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    fill: egui::Color32,
    hover: f32,
    press: f32,
) {
    let rect = rect.shrink(press * 0.5);
    painter.rect_filled(rect, radius, fill);
    let rim = border().lerp_to_gamma(highlight(), hover.clamp(0.0, 1.0));
    painter.rect_stroke(
        rect,
        radius,
        egui::Stroke::new(BORDER_W_THIN, rim),
        egui::StrokeKind::Inside,
    );
    if rect.width() > radius * 2.0 + SPACE_SM {
        let hi = egui::Rect::from_min_size(
            egui::pos2(rect.min.x + radius, rect.min.y + 1.0),
            egui::vec2(rect.width() - radius * 2.0, 1.0),
        );
        painter.rect_filled(hi, 0.5, highlight().gamma_multiply(0.45));
    }
}

/// Keyboard-focus ring, drawn only when the control has focus.
pub fn focus_ring(
    painter: &egui::Painter,
    rect: egui::Rect,
    radius: f32,
    resp: &egui::Response,
    accent: egui::Color32,
) {
    if resp.has_focus() {
        painter.rect_stroke(
            rect.expand(2.0),
            radius + 2.0,
            egui::Stroke::new(1.5_f32, accent.gamma_multiply(0.85)),
            egui::StrokeKind::Outside,
        );
    }
}

/// Themed slider (accent rail/handle, no value box) so Settings
/// and Water sliders match instead of using egui defaults.
/// Style changes are scoped and restored.
pub fn slider<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    accent: egui::Color32,
) -> egui::Response {
    slider_named(ui, value, range, accent, "Slider")
}

/// Slider with an accessible name (audit H11). Prefer this at
/// call sites that know what the slider controls; `slider`
/// keeps the generic name for existing callers.
pub fn slider_named<T: egui::emath::Numeric>(
    ui: &mut egui::Ui,
    value: &mut T,
    range: std::ops::RangeInclusive<T>,
    accent: egui::Color32,
    name: &str,
) -> egui::Response {
    let old = (**ui.style()).clone();
    {
        let v = &mut ui.style_mut().visuals;
        v.selection.bg_fill = accent.gamma_multiply(0.75);
        v.widgets.inactive.weak_bg_fill = card_hover();
        v.widgets.hovered.weak_bg_fill = card_hover();
        v.widgets.active.weak_bg_fill = card_hover();
        v.widgets.inactive.bg_fill = accent.gamma_multiply(0.85);
        v.widgets.hovered.bg_fill = accent;
        v.widgets.active.bg_fill = accent;
        v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, on_accent(accent));
        v.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, on_accent(accent));
        v.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, on_accent(accent));
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
        ] {
            w.corner_radius = egui::CornerRadius::same(8);
            w.expansion = 0.0;
        }
    }
    let resp = pointer(ui.add_sized(
        [150.0, 20.0],
        egui::Slider::new(value, range).show_value(false),
    ));
    *ui.style_mut() = old;
    let current = value.to_f64();
    let enabled = ui.is_enabled();
    let name = name.to_owned();
    resp.widget_info(|| egui::WidgetInfo::slider(enabled, current, name.clone()));
    focus_ring(ui.painter(), resp.rect, 10.0, &resp, accent);
    resp
}

pub fn title(s: &str) -> egui::RichText {
    egui::RichText::new(crate::arabic::shape(s))
        .size(TYPE_TITLE)
        .strong()
        .color(text())
}
pub fn body(s: &str) -> egui::RichText {
    egui::RichText::new(crate::arabic::shape(s))
        .size(TYPE_BODY)
        .color(text())
}
pub fn dim(s: &str) -> egui::RichText {
    egui::RichText::new(crate::arabic::shape(s))
        .size(TYPE_DIM)
        .color(text_dim())
}
pub fn faint(s: &str) -> egui::RichText {
    egui::RichText::new(crate::arabic::shape(s))
        .size(TYPE_FAINT)
        .color(text_faint())
}
pub fn section(s: &str) -> egui::RichText {
    egui::RichText::new(crate::arabic::shape(s).to_uppercase())
        .size(TYPE_SECTION)
        .strong()
        .color(text_dim())
}

/// Non-selectable label (user-select: none, v11). EVERY text
/// element goes through here or Label::selectable(false) —
/// never ui.label, whose selectability depends on style state.
pub fn label(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Label::new(text).selectable(false))
}

/// Card frame used by list rows and settings groups.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(card())
        .stroke(egui::Stroke::new(BORDER_W, border()))
        .corner_radius(RADIUS_CARD)
        .inner_margin(egui::Margin::symmetric(14, 10))
        .shadow(egui::Shadow {
            offset: [0, 3],
            blur: 12,
            spread: 0,
            color: egui::Color32::from_black_alpha(if current_style() == "light" {
                16
            } else {
                30
            }),
        })
}

/// Empty-state block: big native icon in a tinted circle, title, hint.
pub fn empty_state(
    ui: &mut egui::Ui,
    glyph: crate::icons::Icon,
    head: &str,
    hint: &str,
    accent: egui::Color32,
) {
    ui.vertical_centered(|ui| {
        ui.add_space(SPACE_LG + 2.0);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), egui::Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 28.0, accent.gamma_multiply(0.14));
        ui.painter().circle_stroke(
            rect.center(),
            27.5,
            egui::Stroke::new(BORDER_W_THIN, accent.gamma_multiply(0.35)),
        );
        crate::icons::draw(ui.painter(), rect.center(), glyph, 26.0, accent);
        ui.add_space(SPACE_SM);
        label(ui, title(head));
        ui.add_space(SPACE_XS / 2.0);
        label(ui, dim(hint));
    });
}

/// Every clickable element shows the hand/pointer cursor on hover.
/// Wrap every interactable response with this.
pub fn pointer(resp: egui::Response) -> egui::Response {
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// iOS-style toggle switch. Returns true when flipped.
pub fn toggle(ui: &mut egui::Ui, on: &mut bool, accent: egui::Color32) -> bool {
    toggle_named(ui, on, accent, "Toggle")
}

/// Toggle with an accessible name (audit H11); existing
/// callers get the generic name until they pass their row
/// label through here.
pub fn toggle_named(ui: &mut egui::Ui, on: &mut bool, accent: egui::Color32, name: &str) -> bool {
    toggle_sized(ui, on, accent, name, egui::vec2(40.0, 23.0))
}

/// Small toggle (28x16) for dense inclusion lists
/// (Capsule create/restore rows, 1 Jan 2027: the normal
/// 40x23 switch was far too big there). Same accessible
/// name/state as the normal toggle; Settings keeps 40x23.
pub fn toggle_small_named(
    ui: &mut egui::Ui,
    on: &mut bool,
    accent: egui::Color32,
    name: &str,
) -> bool {
    toggle_sized(ui, on, accent, name, egui::vec2(28.0, 16.0))
}

fn toggle_sized(
    ui: &mut egui::Ui,
    on: &mut bool,
    accent: egui::Color32,
    name: &str,
    size: egui::Vec2,
) -> bool {
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let resp = if enabled { pointer(resp) } else { resp };
    let (hover, press) = interaction(ui, &resp);
    let t = ui.ctx().animate_bool(resp.id, *on);
    // Off track follows the palette (readable on Light too);
    // on track is the accent. Disabled fades the whole switch.
    let off = card_hover().gamma_multiply(1.6);
    let mut track = egui::Color32::from_rgba_unmultiplied(
        lerp_u8(off.r(), accent.r(), t),
        lerp_u8(off.g(), accent.g(), t),
        lerp_u8(off.b(), accent.b(), t),
        255,
    );
    if !enabled {
        track = track.gamma_multiply(0.45);
    }
    let radius = size.y / 2.0;
    ui.painter().rect_filled(rect, radius, track);
    if hover > 0.01 && enabled {
        ui.painter().rect_filled(
            rect,
            radius,
            egui::Color32::from_white_alpha((16.0 * hover) as u8),
        );
    }
    ui.painter().rect_stroke(
        rect,
        radius,
        egui::Stroke::new(BORDER_W_THIN, border()),
        egui::StrokeKind::Inside,
    );
    let knob_x = egui::lerp((rect.min.x + radius)..=(rect.max.x - radius), t);
    let knob_r = (radius - 2.5) - press * 0.7;
    ui.painter().circle_filled(
        egui::pos2(knob_x, rect.center().y + 1.0),
        knob_r,
        egui::Color32::from_black_alpha(36),
    );
    ui.painter().circle_filled(
        egui::pos2(knob_x, rect.center().y),
        knob_r,
        if enabled {
            egui::Color32::WHITE
        } else {
            egui::Color32::from_white_alpha(150)
        },
    );
    focus_ring(ui.painter(), rect, radius, &resp, accent);
    let is_on = *on;
    let name = name.to_owned();
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, enabled, is_on, name.clone())
    });
    if enabled && resp.clicked() {
        *on = !*on;
        return true;
    }
    false
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t).round() as u8
}

/// Settings row: label left, control right, inside a card group.
pub fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        crate::theme::label(ui, body(label));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            add(ui);
        });
    });
}

/// Round icon button with hover fill. Returns true when clicked.
#[allow(dead_code)]
pub fn icon_button(
    ui: &mut egui::Ui,
    glyph: crate::icons::Icon,
    diameter: f32,
    icon_size: f32,
    color: egui::Color32,
    hover_fill: egui::Color32,
) -> bool {
    icon_button_named(ui, glyph, diameter, icon_size, color, hover_fill, "Button")
}

/// Icon button with an accessible name (audit H11): an
/// icon-only control is anonymous to a screen reader without it.
#[allow(dead_code)]
pub fn icon_button_named(
    ui: &mut egui::Ui,
    glyph: crate::icons::Icon,
    diameter: f32,
    icon_size: f32,
    color: egui::Color32,
    hover_fill: egui::Color32,
    name: &str,
) -> bool {
    let enabled = ui.is_enabled();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(diameter, diameter), egui::Sense::click());
    let resp = if enabled { pointer(resp) } else { resp };
    let (hover, press) = interaction(ui, &resp);
    if hover > 0.01 && enabled {
        ui.painter().circle_filled(
            rect.center(),
            diameter / 2.0 - press * 1.0,
            hover_fill.gamma_multiply(hover),
        );
    }
    let color = if enabled {
        color
    } else {
        color.gamma_multiply(0.4)
    };
    crate::icons::draw(ui.painter(), rect.center(), glyph, icon_size, color);
    if resp.has_focus() {
        ui.painter().circle_stroke(
            rect.center(),
            diameter / 2.0 + 1.5,
            egui::Stroke::new(1.5_f32, color.gamma_multiply(0.8)),
        );
    }
    let name = name.to_owned();
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name.clone()));
    enabled && resp.clicked()
}

/// One-line text that crops with an ellipsis instead of wrapping.
pub fn one_line(ui: &mut egui::Ui, text: egui::RichText, width: f32) {
    ui.add_sized(
        [width.max(20.0), 18.0],
        egui::Label::new(text).truncate().selectable(false),
    );
}

/// First line of a possibly multi-line string, whitespace collapsed.
pub fn preview_line(s: &str) -> String {
    s.lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .pipe_arabic_limit()
}

trait ArabicLimit {
    fn pipe_arabic_limit(self) -> String;
}
impl ArabicLimit for String {
    /// Cutting after bidi reordering loses the start of a sentence.
    fn pipe_arabic_limit(self) -> String {
        let arabic = self.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c));
        if arabic && self.chars().count() > 40 {
            self.chars().take(40).chain(['…']).collect()
        } else {
            self
        }
    }
}

/// v19 accent picker choices (Settings > Appearance). The
/// chosen color overrides the style accent everywhere the
/// accent is used, on every style, and persists in config.
pub const ACCENTS: &[(&str, (u8, u8, u8))] = &[
    ("Sky", (56, 189, 248)),
    ("Blue", (59, 130, 246)),
    ("Violet", (167, 139, 250)),
    ("Pink", (244, 114, 182)),
    ("Red", (248, 113, 113)),
    ("Orange", (251, 146, 60)),
    ("Amber", (251, 191, 36)),
    ("Green", (74, 222, 128)),
    ("Teal", (45, 212, 191)),
    ("White", (245, 245, 245)),
];

// ---- Modern controls (shadcn-style, 1 Jan 2027) ----
// One button/input recipe: h-8/h-9, rounded-md (9px), px-3.5,
// text-sm medium, hover wash, press inset, 2px focus ring with
// offset. Variants: Primary / Secondary / Ghost / Destructive.
#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    Primary,
    Secondary,
    Ghost,
    Destructive,
    Success,
}

/// Modern button. `width` 0 = hug label. Returns clicked.
pub fn button(
    ui: &mut egui::Ui,
    label: &str,
    variant: Btn,
    accent: egui::Color32,
    width: f32,
) -> bool {
    button_selected(ui, label, variant, accent, width, false)
}

pub fn button_selected(
    ui: &mut egui::Ui,
    label: &str,
    variant: Btn,
    accent: egui::Color32,
    width: f32,
    selected: bool,
) -> bool {
    button_selected_h(ui, label, variant, accent, width, selected, 32.0)
}

pub fn button_h(
    ui: &mut egui::Ui,
    label: &str,
    variant: Btn,
    accent: egui::Color32,
    width: f32,
    height: f32,
) -> bool {
    button_selected_h(ui, label, variant, accent, width, false, height)
}

pub fn button_selected_h(
    ui: &mut egui::Ui,
    label: &str,
    variant: Btn,
    accent: egui::Color32,
    width: f32,
    selected: bool,
    height: f32,
) -> bool {
    let font = egui::FontId::proportional(if height < 30.0 { 12.0 } else { 13.0 });
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), text())
        .size()
        .x;
    let w = if width > 0.0 { width } else { text_w + 28.0 };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, height), egui::Sense::click());
    let resp = pointer(resp);
    let (hover, press) = interaction(ui, &resp);
    let r = rect.shrink(press * 0.6);
    let (fill, fg, stroke) = match variant {
        Btn::Primary => (
            accent.gamma_multiply(0.92 + hover * 0.13 - press * 0.08),
            on_accent(accent),
            accent.gamma_multiply(0.9),
        ),
        Btn::Destructive => (
            danger().gamma_multiply(0.16 + hover * 0.14),
            danger_soft(),
            danger().gamma_multiply(0.35),
        ),
        Btn::Success => (
            success().gamma_multiply(0.16 + hover * 0.14),
            success_soft(),
            success().gamma_multiply(0.35),
        ),
        Btn::Ghost if !selected => (
            egui::Color32::TRANSPARENT
                .gamma_multiply(0.0)
                .lerp_to_gamma(accent.gamma_multiply(0.16), hover),
            text_dim().lerp_to_gamma(text(), hover),
            egui::Color32::TRANSPARENT,
        ),
        _ => (
            if selected {
                accent.gamma_multiply(0.22 + hover * 0.08)
            } else {
                card().lerp_to_gamma(accent.gamma_multiply(0.18), hover)
            },
            if selected { accent } else { text() },
            if selected {
                accent.gamma_multiply(0.55)
            } else {
                border().lerp_to_gamma(accent.gamma_multiply(0.55), hover)
            },
        ),
    };
    ui.painter().rect_filled(r, 9.0, fill);
    if stroke != egui::Color32::TRANSPARENT {
        ui.painter().rect_stroke(
            r,
            9.0,
            egui::Stroke::new(1.0_f32, stroke),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter()
        .text(r.center(), egui::Align2::CENTER_CENTER, label, font, fg);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            11.0,
            egui::Stroke::new(2.0_f32, accent.gamma_multiply(0.75)),
            egui::StrokeKind::Outside,
        );
    }
    let enabled = ui.is_enabled();
    let name = label.to_owned();
    resp.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, enabled, selected, name.clone())
    });
    resp.clicked()
}

/// Small chip (reminder presets): h-7 pill, selected = accent.
pub fn chip(ui: &mut egui::Ui, label: &str, selected: bool, accent: egui::Color32) -> bool {
    chip_h(ui, label, selected, accent, 28.0)
}

pub fn chip_h(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    accent: egui::Color32,
    height: f32,
) -> bool {
    let font = egui::FontId::proportional(if height < 26.0 { 11.0 } else { 12.0 });
    let text_w = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), text())
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(text_w + if height < 26.0 { 14.0 } else { 22.0 }, height),
        egui::Sense::click(),
    );
    let resp = pointer(resp);
    let (hover, press) = interaction(ui, &resp);
    let r = rect.shrink(press * 0.5);
    let (fill, fg) = if selected {
        (accent, on_accent(accent))
    } else {
        (
            card().lerp_to_gamma(accent.gamma_multiply(0.18), hover),
            text_dim().lerp_to_gamma(text(), hover),
        )
    };
    ui.painter().rect_filled(r, 14.0, fill);
    ui.painter().rect_stroke(
        r,
        14.0,
        egui::Stroke::new(
            1.0_f32,
            if selected {
                accent
            } else {
                border().lerp_to_gamma(accent.gamma_multiply(0.55), hover)
            },
        ),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .text(r.center(), egui::Align2::CENTER_CENTER, label, font, fg);
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            16.0,
            egui::Stroke::new(2.0_f32, accent.gamma_multiply(0.75)),
            egui::StrokeKind::Outside,
        );
    }
    let enabled = ui.is_enabled();
    let name = label.to_owned();
    resp.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            enabled,
            selected,
            name.clone(),
        )
    });
    resp.clicked()
}

/// Modern text input: exact width (no left shift), px-3 py-2,
/// rounded-md, hover border, focus = accent border + ring.
/// Convenience wrapper; current callers use input_h directly.
#[allow(dead_code)]
pub fn input(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    rows: usize,
    accent: egui::Color32,
) -> egui::Response {
    input_h(ui, value, hint, width, rows, accent, 0.0)
}

pub fn input_h(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    rows: usize,
    accent: egui::Color32,
    height_override: f32,
) -> egui::Response {
    let height = if height_override > 0.0 {
        height_override
    } else if rows <= 1 {
        38.0
    } else {
        20.0 * rows as f32 + 18.0
    };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    ui.painter().rect_filled(rect, 9.0, card());
    let inner = rect.shrink2(egui::vec2(10.0, if height < 34.0 { 5.0 } else { 9.0 }));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    // Scoped style: no egui frame/selection surprises.
    {
        let v = &mut child.style_mut().visuals;
        v.extreme_bg_color = egui::Color32::TRANSPARENT;
        v.selection.bg_fill = accent.gamma_multiply(0.45);
        v.text_cursor.stroke = egui::Stroke::new(1.5_f32, accent);
    }
    let edit = if rows <= 1 {
        egui::TextEdit::singleline(value)
    } else {
        egui::TextEdit::multiline(value).desired_rows(rows)
    };
    let resp = child.add_sized(
        inner.size(),
        edit.hint_text(egui::RichText::new(hint).size(13.0).color(text_faint()))
            .font(egui::FontId::proportional(13.5))
            .text_color(text())
            .frame(false)
            .desired_width(inner.width()),
    );
    let focused = resp.has_focus();
    let hovered = resp.hovered() || ui.rect_contains_pointer(rect);
    ui.painter().rect_stroke(
        rect,
        9.0,
        egui::Stroke::new(
            if focused { 1.5_f32 } else { 1.0_f32 },
            if focused {
                accent
            } else if hovered {
                accent.gamma_multiply(0.55)
            } else {
                border()
            },
        ),
        egui::StrokeKind::Inside,
    );
    if focused {
        ui.painter().rect_stroke(
            rect.expand(2.5),
            11.5,
            egui::Stroke::new(2.0_f32, accent.gamma_multiply(0.45)),
            egui::StrokeKind::Outside,
        );
    }
    let enabled = ui.is_enabled();
    let name = hint.to_owned();
    let current = value.clone();
    resp.widget_info(|| {
        let mut info = egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, enabled, name.clone());
        info.current_text_value = Some(current.clone());
        info
    });
    resp
}

/// Modern segmented select (shadcn-style): one pill container,
/// selected segment = accent fill, hover = accent tint, focus ring.
pub fn segmented(
    ui: &mut egui::Ui,
    options: &[&str],
    selected: usize,
    accent: egui::Color32,
) -> Option<usize> {
    let font = egui::FontId::proportional(12.0);
    let widths: Vec<f32> = options
        .iter()
        .map(|o| {
            ui.painter()
                .layout_no_wrap(o.to_string(), font.clone(), text())
                .size()
                .x
                + 20.0
        })
        .collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(total, 32.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 10.0, card());
    ui.painter().rect_stroke(
        rect,
        10.0,
        egui::Stroke::new(1.0_f32, border()),
        egui::StrokeKind::Inside,
    );
    let mut x = rect.min.x + 2.0;
    let mut clicked = None;
    for (i, (label, w)) in options.iter().zip(&widths).enumerate() {
        let seg = egui::Rect::from_min_size(egui::pos2(x, rect.min.y + 2.0), egui::vec2(*w, 28.0));
        let resp = pointer(ui.interact(
            seg,
            ui.id().with(("segmented", i, *label)),
            egui::Sense::click(),
        ));
        let (hover, press) = interaction(ui, &resp);
        let r = seg.shrink(press * 0.5);
        let (fill, fg) = if i == selected {
            (accent, on_accent(accent))
        } else {
            (
                egui::Color32::TRANSPARENT.lerp_to_gamma(accent.gamma_multiply(0.18), hover),
                text_dim().lerp_to_gamma(text(), hover),
            )
        };
        ui.painter().rect_filled(r, 8.0, fill);
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            *label,
            font.clone(),
            fg,
        );
        if resp.has_focus() {
            ui.painter().rect_stroke(
                seg.expand(1.5),
                9.5,
                egui::Stroke::new(2.0_f32, accent.gamma_multiply(0.75)),
                egui::StrokeKind::Outside,
            );
        }
        let enabled = ui.is_enabled();
        let is_selected = i == selected;
        let name = (*label).to_owned();
        resp.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                enabled,
                is_selected,
                name.clone(),
            )
        });
        if resp.clicked() && i != selected {
            clicked = Some(i);
        }
        x += w;
    }
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Alpha-blend a palette tuple over an opaque backdrop and
    /// return the resulting opaque color (what the eye sees).
    fn blended(fg: (u8, u8, u8, u8), backdrop: (u8, u8, u8)) -> egui::Color32 {
        let a = fg.3 as f32 / 255.0;
        let mix = |f: u8, b: u8| (f as f32 * a + b as f32 * (1.0 - a)).round() as u8;
        egui::Color32::from_rgb(
            mix(fg.0, backdrop.0),
            mix(fg.1, backdrop.1),
            mix(fg.2, backdrop.2),
        )
    }

    /// Audit H11/§6: every text level of every style must meet
    /// WCAG AA (4.5:1) for small text against the style bg.
    /// Light `faint` was 3.45:1 before this fix. The glass bg
    /// is near-opaque (alpha 242); blend it over black, the
    /// darkest plausible desktop behind it.
    #[test]
    fn palette_text_contrast_meets_aa() {
        for (name, _, pal) in STYLES {
            let bg = blended(pal.bg, (0, 0, 0));
            let bg_rgb = (bg.r(), bg.g(), bg.b());
            for (level, fg) in [("text", pal.text), ("dim", pal.dim), ("faint", pal.faint)] {
                let ratio = contrast_ratio(blended(fg, bg_rgb), bg);
                assert!(ratio >= 4.5, "{name} {level} contrast {ratio:.2}:1 < 4.5:1");
            }
            // Faint text also sits on cards; check that stack too.
            let card = blended(pal.card, bg_rgb);
            let ratio = contrast_ratio(blended(pal.faint, (card.r(), card.g(), card.b())), card);
            assert!(
                ratio >= 4.5,
                "{name} faint-on-card contrast {ratio:.2}:1 < 4.5:1"
            );
        }
    }

    /// Audit §6: text on a filled accent (primary button,
    /// selected chip/segment) must meet AA for every accent
    /// the user can pick, plus every style's own accent.
    #[test]
    fn on_accent_contrast_meets_aa_for_all_accents() {
        let mut accents: Vec<(&str, (u8, u8, u8))> = ACCENTS.to_vec();
        for (name, _, pal) in STYLES {
            accents.push((name, pal.accent));
        }
        for (name, (r, g, b)) in accents {
            let accent = egui::Color32::from_rgb(r, g, b);
            let ratio = contrast_ratio(accent, on_accent(accent));
            assert!(
                ratio >= 4.5,
                "on_accent({name}) contrast {ratio:.2}:1 < 4.5:1"
            );
        }
    }

    /// Headless render: every shared control draws without
    /// panicking and registers an accessible name (the
    /// widget_info path is exercised; with accesskit enabled
    /// these become the screen-reader names).
    #[test]
    fn theme_controls_render_headless() {
        let ctx = egui::Context::default();
        let accent = egui::Color32::from_rgb(56, 189, 248);
        let mut on = true;
        let mut level = 0.5f32;
        let mut input_text = String::from("hello");
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(404.0, 268.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = button(ui, "Save", Btn::Primary, accent, 0.0);
                    let _ = button_selected(ui, "Tab", Btn::Secondary, accent, 0.0, true);
                    let _ = chip(ui, "5m", true, accent);
                    let _ = toggle_named(ui, &mut on, accent, "Water reminders");
                    let _ = slider_named(ui, &mut level, 0.0..=1.0, accent, "Volume");
                    let _ = input(ui, &mut input_text, "Title", 200.0, 1, accent);
                    let _ = segmented(ui, &["Dark", "Tinted", "Light"], 0, accent);
                    let _ = icon_button_named(
                        ui,
                        crate::icons::SETTINGS,
                        32.0,
                        17.0,
                        text(),
                        card_hover(),
                        "Settings",
                    );
                });
            },
        );
        assert!(!out.shapes.is_empty(), "controls produced no shapes");
    }
}
