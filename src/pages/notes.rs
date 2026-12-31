use crate::config::Config;
use crate::icons;
use crate::state::{
    days_in_month, local_parts_to_unix, notes_sorted_by, now_unix, unix_to_local_parts,
    weekday_sun0, Note,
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
    error: String,
}

impl Default for NotesState {
    fn default() -> Self {
        Self {
            notes: crate::config::NotesStore::load(),
            editor: None,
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
        error: String::new(),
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
        }
        self.editor = Some(e);
    }
    fn open_existing(&mut self, note: &Note) {
        let mut e = editor_base(note.reminder_unix.unwrap_or(now_unix() + 3600));
        e.id = Some(note.id);
        e.title = note.title.clone();
        e.body = note.body.clone();
        e.pinned = note.pinned;
        e.keep_reminder = note.reminder_unix;
        self.editor = Some(e);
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
    let accent = notes_accent(cfg, accent);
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
            let (rect, resp) =
                ui.allocate_exact_size(egui::vec2(104.0, 28.0), egui::Sense::click());
            let resp = theme::pointer(resp);
            let (hover, press) = theme::interaction(ui, &resp);
            theme::surface(
                ui.painter(),
                rect,
                theme::RADIUS_MEDIUM,
                accent.gamma_multiply(0.85 + hover * 0.15 - press * 0.06),
                hover,
                press,
            );
            theme::focus_ring(ui.painter(), rect, theme::RADIUS_MEDIUM, &resp, accent);
            icons::draw(
                ui.painter(),
                egui::pos2(rect.min.x + 17.0, rect.center().y),
                icons::PLUS,
                13.0,
                theme::on_accent(accent),
            );
            ui.painter().text(
                egui::pos2(rect.min.x + 28.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                "Add note",
                egui::FontId::proportional(theme::TYPE_LABEL),
                theme::on_accent(accent),
            );
            if resp.clicked() {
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
            accent,
        );
        return;
    }

    let notes = notes_sorted_by(&state.notes, cfg.notes_sort);
    let font = cfg.notes_font_size.clamp(11.0, 17.0);
    let mut open_id: Option<u64> = None;
    let mut delete_id: Option<u64> = None;
    let mut pin_id: Option<u64> = None;
    egui::ScrollArea::vertical()
        .max_height(ui.available_height())
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);
            for note in &notes {
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 58.0),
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
                        accent,
                    );
                }
                theme::focus_ring(ui.painter(), rect, theme::RADIUS_MEDIUM, &resp, accent);
                ui.painter().circle_filled(
                    egui::pos2(rect.min.x + 28.0, rect.center().y),
                    16.0,
                    accent.gamma_multiply(0.14),
                );
                icons::draw(
                    ui.painter(),
                    egui::pos2(rect.min.x + 28.0, rect.center().y),
                    icons::NOTE,
                    16.5,
                    accent,
                );
                let title = if note.title.trim().is_empty() {
                    "Untitled".to_string()
                } else {
                    note.title.clone()
                };
                let mut sub = note
                    .body
                    .lines()
                    .map(|l| l.trim())
                    .filter(|l| !l.is_empty())
                    .take(1)
                    .collect::<Vec<_>>()
                    .join(" ");
                if let Some(t) = note.reminder_unix {
                    if !sub.is_empty() {
                        sub.push_str("  ·  ");
                    }
                    sub.push_str(&reminder_label(t));
                }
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
                        egui::RichText::new(crate::arabic::shape(&title))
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
                            egui::RichText::new(crate::arabic::shape(&sub))
                                .size((font - 1.0).max(10.0))
                                .color(theme::text_dim()),
                        )
                        .truncate()
                        .selectable(false),
                    );
                }
                let pin_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.max.x - 52.0, rect.center().y),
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
                        accent.gamma_multiply(0.16),
                    );
                }
                icons::draw(
                    ui.painter(),
                    pin_rect.center(),
                    icons::PIN,
                    16.5,
                    if note.pinned {
                        accent
                    } else {
                        theme::text_faint()
                    },
                );
                let trash_rect = egui::Rect::from_center_size(
                    egui::pos2(rect.max.x - 20.0, rect.center().y),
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
                    open_id = Some(note.id);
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
    if let Some(id) = open_id {
        if let Some(note) = state.notes.iter().find(|n| n.id == id).cloned() {
            state.open_existing(&note);
        }
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// Editor INSIDE the notes page: form left, calendar right.
/// Fits the expanded notch page area; scrolls if the user
/// shrank the notch height in Settings.
fn editor_inline(ui: &mut egui::Ui, state: &mut NotesState, accent: egui::Color32) {
    let mut close = false;
    let mut save = false;
    let mut delete = false;
    egui::ScrollArea::vertical()
        .max_height(ui.available_height())
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 6.0);
            let editor = state.editor.as_mut().unwrap();
            ui.horizontal_top(|ui| {
                // Left: title/body/presets/actions.
                ui.vertical(|ui| {
                    ui.set_width(228.0);
                    ui.horizontal(|ui| {
                        icons::ui_icon(ui, icons::NOTE, 16.0, accent);
                        theme::label(
                            ui,
                            theme::title(if editor.id.is_some() {
                                "Edit note"
                            } else {
                                "New note"
                            }),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(egui::Button::new(
                                    egui::RichText::new(if editor.pinned {
                                        "Pinned"
                                    } else {
                                        "Pin"
                                    })
                                    .size(11.0)
                                    .color(if editor.pinned {
                                        accent
                                    } else {
                                        theme::text_dim()
                                    }),
                                ))
                                .clicked()
                            {
                                editor.pinned = !editor.pinned;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut editor.title)
                            .hint_text("Title")
                            .font(egui::FontId::proportional(14.0))
                            .desired_width(228.0),
                    );
                    ui.add_space(6.0);
                    ui.add(
                        egui::TextEdit::multiline(&mut editor.body)
                            .hint_text("Write your note…")
                            .desired_rows(3)
                            .desired_width(228.0),
                    );
                    ui.add_space(7.0);
                    ui.horizontal(|ui| {
                        icons::ui_icon(ui, icons::BELL, 13.0, accent);
                        theme::label(ui, theme::body("Remind me"));
                    });
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for (label, mins) in [
                            ("Off", None),
                            ("15m", Some(15)),
                            ("1h", Some(60)),
                            ("3h", Some(180)),
                            ("Tomorrow", Some(24 * 60)),
                        ] {
                            let selected = !editor.calendar_picked
                                && editor.preset_mins == mins
                                && !(mins.is_none() && editor.keep_reminder.is_some());
                            if ui
                                .add(
                                    egui::Button::new(egui::RichText::new(label).size(11.0))
                                        .selected(selected),
                                )
                                .clicked()
                            {
                                editor.preset_mins = mins;
                                editor.keep_reminder = None;
                                editor.calendar_picked = false;
                                editor.error.clear();
                            }
                        }
                    });
                    if let Some(t) = editor.keep_reminder {
                        ui.add_space(3.0);
                        theme::label(ui, theme::dim(&reminder_label(t)));
                    }
                    if editor.calendar_picked {
                        ui.add_space(3.0);
                        theme::label(
                            ui,
                            theme::dim(&format!(
                                "{} {} {} · {:02}:{:02}",
                                editor.sel_day,
                                MONTHS[(editor.cal_month - 1) as usize],
                                editor.cal_year,
                                editor.hour,
                                editor.minute
                            )),
                        );
                    }
                    if !editor.error.is_empty() {
                        ui.add_space(3.0);
                        theme::label(
                            ui,
                            egui::RichText::new(editor.error.clone())
                                .size(theme::TYPE_DIM)
                                .color(theme::danger_soft()),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if editor.id.is_some()
                            && ui
                                .add(egui::Button::new(
                                    egui::RichText::new("Delete")
                                        .size(11.0)
                                        .color(theme::danger_soft()),
                                ))
                                .clicked()
                        {
                            delete = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Save")
                                            .strong()
                                            .color(theme::on_accent(accent)),
                                    )
                                    .fill(accent),
                                )
                                .clicked()
                            {
                                save = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                });
                ui.add_space(10.0);
                // Right: calendar picker.
                ui.vertical(|ui| {
                    ui.set_width(158.0);
                    calendar_ui(ui, editor, accent);
                });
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

fn calendar_ui(ui: &mut egui::Ui, editor: &mut Editor, accent: egui::Color32) {
    // Month/year header with prev/next.
    ui.horizontal(|ui| {
        if ui.small_button("‹").clicked() {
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
            if ui.small_button("›").clicked() {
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
    ui.add_space(4.0);
    // Weekday header + day grid (22px cells).
    let cell = 22.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for d in ["S", "M", "T", "W", "T", "F", "S"] {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(cell, 14.0), egui::Sense::hover());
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
    let (ty, tm, td, _, _) = unix_to_local_parts(now_unix(), crate::win::local_utc_offset_secs());
    let mut day = 1u32;
    for _week in 0..6 {
        if day > dim {
            break;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for wd in 0..7 {
                if (_week == 0 && wd < first_wd) || day > dim {
                    ui.allocate_exact_size(egui::vec2(cell, cell), egui::Sense::hover());
                    continue;
                }
                let this = day;
                day += 1;
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(cell, cell), egui::Sense::click());
                let resp = theme::pointer(resp);
                let selected = editor.calendar_picked && editor.sel_day == this;
                let is_today = (editor.cal_year, editor.cal_month, this) == (ty, tm, td);
                if selected {
                    ui.painter().circle_filled(rect.center(), 10.0, accent);
                } else if resp.hovered() {
                    ui.painter()
                        .circle_filled(rect.center(), 10.0, theme::card_hover());
                }
                if is_today && !selected {
                    ui.painter().circle_stroke(
                        rect.center(),
                        10.0,
                        egui::Stroke::new(1.0_f32, accent),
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
                    editor.sel_day = this;
                    editor.calendar_picked = true;
                    editor.preset_mins = None;
                    editor.keep_reminder = None;
                    editor.error.clear();
                }
            }
        });
    }
    ui.add_space(6.0);
    // Hour : minute steppers.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        if time_stepper(ui, &mut editor.hour, 23) {
            editor.calendar_picked = true;
            editor.preset_mins = None;
            editor.keep_reminder = None;
        }
        theme::label(ui, theme::body(":"));
        if time_stepper(ui, &mut editor.minute, 59) {
            editor.calendar_picked = true;
            editor.preset_mins = None;
            editor.keep_reminder = None;
        }
    });
}

fn time_stepper(ui: &mut egui::Ui, value: &mut u32, max: u32) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        if ui.small_button("+").clicked() {
            *value = if *value >= max { 0 } else { *value + 1 };
            changed = true;
        }
        let (rect, _) = ui.allocate_exact_size(egui::vec2(30.0, 18.0), egui::Sense::hover());
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            format!("{:02}", value),
            egui::FontId::proportional(13.0),
            theme::text(),
        );
        if ui.small_button("−").clicked() {
            *value = if *value == 0 { max } else { *value - 1 };
            changed = true;
        }
    });
    changed
}
