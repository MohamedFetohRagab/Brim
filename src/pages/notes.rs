use crate::config::Config;
use crate::icons;
use crate::state::{
    days_in_month, local_parts_to_unix, now_unix, unix_to_local_parts, weekday_sun0, Note,
};
use crate::theme;
use eframe::egui;

/// Quick Notes: clean cards in the notch page. Add note /
/// clicking a card opens the editor INSIDE the notes page
/// area itself (1 Jan 2027 user correction: no floating box
/// outside the page) — form on the left, a real calendar
/// picker on the side for day/date/year + hour/minute,
/// presets kept. Notes + reminders persist in notes.json.
pub struct NotesState {
    pub notes: Vec<Note>,
    editor: Option<Editor>,
    /// Cached display order (indices into `notes`) plus the
    /// fingerprint it was computed for, so a frame neither
    /// deep-clones nor re-sorts every note (audit M2). The
    /// fingerprint covers exactly the fields the sort reads
    /// (id, pinned, updated) plus the sort mode; title/body
    /// edits cannot change the order.
    sorted_cache: Vec<usize>,
    sorted_key: u64,
}

struct Editor {
    id: Option<u64>,
    title: String,
    body: String,
    pinned: bool,
    /// Reminder preset minutes; None = off/calendar.
    preset_mins: Option<i64>,
    keep_reminder: Option<i64>,
    /// Calendar picker state.
    cal_year: i64,
    cal_month: u32,
    sel_day: u32,
    hour: u32,
    minute: u32,
    /// True once the user picks a day/time in the calendar.
    calendar_picked: bool,
    /// Picker step: false = calendar (pick day), true = time
    /// picker in the calendar's place (user flow 1 Jan 2027).
    step_time: bool,
    /// True after choosing a reminder preset: the calendar
    /// closes and a reminder summary takes its place (the
    /// calendar is not needed for a preset).
    show_preset_summary: bool,
    focus_title: bool,
    error: String,
    wheel_acc: [f32; 2],
}

impl Default for NotesState {
    fn default() -> Self {
        Self {
            notes: crate::config::NotesStore::load(),
            editor: None,
            sorted_cache: Vec::new(),
            sorted_key: 0,
        }
    }
}

fn editor_base(when_unix: i64) -> Editor {
    let (y, m, d, hh, mm) = unix_to_local_parts(when_unix, crate::win::local_utc_offset_secs());
    Editor {
        id: None,
        title: String::new(),
        body: String::new(),
        pinned: false,
        preset_mins: None,
        keep_reminder: None,
        cal_year: y,
        cal_month: m,
        sel_day: d,
        hour: hh,
        minute: mm,
        calendar_picked: false,
        step_time: false,
        show_preset_summary: false,
        focus_title: true,
        error: String::new(),
        wheel_acc: [0.0, 0.0],
    }
}

impl NotesState {
    pub fn editor_open(&self) -> bool {
        self.editor.is_some()
    }
    fn save(&self) {
        crate::config::NotesStore::save(&self.notes);
    }
    fn open_new(&mut self, cfg: &Config) {
        let mut e = editor_base(now_unix() + 3600);
        if cfg.notes_default_reminder_mins > 0 {
            e.preset_mins = Some(cfg.notes_default_reminder_mins);
            e.show_preset_summary = true;
        }
        self.editor = Some(e);
    }
    fn open_existing(&mut self, idx: usize) {
        let Some(note) = self.notes.get(idx) else {
            return;
        };
        let mut e = editor_base(note.reminder_unix.unwrap_or(now_unix() + 3600));
        e.id = Some(note.id);
        e.title.clone_from(&note.title);
        e.body.clone_from(&note.body);
        e.pinned = note.pinned;
        e.keep_reminder = note.reminder_unix;
        self.editor = Some(e);
    }

    /// Display order for `mode` (same ordering as
    /// `state::notes_sorted_by`): pinned first then newest
    /// (0), newest (1), oldest (2). Indices, cached by a
    /// fingerprint of the sort-relevant fields (audit M2).
    /// Taken out with `mem::take` by the caller so the list
    /// UI can borrow `notes` immutably while iterating.
    fn sorted_indices(&mut self, mode: u32) -> Vec<usize> {
        // FNV-1a over mode + (id, pinned, updated) per note.
        let mut key: u64 = 0xcbf29ce484222325;
        let mut mix = |v: u64| {
            key ^= v;
            key = key.wrapping_mul(0x100000001b3);
        };
        mix(mode as u64);
        mix(self.notes.len() as u64);
        for n in &self.notes {
            mix(n.id);
            mix(n.pinned as u64);
            mix(n.updated_unix as u64);
        }
        if key != self.sorted_key || self.sorted_cache.len() != self.notes.len() {
            let notes = &self.notes;
            let mut order: Vec<usize> = (0..notes.len()).collect();
            order.sort_by(|&a, &b| {
                let (a, b) = (&notes[a], &notes[b]);
                match mode {
                    1 => b.updated_unix.cmp(&a.updated_unix).then(b.id.cmp(&a.id)),
                    2 => a.updated_unix.cmp(&b.updated_unix).then(a.id.cmp(&b.id)),
                    _ => b
                        .pinned
                        .cmp(&a.pinned)
                        .then(b.updated_unix.cmp(&a.updated_unix))
                        .then(b.id.cmp(&a.id)),
                }
            });
            self.sorted_cache = order;
            self.sorted_key = key;
        }
        std::mem::take(&mut self.sorted_cache)
    }
    pub fn take_due(&mut self, now: i64) -> Vec<(u64, String)> {
        let due = crate::state::notes_due(&self.notes, now);
        if due.is_empty() {
            return Vec::new();
        }
        let fired: Vec<(u64, String)> = due
            .iter()
            .map(|n| {
                (
                    n.id,
                    if n.title.trim().is_empty() {
                        "Note reminder".to_string()
                    } else {
                        n.title.clone()
                    },
                )
            })
            .collect();
        for note in self.notes.iter_mut() {
            if due.iter().any(|d| d.id == note.id) {
                note.reminder_unix = None;
            }
        }
        self.save();
        fired
    }
    pub fn snooze(&mut self, id: u64, mins: i64) {
        if let Some(note) = self.notes.iter_mut().find(|n| n.id == id) {
            note.reminder_unix = Some(now_unix() + mins * 60);
            self.save();
        }
    }
}

fn reminder_label(unix: i64) -> String {
    let left = unix - now_unix();
    if left <= 0 {
        "Reminder due".to_string()
    } else if left < 3600 {
        format!("Remind in {}m", (left / 60).max(1))
    } else if left < 86400 {
        format!("Remind in {}h", left / 3600)
    } else {
        format!("Remind in {}d", left / 86400)
    }
}

pub fn notes_accent(cfg: &Config, accent: egui::Color32) -> egui::Color32 {
    if cfg.notes_color_explicit {
        egui::Color32::from_rgb(cfg.notes_color[0], cfg.notes_color[1], cfg.notes_color[2])
    } else {
        accent
    }
}

pub fn ui(ui: &mut egui::Ui, state: &mut NotesState, cfg: &Config, accent: egui::Color32) {
    // Buttons/chips/inputs/editor always follow the global Settings
    // accent (live). notes_color only tints note cards, never controls.
    let card_accent = notes_accent(cfg, accent);
    if state.editor.is_some() {
        editor_inline(ui, state, accent);
        return;
    }
    ui.horizontal(|ui| {
        icons::ui_icon(ui, icons::NOTE, theme::ICON_LG - 1.0, accent);
        ui.add_space(theme::SPACE_XS / 2.0);
        theme::label(ui, theme::title("Notes"));
        if !state.notes.is_empty() {
            theme::label(ui, theme::dim(&format!("· {}", state.notes.len())));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if add_note_button(ui, accent) {
                state.open_new(cfg);
            }
        });
    });
    ui.add_space(theme::SPACE_SM - 2.0);

    if state.notes.is_empty() {
        theme::empty_state(
            ui,
            icons::NOTE,
            "No notes yet",
            "Add a note — title, text, and a reminder if you want one.",
            card_accent,
        );
        return;
    }

    let order = state.sorted_indices(cfg.notes_sort);
    let font = cfg.notes_font_size.clamp(11.0, 17.0);
    let mut open_idx: Option<usize> = None;
    let mut delete_id: Option<u64> = None;
    let mut pin_id: Option<u64> = None;
    egui::ScrollArea::vertical()
        .max_height(ui.available_height())
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);
            for &note_idx in &order {
                let note = &state.notes[note_idx];
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 66.0),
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
                if note.pinned {
                    ui.painter().rect_filled(
                        egui::Rect::from_min_size(rect.min, egui::vec2(3.0, rect.height())),
                        1.5,
                        card_accent,
                    );
                }
                theme::focus_ring(ui.painter(), rect, theme::RADIUS_MEDIUM, &resp, accent);
                // Modern card: rounded-square icon tile.
                ui.painter().rect_filled(
                    egui::Rect::from_center_size(
                        egui::pos2(rect.min.x + 28.0, rect.center().y),
                        egui::vec2(34.0, 34.0),
                    ),
                    11.0,
                    card_accent.gamma_multiply(0.14),
                );
                icons::draw(
                    ui.painter(),
                    egui::pos2(rect.min.x + 28.0, rect.center().y),
                    icons::NOTE,
                    16.5,
                    card_accent,
                );
                let title = if note.title.trim().is_empty() {
                    "Untitled"
                } else {
                    note.title.as_str()
                };
                let sub = note
                    .body
                    .lines()
                    .map(|l| l.trim())
                    .find(|l| !l.is_empty())
                    .unwrap_or("");
                // Reminder shown as its own pill (below), not
                // glued onto the body text.
                let text_rect = egui::Rect::from_min_max(
                    egui::pos2(rect.min.x + 54.0, rect.min.y + 7.0),
                    egui::pos2(rect.max.x - 76.0, rect.max.y - 5.0),
                );
                let mut text_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(text_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                text_ui.add(
                    egui::Label::new(
                        egui::RichText::new(crate::arabic::shape(title))
                            .size(font)
                            .strong()
                            .color(theme::text()),
                    )
                    .truncate()
                    .selectable(false),
                );
                if !sub.is_empty() {
                    text_ui.add(
                        egui::Label::new(
                            egui::RichText::new(crate::arabic::shape(sub))
                                .size((font - 1.0).max(10.0))
                                .color(theme::text_dim()),
                        )
                        .truncate()
                        .selectable(false),
                    );
                }
                if let Some(t) = note.reminder_unix {
                    let label = reminder_label(t);
                    let pill_w = 18.0 + label.len() as f32 * 6.2;
                    // Reminder pill at the FAR RIGHT of the
                    // card (user correction), not beside title.
                    let pill = egui::Rect::from_min_size(
                        egui::pos2(rect.max.x - pill_w - 12.0, rect.max.y - 20.0),
                        egui::vec2(pill_w, 15.0),
                    );
                    ui.painter()
                        .rect_filled(pill, 7.5, card_accent.gamma_multiply(0.16));
                    icons::draw(
                        ui.painter(),
                        egui::pos2(pill.min.x + 9.0, pill.center().y),
                        icons::BELL,
                        10.0,
                        card_accent,
                    );
                    ui.painter().text(
                        egui::pos2(pill.min.x + 17.0, pill.center().y),
                        egui::Align2::LEFT_CENTER,
                        label,
                        egui::FontId::proportional(9.0),
                        card_accent,
                    );
                }
                let pin_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.max.x - 52.0, rect.min.y + 18.0),
                    egui::vec2(28.0, 28.0),
                );
                let pin_resp = theme::pointer(ui.interact(
                    pin_rect,
                    resp.id.with("pin"),
                    egui::Sense::click(),
                ));
                if note.pinned || pin_resp.hovered() {
                    ui.painter().circle_filled(
                        pin_rect.center(),
                        13.0,
                        card_accent.gamma_multiply(0.16),
                    );
                }
                icons::draw(
                    ui.painter(),
                    pin_rect.center(),
                    icons::PIN,
                    16.5,
                    if note.pinned {
                        card_accent
                    } else {
                        theme::text_faint()
                    },
                );
                let trash_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.max.x - 20.0, rect.min.y + 18.0),
                    egui::vec2(28.0, 28.0),
                );
                let trash_resp = theme::pointer(ui.interact(
                    trash_rect,
                    resp.id.with("trash"),
                    egui::Sense::click(),
                ));
                icons::draw(
                    ui.painter(),
                    trash_rect.center(),
                    icons::TRASH,
                    16.5,
                    theme::text_faint().lerp_to_gamma(
                        theme::danger_soft(),
                        if trash_resp.hovered() { 1.0 } else { 0.0 },
                    ),
                );
                if pin_resp.clicked() {
                    pin_id = Some(note.id);
                } else if trash_resp.clicked() {
                    delete_id = Some(note.id);
                } else if resp.clicked() {
                    open_idx = Some(note_idx);
                }
                ui.add_space(6.0);
            }
        });
    if let Some(id) = pin_id {
        if let Some(note) = state.notes.iter_mut().find(|n| n.id == id) {
            note.pinned = !note.pinned;
            state.save();
        }
    }
    if let Some(id) = delete_id {
        state.notes.retain(|n| n.id != id);
        state.save();
    }
    // Put the cached order back for the next frame. Note:
    // pin/delete above may have changed the fingerprint,
    // which the next sorted_indices call detects.
    state.sorted_cache = order;
    if delete_id.is_none() {
        if let Some(idx) = open_idx {
            state.open_existing(idx);
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Editor INSIDE the notes page at the NORMAL notch size
/// (440x256 default -> 404x184 content; never enlarges).
/// Left: modern inputs + preset chips + actions.
/// Right picker, two steps in the SAME place: pick a day on
/// the calendar -> calendar closes -> time picker appears
/// there (user flow, 1 Jan 2027). "Change day" goes back.
/// Editor panel geometry: left and right boxes are
/// exactly equal width (gap between them), full height.
fn editor_panels(available_width: f32) -> (f32, f32, f32) {
    let gap = 10.0;
    let panel_w = ((available_width - gap) / 2.0).max(0.0);
    (panel_w, panel_w, gap)
}

/// Add-note input heights. Sized from the text row itself
/// (see `note_input`), not squeezed under it: the old
/// 25/26px boxes held a ~15-18px row plus double padding
/// (theme shrink + TextEdit's own margin), so the
/// placeholder sat low with almost no bottom padding, and
/// the 2-row body overflowed its box entirely.
const TITLE_INPUT_H: f32 = 29.0;
const BODY_INPUT_H: f32 = 40.0;

/// Notes editor input with the text block vertically
/// centred: equal top/bottom padding for however many
/// rows are actually present (placeholder / one line
/// centred in the body box; two lines centred as a block).
/// The padding is derived from the live font's row height,
/// so it stays centred with Segoe UI on Windows and with
/// egui's bundled font elsewhere. Local to Notes on
/// purpose — the shared theme input keeps its geometry
/// for the other pages.
fn note_input(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    rows: usize,
    accent: egui::Color32,
    height: f32,
) -> egui::Response {
    let font = egui::FontId::proportional(13.0);
    let row_h = ui.fonts(|f| f.row_height(&font));
    // Rows actually present, capped at the box capacity.
    // A long body is certainly full; skip laying it out
    // twice just to learn that.
    let present_rows = if rows <= 1 {
        1
    } else if value.len() > 2000 {
        rows
    } else {
        let job =
            egui::text::LayoutJob::simple(value.clone(), font.clone(), theme::text(), width - 20.0);
        ui.fonts(|f| f.layout_job(job)).rows.len().clamp(1, rows)
    };
    // One padding value for both sides: text top sits
    // pad_y below the box top and the present-rows block
    // ends the same distance above the box bottom
    // (within the 1px of egui's integer margin).
    let pad_y = ((height - present_rows as f32 * row_h) / 2.0)
        .round()
        .clamp(2.0, 16.0) as i8;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    ui.painter().rect_filled(rect, 9.0, theme::card());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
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
        rect.size(),
        edit.hint_text(
            egui::RichText::new(hint)
                .size(13.0)
                .color(theme::text_faint()),
        )
        .font(font)
        .text_color(theme::text())
        .frame(false)
        .margin(egui::Margin::symmetric(10, pad_y))
        .desired_width(width - 20.0),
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
                theme::border()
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

fn editor_inline(ui: &mut egui::Ui, state: &mut NotesState, accent: egui::Color32) {
    let mut close = false;
    let mut save = false;
    let mut delete = false;
    // Equal divs (user correction, 1 Jan 2027): the
    // Reminder-set / calendar / time box on the right is
    // exactly the same size as the form box on the left,
    // so nothing jumps when a preset is chosen.
    let (left_w, panel_w, gap) = editor_panels(ui.available_width());
    let panel_h = ui.available_height();
    let inner_w = left_w - 14.0;
    let editor = state.editor.as_mut().unwrap();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        // LEFT div: title / body / reminder presets /
        // Save + Cancel. Explicit top-down child: a Frame
        // inside horizontal_top inherits the left-to-right
        // layout, which sent every component after the
        // header off-screen to the right (blank editor,
        // 1 Jan 2027 user report).
        let (left_rect, _) =
            ui.allocate_exact_size(egui::vec2(left_w, panel_h), egui::Sense::hover());
        let mut left_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        egui::Frame::new()
            .fill(theme::card())
            .stroke(egui::Stroke::new(1.0_f32, theme::border()))
            .corner_radius(14.0)
            .inner_margin(egui::Margin::symmetric(7, 5))
            .show(&mut left_ui, |ui| {
                ui.set_width(inner_w);
                ui.set_height(panel_h - 10.0);
                // Compact rows so the taller, vertically
                // centred inputs below still end exactly at
                // the panel bottom (default 404x184 content:
                // Save/Cancel bottom = frame inner bottom).
                // Labels only in here besides exact-size
                // custom controls, so dropping egui's label
                // padding/min-height cannot shrink a control.
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.spacing_mut().button_padding.y = 0.0;
                ui.spacing_mut().interact_size.y = 0.0;
                ui.horizontal(|ui| {
                    theme::label(
                        ui,
                        theme::title(if editor.id.is_some() {
                            "Edit note"
                        } else {
                            "New note"
                        }),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if theme::button_selected_h(
                            ui,
                            if editor.pinned { "Pinned" } else { "Pin" },
                            theme::Btn::Ghost,
                            accent,
                            0.0,
                            editor.pinned,
                            20.0,
                        ) {
                            editor.pinned = !editor.pinned;
                        }
                        if editor.id.is_some()
                            && theme::button_h(
                                ui,
                                "Delete",
                                theme::Btn::Destructive,
                                accent,
                                0.0,
                                20.0,
                            )
                        {
                            delete = true;
                        }
                    });
                });
                ui.add_space(2.0);
                let title_resp = note_input(
                    ui,
                    &mut editor.title,
                    "Title",
                    inner_w,
                    1,
                    accent,
                    TITLE_INPUT_H,
                );
                if editor.focus_title {
                    title_resp.request_focus();
                    editor.focus_title = false;
                }
                ui.add_space(4.0);
                note_input(
                    ui,
                    &mut editor.body,
                    "Write your note…",
                    inner_w,
                    2,
                    accent,
                    BODY_INPUT_H,
                );
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    icons::ui_icon(ui, icons::BELL, 13.0, accent);
                    ui.add_space(2.0);
                    theme::label(ui, theme::body("Reminder"));
                    if editor.calendar_picked {
                        theme::label(
                            ui,
                            theme::dim(&format!(
                                "· {} {} · {:02}:{:02}",
                                editor.sel_day,
                                MONTHS[(editor.cal_month - 1) as usize],
                                editor.hour,
                                editor.minute
                            )),
                        );
                    } else if let Some(t) = editor.keep_reminder {
                        theme::label(ui, theme::dim(&format!("· {}", reminder_label(t))));
                    }
                });
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    for (label, mins) in [
                        ("None", None),
                        ("15m", Some(15)),
                        ("1h", Some(60)),
                        ("Tomorrow", Some(24 * 60)),
                    ] {
                        let selected = !editor.calendar_picked
                            && editor.preset_mins == mins
                            && !(mins.is_none() && editor.keep_reminder.is_some());
                        if theme::chip_h(ui, label, selected, accent, 20.0) {
                            editor.preset_mins = mins;
                            editor.keep_reminder = None;
                            editor.calendar_picked = false;
                            editor.step_time = false;
                            // Choosing a preset closes the
                            // calendar: a summary replaces it.
                            // "No reminder" keeps the calendar
                            // available for an exact day.
                            editor.show_preset_summary = mins.is_some();
                            editor.error.clear();
                        }
                    }
                });
                if !editor.error.is_empty() {
                    ui.add_space(6.0);
                    theme::label(
                        ui,
                        egui::RichText::new(editor.error.clone())
                            .size(theme::TYPE_DIM)
                            .color(theme::danger_soft()),
                    );
                }
                // Pin Save/Cancel to the bottom of the left div,
                // split exactly half / half.
                let spacer = (ui.available_height() - 26.0).max(2.0);
                ui.add_space(spacer);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let half = (inner_w - 8.0) / 2.0;
                    if theme::button_h(ui, "Cancel", theme::Btn::Secondary, accent, half, 26.0) {
                        close = true;
                    }
                    if theme::button_h(ui, "Save note", theme::Btn::Primary, accent, half, 26.0) {
                        save = true;
                    }
                });
            });
        // RIGHT div: exactly the left div's size. Calendar
        // -> time wheel, or
        // the preset summary when a preset was chosen.
        ui.vertical(|ui| {
            ui.set_width(panel_w);
            ui.set_height(panel_h);
            if editor.show_preset_summary && editor.preset_mins.is_some() {
                preset_summary_ui(ui, editor, accent, panel_w, panel_h);
            } else if editor.step_time {
                time_picker_ui(ui, editor, accent, panel_w, panel_h);
            } else {
                calendar_ui(ui, editor, accent, panel_w, panel_h);
            }
        });
    });

    if delete {
        if let Some(id) = state.editor.as_ref().and_then(|e| e.id) {
            state.notes.retain(|n| n.id != id);
            state.save();
        }
        state.editor = None;
        return;
    }
    if close {
        state.editor = None;
        return;
    }
    if save {
        let editor = state.editor.as_mut().unwrap();
        let reminder = if editor.calendar_picked {
            let t = local_parts_to_unix(
                editor.cal_year,
                editor.cal_month,
                editor.sel_day,
                editor.hour,
                editor.minute,
                crate::win::local_utc_offset_secs(),
            );
            if t <= now_unix() {
                editor.error = "Pick a future day & time".to_string();
                return;
            }
            Some(t)
        } else {
            editor
                .preset_mins
                .map(|m| now_unix() + m * 60)
                .or(editor.keep_reminder)
        };
        if editor.title.trim().is_empty() && editor.body.trim().is_empty() {
            editor.error = "Write a title or some text first".to_string();
            return;
        }
        let now = now_unix();
        match editor.id {
            Some(id) => {
                if let Some(note) = state.notes.iter_mut().find(|n| n.id == id) {
                    note.title = editor.title.trim().to_string();
                    note.body = editor.body.clone();
                    note.pinned = editor.pinned;
                    note.reminder_unix = reminder;
                    note.updated_unix = now;
                }
            }
            None => {
                let id = state.notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
                state.notes.insert(
                    0,
                    Note {
                        id,
                        title: editor.title.trim().to_string(),
                        body: editor.body.clone(),
                        pinned: editor.pinned,
                        reminder_unix: reminder,
                        updated_unix: now,
                    },
                );
                state.notes.truncate(200);
            }
        }
        state.save();
        state.editor = None;
    }
}

/// Right div after a reminder preset is chosen: the calendar
/// is closed (not needed) and this summary replaces it, with
/// a way back to picking an exact day & time.
fn preset_summary_ui(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    accent: egui::Color32,
    width: f32,
    height: f32,
) {
    let mins = editor.preset_mins.unwrap_or(0);
    let when = now_unix() + mins * 60;
    let (_, mo, d, hh, mm) = unix_to_local_parts(when, crate::win::local_utc_offset_secs());
    let preset_label = match mins {
        15 => "In 15 minutes".to_string(),
        60 => "In 1 hour".to_string(),
        1440 => "Tomorrow".to_string(),
        m if m % 60 == 0 => format!("In {} hours", m / 60),
        m => format!("In {} minutes", m),
    };
    picker_card(ui, width, height, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(6.0);
            let (rect, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, 18.0, accent.gamma_multiply(0.16));
            icons::draw(ui.painter(), rect.center(), icons::BELL, 26.0, accent);
            ui.add_space(6.0);
            theme::label(ui, theme::section("Reminder set"));
            ui.add_space(6.0);
            theme::label(
                ui,
                egui::RichText::new(preset_label)
                    .size(17.0)
                    .strong()
                    .color(accent),
            );
            ui.add_space(4.0);
            theme::label(
                ui,
                theme::dim(&format!(
                    "{} {} · {:02}:{:02}",
                    d,
                    MONTHS[(mo - 1) as usize],
                    hh,
                    mm
                )),
            );
        });
        let spacer = (ui.available_height() - 28.0).max(2.0);
        ui.add_space(spacer);
        if theme::button_h(
            ui,
            "Pick exact day & time",
            theme::Btn::Secondary,
            accent,
            width - 16.0,
            28.0,
        ) {
            editor.show_preset_summary = false;
            editor.step_time = false;
            editor.error.clear();
        }
    });
}

fn picker_card(ui: &mut egui::Ui, width: f32, height: f32, add: impl FnOnce(&mut egui::Ui)) {
    // Explicit top-down child, same reason as the editor's
    // left div: never inherit a horizontal layout.
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    egui::Frame::new()
        .fill(theme::card())
        .stroke(egui::Stroke::new(1.0_f32, theme::border()))
        .corner_radius(14.0)
        .inner_margin(egui::Margin::same(8))
        .show(&mut child, |ui| {
            ui.set_width(width - 16.0);
            ui.set_height(height - 16.0);
            add(ui);
        });
}

fn calendar_ui(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    accent: egui::Color32,
    width: f32,
    height: f32,
) {
    picker_card(ui, width, height, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|ui| {
            if theme::button_h(ui, "‹", theme::Btn::Ghost, accent, 22.0, 22.0) {
                editor.cal_month = if editor.cal_month == 1 {
                    editor.cal_year -= 1;
                    12
                } else {
                    editor.cal_month - 1
                };
                editor.sel_day = editor
                    .sel_day
                    .min(days_in_month(editor.cal_year, editor.cal_month));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::button_h(ui, "›", theme::Btn::Ghost, accent, 22.0, 22.0) {
                    editor.cal_month = if editor.cal_month == 12 {
                        editor.cal_year += 1;
                        1
                    } else {
                        editor.cal_month + 1
                    };
                    editor.sel_day = editor
                        .sel_day
                        .min(days_in_month(editor.cal_year, editor.cal_month));
                }
                theme::label(
                    ui,
                    egui::RichText::new(format!(
                        "{} {}",
                        MONTHS[(editor.cal_month - 1) as usize],
                        editor.cal_year
                    ))
                    .size(12.0)
                    .strong()
                    .color(theme::text()),
                );
            });
        });
        ui.add_space(2.0);
        let cell = (width - 16.0) / 7.0;
        let cell_h = 16.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for d in ["S", "M", "T", "W", "T", "F", "S"] {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(cell, 12.0), egui::Sense::hover());
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    d,
                    egui::FontId::proportional(9.0),
                    theme::text_faint(),
                );
            }
        });
        let first_wd = weekday_sun0(editor.cal_year, editor.cal_month, 1);
        let dim = days_in_month(editor.cal_year, editor.cal_month);
        let (ty, tm, td, _, _) =
            unix_to_local_parts(now_unix(), crate::win::local_utc_offset_secs());
        let mut day = 1u32;
        for week in 0..6 {
            if day > dim {
                break;
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.spacing_mut().item_spacing.y = 0.0;
                for wd in 0..7 {
                    if (week == 0 && wd < first_wd) || day > dim {
                        ui.allocate_exact_size(egui::vec2(cell, cell_h), egui::Sense::hover());
                        continue;
                    }
                    let this = day;
                    day += 1;
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(cell, cell_h), egui::Sense::click());
                    let resp = theme::pointer(resp);
                    let (hover, _) = theme::interaction(ui, &resp);
                    let selected = editor.calendar_picked && editor.sel_day == this;
                    let is_today = (editor.cal_year, editor.cal_month, this) == (ty, tm, td);
                    let r = rect.shrink2(egui::vec2(1.5, 0.5));
                    if selected {
                        ui.painter().rect_filled(r, 8.0, accent);
                    } else if hover > 0.01 {
                        ui.painter()
                            .rect_filled(r, 8.0, theme::card_hover().gamma_multiply(hover));
                    }
                    if is_today && !selected {
                        ui.painter().rect_stroke(
                            r,
                            8.0,
                            egui::Stroke::new(1.0_f32, accent),
                            egui::StrokeKind::Inside,
                        );
                    }
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        this.to_string(),
                        egui::FontId::proportional(11.0),
                        if selected {
                            theme::on_accent(accent)
                        } else {
                            theme::text()
                        },
                    );
                    if resp.clicked() {
                        // Day picked: calendar closes, time
                        // picker takes its place.
                        editor.sel_day = this;
                        editor.calendar_picked = true;
                        editor.step_time = true;
                        editor.show_preset_summary = false;
                        editor.preset_mins = None;
                        editor.keep_reminder = None;
                        editor.error.clear();
                    }
                }
            });
        }
    });
}

fn time_picker_ui(
    ui: &mut egui::Ui,
    editor: &mut Editor,
    accent: egui::Color32,
    width: f32,
    height: f32,
) {
    picker_card(ui, width, height, |ui| {
        // Change day at the TOP (user request).
        ui.horizontal(|ui| {
            if theme::button_h(ui, "‹  Change day", theme::Btn::Ghost, accent, 0.0, 22.0) {
                editor.step_time = false;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                theme::label(
                    ui,
                    theme::dim(&format!(
                        "{} {}",
                        editor.sel_day,
                        MONTHS[(editor.cal_month - 1) as usize]
                    )),
                );
            });
        });
        ui.add_space(4.0);
        // Scroll-wheel columns (hour : minute), like phone
        // time pickers. Scroll or drag a column, or tap a value.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let col_w = (width - 16.0 - 8.0 - 18.0) / 2.0;
            wheel_column(
                ui,
                &mut editor.hour,
                23,
                1,
                &mut editor.wheel_acc[0],
                accent,
                col_w,
            );
            let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 100.0), egui::Sense::hover());
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                ":",
                egui::FontId::proportional(22.0),
                theme::text_dim(),
            );
            wheel_column(
                ui,
                &mut editor.minute,
                59,
                1,
                &mut editor.wheel_acc[1],
                accent,
                col_w,
            );
        });
        ui.add_space(8.0);
        theme::label(
            ui,
            egui::RichText::new(format!(
                "Reminder: {} {} · {:02}:{:02}",
                editor.sel_day,
                MONTHS[(editor.cal_month - 1) as usize],
                editor.hour,
                editor.minute
            ))
            .size(theme::TYPE_DIM)
            .color(accent),
        );
    });
}

/// One wheel column: 5 visible values, centre = selected in
/// an accent pill, neighbours fade. Mouse wheel / drag /
/// click all move it; wraps around.
fn wheel_column(
    ui: &mut egui::Ui,
    value: &mut u32,
    max: u32,
    step: u32,
    acc: &mut f32,
    accent: egui::Color32,
    width: f32,
) {
    let row_h = 20.0;
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2(width, row_h * 5.0),
        egui::Sense::click_and_drag(),
    );
    let resp = theme::pointer(resp);
    let count = max + 1;
    let mut delta_steps: i64 = 0;
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        *acc += scroll;
        while *acc >= 24.0 {
            delta_steps -= 1;
            *acc -= 24.0;
        }
        while *acc <= -24.0 {
            delta_steps += 1;
            *acc += 24.0;
        }
    }
    if resp.dragged() {
        *acc += resp.drag_delta().y;
        while *acc >= row_h {
            delta_steps -= 1;
            *acc -= row_h;
        }
        while *acc <= -row_h {
            delta_steps += 1;
            *acc += row_h;
        }
    }
    if delta_steps != 0 {
        let v = (*value as i64 + delta_steps * step as i64).rem_euclid(count as i64);
        *value = v as u32;
    }
    // Centre selection pill.
    let centre = egui::Rect::from_center_size(rect.center(), egui::vec2(width, row_h));
    ui.painter().rect_filled(centre, 10.0, accent);
    for offset in -2i64..=2 {
        let v = (*value as i64 + offset * step as i64).rem_euclid(count as i64) as u32;
        let row = egui::Rect::from_center_size(
            egui::pos2(rect.center().x, rect.center().y + offset as f32 * row_h),
            egui::vec2(width, row_h),
        );
        let (size, color) = match offset {
            0 => (16.0, theme::on_accent(accent)),
            1 | -1 => (13.0, theme::text_dim()),
            _ => (11.0, theme::text_faint()),
        };
        ui.painter().text(
            row.center(),
            egui::Align2::CENTER_CENTER,
            format!("{:02}", v),
            egui::FontId::proportional(size),
            color,
        );
        if offset != 0
            && resp.clicked()
            && resp
                .interact_pointer_pos()
                .is_some_and(|pos| row.contains(pos))
        {
            *value = v;
        }
    }
    theme::focus_ring(ui.painter(), centre, 10.0, &resp, accent);
}

/// Modern Add-note pill: accent circle with a drawn plus +
/// label, hover lift. (The old "+  Add note" text button
/// looked cheap — user request.)
fn add_note_button(ui: &mut egui::Ui, accent: egui::Color32) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(118.0, 34.0), egui::Sense::click());
    let resp = theme::pointer(resp);
    let (hover, press) = theme::interaction(ui, &resp);
    let draw = rect.shrink(press * 0.5);
    ui.painter()
        .rect_filled(draw, 17.0, accent.gamma_multiply(0.92 + hover * 0.08));
    let c = egui::pos2(draw.min.x + 19.0, draw.center().y);
    let fg = theme::on_accent(accent);
    ui.painter().circle_filled(c, 10.0, fg.gamma_multiply(0.22));
    let s = egui::Stroke::new(2.0_f32, fg);
    ui.painter()
        .line_segment([c - egui::vec2(4.5, 0.0), c + egui::vec2(4.5, 0.0)], s);
    ui.painter()
        .line_segment([c - egui::vec2(0.0, 4.5), c + egui::vec2(0.0, 4.5)], s);
    ui.painter().text(
        egui::pos2(draw.min.x + 36.0, draw.center().y),
        egui::Align2::LEFT_CENTER,
        "Add note",
        egui::FontId::proportional(13.0),
        fg,
    );
    theme::focus_ring(ui.painter(), rect, 17.0, &resp, accent);
    resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression (1 Jan 2027, user: notes page blank,
    /// components missing): the editor Frame inside
    /// horizontal_top inherited left-to-right layout, so
    /// title/body/chips/Save/calendar rendered hundreds
    /// of px right of the notch. Every text must land
    /// inside the exact default content rect (440x256
    /// notch -> 404x184), the key controls must exist,
    /// and both input placeholders must sit vertically
    /// centred in their boxes (equal top/bottom padding;
    /// 2 Jan 2027 user report: text sat too low).
    #[test]
    fn editor_components_inside_notch() {
        let ctx = egui::Context::default();
        let cfg = Config::default();
        let mut state = NotesState {
            notes: vec![],
            editor: None,
            sorted_cache: Vec::new(),
            sorted_key: 0,
        };
        state.open_new(&cfg);
        let mut texts: Vec<(egui::Pos2, egui::Vec2, String)> = Vec::new();
        let mut rects: Vec<egui::Rect> = Vec::new();
        for _ in 0..3 {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(404.0, 184.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.set_max_size(egui::vec2(404.0, 184.0));
                            super::ui(ui, &mut state, &cfg, egui::Color32::from_rgb(59, 130, 246));
                        });
                },
            );
            texts = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.pos, t.galley.size(), t.galley.text().to_string()))
                    }
                    _ => None,
                })
                .collect();
            rects = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Rect(r) => Some(r.rect),
                    _ => None,
                })
                .collect();
        }
        for (pos, _, text) in &texts {
            assert!(
                pos.x >= -1.0 && pos.x <= 404.0 && pos.y >= -1.0 && pos.y <= 184.0,
                "text {text:?} outside notch at {pos:?}"
            );
        }
        for want in [
            "New note",
            "Title",
            "Write your note…",
            "Save note",
            "Cancel",
        ] {
            assert!(
                texts.iter().any(|(_, _, t)| t == want),
                "missing {want:?} in {texts:?}"
            );
        }
        // Input boxes are the 183-wide rects at the input
        // heights; each placeholder's top padding must
        // match its bottom padding (centred, not low).
        for (hint, height) in [("Title", TITLE_INPUT_H), ("Write your note…", BODY_INPUT_H)] {
            let (pos, size, _) = texts.iter().find(|(_, _, t)| t == hint).unwrap();
            let rect = rects
                .iter()
                .find(|r| (r.width() - 183.0).abs() < 0.5 && (r.height() - height).abs() < 0.5)
                .unwrap_or_else(|| panic!("no {height}px input rect for {hint:?} in {rects:?}"));
            let pad_top = pos.y - rect.min.y;
            let pad_bottom = rect.max.y - (pos.y + size.y);
            assert!(
                pad_top > 2.0 && (pad_top - pad_bottom).abs() <= 1.5,
                "{hint:?} not centred in {rect:?}: pad_top {pad_top}, pad_bottom {pad_bottom}"
            );
        }
    }

    #[test]
    fn editor_panels_are_exactly_equal() {
        for width in [404.0, 360.0, 560.0] {
            let (left, right, gap) = editor_panels(width);
            assert_eq!(left, right, "width {width}");
            assert!((left + right + gap - width).abs() < 0.01);
        }
    }

    #[test]
    fn sorted_indices_match_state_sort_and_cache() {
        let mk = |id, pinned, updated_unix| Note {
            id,
            title: format!("n{id}"),
            body: String::new(),
            pinned,
            reminder_unix: None,
            updated_unix,
        };
        let mut state = NotesState {
            notes: vec![mk(1, false, 100), mk(2, true, 50), mk(3, false, 200)],
            editor: None,
            sorted_cache: Vec::new(),
            sorted_key: 0,
        };
        for mode in [0, 1, 2] {
            let order = state.sorted_indices(mode);
            let got: Vec<u64> = order.iter().map(|&i| state.notes[i].id).collect();
            let want: Vec<u64> = crate::state::notes_sorted_by(&state.notes, mode)
                .iter()
                .map(|n| n.id)
                .collect();
            assert_eq!(got, want, "mode {mode}");
            state.sorted_cache = order;
        }
        // Pinning changes the fingerprint -> order recomputed.
        state.notes[0].pinned = true;
        let order = state.sorted_indices(0);
        assert_eq!(state.notes[order[0]].id, 1);
    }
}
