//! Capsule page: overview / create-preview / restore UI,
//! matching the approved previews (440x268 notch, content
//! 404x178, clear gap above nav). Capture and restore run
//! on background threads; this page only renders state.

use crate::capsule::*;
use crate::config::Config;
use crate::icons;
use crate::theme;
use crate::win::capsule::{capture_desktop, spawn_restore, CaptureResult, RestoreEvent};
use eframe::egui;
use std::collections::HashSet;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum View {
    Overview,
    Create,
    Detail,
    RestoreConfig,
    Restoring,
    Report,
}

pub struct CapsuleState {
    store: CapsuleStore,
    view: View,
    selected: Option<String>,
    mode: RestoreMode,
    selected_apps: HashSet<String>,
    // Create draft
    draft_name: String,
    draft: Option<Capsule>,
    excluded: HashSet<String>,
    chrome_partial: bool,
    update_id: Option<String>,
    capture_rx: Option<Receiver<CaptureResult>>,
    capturing: bool,
    // Restore
    steps: Vec<RestoreStep>,
    report: Option<RestoreReport>,
    restore_rx: Option<Receiver<RestoreEvent>>,
    cancel: Option<Arc<AtomicBool>>,
    // Inline rename / delete confirm / clean confirm / consent
    rename_text: Option<String>,
    rename_focus: bool,
    confirm_delete: bool,
    confirm_clean: bool,
    show_consent: bool,
    status: String,
}

impl Default for CapsuleState {
    fn default() -> Self {
        Self {
            store: CapsuleStore::load(),
            view: View::Overview,
            selected: None,
            mode: RestoreMode::All,
            selected_apps: HashSet::new(),
            draft_name: String::new(),
            draft: None,
            excluded: HashSet::new(),
            chrome_partial: false,
            update_id: None,
            capture_rx: None,
            capturing: false,
            steps: Vec::new(),
            report: None,
            restore_rx: None,
            cancel: None,
            rename_text: None,
            rename_focus: false,
            confirm_delete: false,
            confirm_clean: false,
            show_consent: false,
            status: String::new(),
        }
    }
}

impl CapsuleState {
    pub fn editor_open(&self) -> bool {
        self.view == View::Create || self.rename_text.is_some()
    }
    fn selected_capsule(&self) -> Option<&Capsule> {
        self.selected
            .as_ref()
            .and_then(|id| self.store.capsules.iter().find(|c| &c.id == id))
    }
    fn start_capture(&mut self, chrome_enabled: bool, update_id: Option<String>) {
        let (tx, rx) = sync_channel(1);
        self.capture_rx = Some(rx);
        self.capturing = true;
        self.update_id = update_id;
        self.view = View::Create;
        self.draft = None;
        self.excluded.clear();
        std::thread::spawn(move || {
            let _ = tx.send(capture_desktop(chrome_enabled));
        });
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.capture_rx {
            if let Ok(result) = rx.try_recv() {
                self.capturing = false;
                self.capture_rx = None;
                self.chrome_partial = result.chrome_partial;
                let now = crate::state::now_unix();
                if self.draft_name.is_empty() {
                    self.draft_name = "My Capsule".into();
                }
                self.draft = Some(Capsule {
                    id: self.update_id.clone().unwrap_or_else(|| new_id("cap")),
                    name: self.draft_name.clone(),
                    description: String::new(),
                    schema_version: SCHEMA_VERSION,
                    created_unix: now,
                    updated_unix: now,
                    apps: result.apps,
                    browser_sessions: result.browser_sessions,
                });
            }
        }
        if let Some(rx) = self.restore_rx.take() {
            let mut finished = false;
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    RestoreEvent::Step(i, state, label) => {
                        if let Some(s) = self.steps.get_mut(i) {
                            s.state = state;
                            if !label.is_empty() {
                                s.label = label;
                            }
                        }
                    }
                    RestoreEvent::Done(report) => {
                        self.report = Some(report);
                        self.view = View::Report;
                        finished = true;
                        self.cancel = None;
                    }
                }
            }
            if !finished {
                self.restore_rx = Some(rx);
            }
        }
    }
    fn save_draft(&mut self) {
        let Some(mut draft) = self.draft.take() else {
            return;
        };
        draft.name = if self.draft_name.trim().is_empty() {
            "Capsule".into()
        } else {
            self.draft_name.trim().to_string()
        };
        // Apply exclusions.
        draft
            .apps
            .retain(|a| !self.excluded.contains(&format!("app:{}", a.id)));
        for app in &mut draft.apps {
            let app_id = app.id.clone();
            let mut i = 0;
            app.windows.retain(|_| {
                let keep = !self.excluded.contains(&format!("win:{app_id}:{i}"));
                i += 1;
                keep
            });
            app.files
                .retain(|f| !self.excluded.contains(&format!("file:{}", f.path)));
        }
        for session in &mut draft.browser_sessions {
            for w in &mut session.windows {
                w.tabs
                    .retain(|t| !self.excluded.contains(&format!("tab:{}", t.url)));
            }
            session
                .windows
                .retain(|w| !w.tabs.is_empty() || w.window.is_some());
        }
        draft.updated_unix = crate::state::now_unix();
        sanitize(&mut draft);
        if let Some(existing) = self
            .store
            .capsules
            .iter_mut()
            .find(|c| Some(&c.id) == self.update_id.as_ref())
        {
            draft.created_unix = existing.created_unix;
            *existing = draft;
        } else if self.store.capsules.len() < MAX_CAPSULES {
            self.store.capsules.insert(0, draft);
        } else {
            self.status = "Capsule limit reached (50). Delete one first.".into();
        }
        self.store.save();
        self.update_id = None;
        self.view = View::Overview;
    }
    fn start_restore(&mut self, chrome_enabled: bool) {
        let Some(capsule) = self.selected_capsule().cloned() else {
            return;
        };
        let mut steps = Vec::new();
        if self.mode == RestoreMode::Clean {
            steps.push(RestoreStep {
                label: "Closing current windows".into(),
                state: StepState::Pending,
            });
        }
        for app in &capsule.apps {
            steps.push(RestoreStep {
                label: app.app_name.clone(),
                state: StepState::Pending,
            });
        }
        for s in &capsule.browser_sessions {
            steps.push(RestoreStep {
                label: format!("{} tabs", s.browser),
                state: StepState::Pending,
            });
        }
        self.steps = steps;
        let (tx, rx) = sync_channel(64);
        self.restore_rx = Some(rx);
        self.cancel = Some(spawn_restore(
            capsule,
            self.mode,
            self.selected_apps.iter().cloned().collect(),
            chrome_enabled,
            tx,
        ));
        self.view = View::Restoring;
    }
}

fn relative_time(unix: i64) -> String {
    let diff = crate::state::now_unix() - unix;
    if diff < 60 {
        "just now".into()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86400)
    }
}

/// Returns true when config changed (chrome consent toggle).
pub fn ui(
    ui: &mut egui::Ui,
    state: &mut CapsuleState,
    cfg: &mut Config,
    accent: egui::Color32,
) -> bool {
    state.poll();
    if state.capturing || state.view == View::Restoring {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(120));
    }
    let mut cfg_changed = false;
    let width = ui.available_width();
    match state.view {
        View::Overview => overview(ui, state, cfg, accent, width),
        View::Create => cfg_changed = create(ui, state, cfg, accent, width),
        View::Detail => detail(ui, state, accent, width),
        View::RestoreConfig => restore_config(ui, state, cfg, accent, width),
        View::Restoring => restoring(ui, state, accent, width),
        View::Report => report(ui, state, accent, width),
    }
    cfg_changed
}

fn header(ui: &mut egui::Ui, title: &str, accent: egui::Color32) {
    ui.horizontal(|ui| {
        icons::ui_icon(ui, icons::BOX, 17.0, accent);
        ui.add_space(6.0);
        theme::label(ui, theme::title(title));
    });
    ui.add_space(6.0);
}

/// Width of one button in a stretched row of `count`
/// equal buttons separated by `spacing`.
fn stretched_button_width(row_width: f32, count: usize, spacing: f32) -> f32 {
    if count == 0 {
        return 0.0;
    }
    ((row_width - spacing * (count - 1) as f32) / count as f32).max(0.0)
}

fn overview(
    ui: &mut egui::Ui,
    state: &mut CapsuleState,
    cfg: &Config,
    accent: egui::Color32,
    width: f32,
) {
    ui.horizontal(|ui| {
        icons::ui_icon(ui, icons::BOX, 17.0, accent);
        ui.add_space(6.0);
        theme::label(ui, theme::title("Capsule"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::button_h(ui, "+ New", theme::Btn::Primary, accent, 64.0, 26.0) {
                state.draft_name.clear();
                state.start_capture(cfg.capsule_chrome_cdp, None);
            }
        });
    });
    ui.add_space(6.0);
    if !state.status.is_empty() {
        theme::label(ui, theme::faint(&state.status.clone()));
        ui.add_space(4.0);
    }
    if state.store.capsules.is_empty() {
        theme::empty_state(
            ui,
            icons::BOX,
            "No capsules yet",
            "Save your current desktop and restore it later.",
            accent,
        );
        return;
    }
    let mut action: Option<(String, &'static str)> = None;
    let mut rename_done = false;
    let mut rename_cancelled = false;
    let mut delete_done = false;
    let mut delete_cancelled = false;
    // Clone the list so the inline rename/delete box can
    // borrow state mutably while rendering inside its card.
    let capsules = state.store.capsules.clone();
    egui::ScrollArea::vertical()
        .max_height(ui.available_height())
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(width - 8.0);
            for capsule in &capsules {
                let is_selected = state.selected.as_deref() == Some(capsule.id.as_str());
                theme::card_frame().show(ui, |ui| {
                    ui.horizontal(|ui| {
                        // Rename edits the name in place: the
                        // text box replaces the name at the top
                        // of the card, Save/Cancel beside it.
                        if is_selected {
                            if let Some(text) = &mut state.rename_text {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                // Save/Cancel equal width; the
                                // text box takes the rest.
                                let btn_w = 64.0;
                                let resp = theme::input_h(
                                    ui,
                                    text,
                                    "Capsule name",
                                    (ui.available_width() - 2.0 * btn_w - 12.0).max(60.0),
                                    1,
                                    theme::success(),
                                    26.0,
                                );
                                if state.rename_focus {
                                    resp.request_focus();
                                    state.rename_focus = false;
                                }
                                if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    rename_done = true;
                                }
                                if resp.has_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Escape))
                                {
                                    rename_cancelled = true;
                                }
                                if theme::button_h(
                                    ui,
                                    "Save",
                                    theme::Btn::Primary,
                                    theme::success(),
                                    btn_w,
                                    26.0,
                                ) {
                                    rename_done = true;
                                }
                                if theme::button_h(
                                    ui,
                                    "Cancel",
                                    theme::Btn::Secondary,
                                    accent,
                                    btn_w,
                                    26.0,
                                ) {
                                    rename_cancelled = true;
                                }
                            } else {
                                theme::label(ui, theme::body(&capsule.name));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if theme::button_h(
                                            ui,
                                            "Restore",
                                            theme::Btn::Primary,
                                            accent,
                                            0.0,
                                            24.0,
                                        ) {
                                            action = Some((capsule.id.clone(), "restore"));
                                        }
                                    },
                                );
                            }
                        } else {
                            theme::label(ui, theme::body(&capsule.name));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if theme::button_h(
                                        ui,
                                        "Restore",
                                        theme::Btn::Primary,
                                        accent,
                                        0.0,
                                        24.0,
                                    ) {
                                        action = Some((capsule.id.clone(), "restore"));
                                    }
                                },
                            );
                        }
                    });
                    let missing = capsule.missing_files();
                    let status = if missing > 0 {
                        format!("{missing} file(s) moved")
                    } else {
                        "Ready".to_string()
                    };
                    theme::label(
                        ui,
                        theme::faint(&format!(
                            "{} apps · {} files · {} tabs · {} · {}",
                            capsule.app_count(),
                            capsule.file_count(),
                            capsule.tab_count(),
                            relative_time(capsule.updated_unix),
                            status
                        )),
                    );
                    ui.horizontal(|ui| {
                        // All action buttons stretched to the
                        // same width, filling the card row:
                        // Preview/Update/Rename/Delete, plus
                        // Cancel beside Delete while confirming.
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let confirming = is_selected && state.confirm_delete;
                        let btn_w = stretched_button_width(
                            ui.available_width(),
                            if confirming { 5 } else { 4 },
                            6.0,
                        );
                        for (label, act, variant) in [
                            ("Preview", "preview", theme::Btn::Ghost),
                            ("Update", "update", theme::Btn::Ghost),
                            ("Rename", "rename", theme::Btn::Success),
                        ] {
                            if theme::button_h(ui, label, variant, accent, btn_w, 22.0) {
                                action = Some((capsule.id.clone(), act));
                            }
                        }
                        // Delete confirmation right beside the
                        // Delete action, same row: red Delete +
                        // Cancel. No separate div/box.
                        if confirming {
                            if theme::button_h(
                                ui,
                                "Delete",
                                theme::Btn::Primary,
                                theme::danger(),
                                btn_w,
                                22.0,
                            ) {
                                delete_done = true;
                            }
                            if theme::button_h(
                                ui,
                                "Cancel",
                                theme::Btn::Secondary,
                                accent,
                                btn_w,
                                22.0,
                            ) {
                                delete_cancelled = true;
                            }
                        } else if theme::button_h(
                            ui,
                            "Delete",
                            theme::Btn::Destructive,
                            accent,
                            btn_w,
                            22.0,
                        ) {
                            action = Some((capsule.id.clone(), "delete"));
                        }
                    });
                });
                ui.add_space(6.0);
            }
        });
    if rename_cancelled {
        state.rename_text = None;
    }
    if rename_done {
        if let Some(name) = state.rename_text.take() {
            if let Some(c) = state
                .store
                .capsules
                .iter_mut()
                .find(|c| Some(&c.id) == state.selected.as_ref())
            {
                if !name.trim().is_empty() {
                    c.name = name.trim().to_string();
                    c.updated_unix = crate::state::now_unix();
                }
            }
            state.store.save();
        }
    }
    if delete_cancelled {
        state.confirm_delete = false;
    }
    if delete_done {
        state
            .store
            .capsules
            .retain(|c| Some(&c.id) != state.selected.as_ref());
        state.store.save();
        state.confirm_delete = false;
    }
    if let Some((id, act)) = action {
        state.selected = Some(id.clone());
        state.confirm_delete = false;
        state.rename_text = None;
        match act {
            "restore" => {
                state.mode = RestoreMode::All;
                state.selected_apps = state
                    .selected_capsule()
                    .map(|c| c.apps.iter().map(|a| a.id.clone()).collect())
                    .unwrap_or_default();
                state.view = View::RestoreConfig;
            }
            "preview" => state.view = View::Detail,
            "update" => {
                state.draft_name = state
                    .selected_capsule()
                    .map(|c| c.name.clone())
                    .unwrap_or_default();
                state.start_capture(cfg.capsule_chrome_cdp, Some(id));
            }
            "rename" => {
                state.rename_text = state.selected_capsule().map(|c| c.name.clone());
                state.rename_focus = true;
            }
            "delete" => state.confirm_delete = true,
            _ => {}
        }
    }
}

fn create(
    ui: &mut egui::Ui,
    state: &mut CapsuleState,
    cfg: &mut Config,
    accent: egui::Color32,
    width: f32,
) -> bool {
    let mut cfg_changed = false;
    header(ui, "New Capsule", accent);
    if state.capturing {
        theme::label(ui, theme::dim("Looking at your desktop…"));
        return false;
    }
    let Some(draft) = state.draft.clone() else {
        theme::label(ui, theme::dim("Nothing captured."));
        if theme::button(ui, "Back", theme::Btn::Secondary, accent, 0.0) {
            state.view = View::Overview;
        }
        return false;
    };
    ui.horizontal(|ui| {
        theme::input_h(
            ui,
            &mut state.draft_name,
            "Capsule name",
            width - 130.0,
            1,
            accent,
            28.0,
        );
        let total = draft.apps.len() + draft.browser_sessions.len();
        let excluded_apps = draft
            .apps
            .iter()
            .filter(|a| state.excluded.contains(&format!("app:{}", a.id)))
            .count();
        theme::label(
            ui,
            theme::faint(&format!("{} of {} included", total - excluded_apps, total)),
        );
    });
    ui.add_space(4.0);
    if state.show_consent {
        // Compact consent (1 Jan 2027): the old tall card
        // pushed the app list below the nav. While consent
        // is open it REPLACES the list (one summary line
        // below), so header + name + card + Cancel/Save
        // always fit the 404x178 content with a clear gap.
        egui::Frame::new()
            .fill(theme::card())
            .stroke(egui::Stroke::new(1.0_f32, theme::border()))
            .corner_radius(14.0)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(width - 132.0);
                        theme::label(ui, theme::body("Chrome integration"));
                        theme::label(ui, theme::faint("Tab titles/URLs, read locally only."));
                        theme::label(ui, theme::faint("No extension, passwords, or cookies."));
                    });
                    ui.vertical(|ui| {
                        if theme::button_h(ui, "Enable", theme::Btn::Primary, accent, 84.0, 24.0) {
                            cfg.capsule_chrome_cdp = true;
                            cfg_changed = true;
                            state.show_consent = false;
                            let update = state.update_id.clone();
                            state.start_capture(true, update);
                        }
                        if theme::button_h(ui, "Cancel", theme::Btn::Secondary, accent, 84.0, 22.0)
                        {
                            state.show_consent = false;
                        }
                    });
                });
            });
        ui.add_space(5.0);
        theme::label(ui, theme::faint("Your app list returns after you choose."));
    } else {
        if state.chrome_partial {
            ui.horizontal(|ui| {
                theme::label(
                    ui,
                    theme::faint("Chrome tabs unavailable — window only (partial)."),
                );
                if !cfg.capsule_chrome_cdp
                    && theme::button_h(ui, "Enable…", theme::Btn::Ghost, accent, 0.0, 22.0)
                {
                    state.show_consent = true;
                }
            });
            ui.add_space(4.0);
        }
        let list_h = (ui.available_height() - 34.0).max(0.0);
        egui::ScrollArea::vertical()
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(width - 8.0);
                for app in &draft.apps {
                    let key = format!("app:{}", app.id);
                    let mut included = !state.excluded.contains(&key);
                    ui.horizontal(|ui| {
                        if theme::toggle_small_named(ui, &mut included, accent, &app.app_name) {
                            if included {
                                state.excluded.remove(&key);
                            } else {
                                state.excluded.insert(key.clone());
                            }
                        }
                        theme::label(ui, theme::body(&app.app_name));
                        theme::label(
                            ui,
                            theme::faint(&format!("{} window(s)", app.windows.len())),
                        );
                    });
                    if included {
                        for (i, w) in app.windows.iter().enumerate() {
                            let wkey = format!("win:{}:{i}", app.id);
                            let mut inc = !state.excluded.contains(&wkey);
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                if theme::toggle_small_named(ui, &mut inc, accent, &w.title) {
                                    if inc {
                                        state.excluded.remove(&wkey);
                                    } else {
                                        state.excluded.insert(wkey.clone());
                                    }
                                }
                                theme::one_line(ui, theme::dim(&w.title), width - 90.0);
                            });
                        }
                        for f in &app.files {
                            let fkey = format!("file:{}", f.path);
                            let mut inc = !state.excluded.contains(&fkey);
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                if theme::toggle_small_named(ui, &mut inc, accent, &f.name) {
                                    if inc {
                                        state.excluded.remove(&fkey);
                                    } else {
                                        state.excluded.insert(fkey.clone());
                                    }
                                }
                                icons::ui_icon(ui, icons::FOLDER, 13.0, accent);
                                theme::one_line(ui, theme::dim(&f.name), width - 110.0);
                            });
                        }
                    }
                }
                for session in &draft.browser_sessions {
                    ui.horizontal(|ui| {
                        icons::ui_icon(ui, icons::GLOBE, 15.0, accent);
                        ui.add_space(4.0);
                        theme::label(ui, theme::body(&session.browser));
                        theme::label(ui, theme::faint(&format!("{} tab(s)", session.tab_count())));
                    });
                    for w in &session.windows {
                        for t in &w.tabs {
                            let tkey = format!("tab:{}", t.url);
                            let mut inc = !state.excluded.contains(&tkey);
                            ui.horizontal(|ui| {
                                ui.add_space(18.0);
                                if theme::toggle_small_named(ui, &mut inc, accent, &t.title) {
                                    if inc {
                                        state.excluded.remove(&tkey);
                                    } else {
                                        state.excluded.insert(tkey.clone());
                                    }
                                }
                                theme::one_line(ui, theme::dim(&t.title), width - 90.0);
                            });
                        }
                    }
                }
                if draft.apps.is_empty() && draft.browser_sessions.is_empty() {
                    theme::label(
                        ui,
                        theme::dim("No app windows found. Open some apps and try again."),
                    );
                }
            });
    }
    ui.add_space(5.0);
    ui.horizontal(|ui| {
        let half = (width - 8.0) / 2.0;
        if theme::button_h(ui, "Cancel", theme::Btn::Secondary, accent, half, 28.0) {
            state.draft = None;
            state.view = View::Overview;
        }
        if theme::button_h(ui, "Save capsule", theme::Btn::Primary, accent, half, 28.0) {
            state.save_draft();
        }
    });
    cfg_changed
}

fn detail(ui: &mut egui::Ui, state: &mut CapsuleState, accent: egui::Color32, width: f32) {
    let Some(capsule) = state.selected_capsule().cloned() else {
        state.view = View::Overview;
        return;
    };
    header(ui, &capsule.name, accent);
    egui::ScrollArea::vertical()
        .max_height((ui.available_height() - 40.0).max(40.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(width - 8.0);
            for app in &capsule.apps {
                theme::label(ui, theme::body(&app.app_name));
                for w in &app.windows {
                    theme::one_line(ui, theme::dim(&format!("  {}", w.title)), width - 24.0);
                }
                for f in &app.files {
                    theme::one_line(ui, theme::dim(&format!("  {}", f.name)), width - 24.0);
                }
            }
            for s in &capsule.browser_sessions {
                theme::label(
                    ui,
                    theme::body(&format!("{} — {} tabs", s.browser, s.tab_count())),
                );
                for w in &s.windows {
                    for t in &w.tabs {
                        theme::one_line(ui, theme::dim(&format!("  {}", t.title)), width - 24.0);
                    }
                }
            }
        });
    if theme::button(ui, "Back", theme::Btn::Secondary, accent, 0.0) {
        state.view = View::Overview;
    }
}

fn restore_config(
    ui: &mut egui::Ui,
    state: &mut CapsuleState,
    cfg: &Config,
    accent: egui::Color32,
    width: f32,
) {
    let Some(capsule) = state.selected_capsule().cloned() else {
        state.view = View::Overview;
        return;
    };
    header(ui, &format!("Restore {}", capsule.name), accent);
    ui.horizontal(|ui| {
        for (label, mode) in [
            ("All", RestoreMode::All),
            ("Missing only", RestoreMode::MissingOnly),
            ("Selected", RestoreMode::Selected),
            ("Clean…", RestoreMode::Clean),
        ] {
            if theme::chip_h(ui, label, state.mode == mode, accent, 24.0) {
                state.mode = mode;
                state.confirm_clean = false;
            }
        }
    });
    ui.add_space(5.0);
    if state.mode == RestoreMode::Selected {
        egui::ScrollArea::vertical()
            .max_height((ui.available_height() - 76.0).max(30.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(width - 8.0);
                for app in &capsule.apps {
                    let mut inc = state.selected_apps.contains(&app.id);
                    ui.horizontal(|ui| {
                        if theme::toggle_small_named(ui, &mut inc, accent, &app.app_name) {
                            if inc {
                                state.selected_apps.insert(app.id.clone());
                            } else {
                                state.selected_apps.remove(&app.id);
                            }
                        }
                        theme::label(ui, theme::body(&app.app_name));
                    });
                }
            });
    } else if state.mode == RestoreMode::Clean {
        theme::label(
            ui,
            theme::dim(
                "Clean closes this capsule's apps first (normal close, never forced). \
                 Unsaved work keeps its window open.",
            ),
        );
        ui.add_space(4.0);
        let mut confirmed = state.confirm_clean;
        ui.horizontal(|ui| {
            if theme::toggle_named(ui, &mut confirmed, accent, "Confirm clean restore") {
                state.confirm_clean = confirmed;
            }
            theme::label(ui, theme::body("I understand — close them first"));
        });
    } else {
        theme::label(
            ui,
            theme::dim(&format!(
                "{} apps · {} files · {} tabs",
                capsule.app_count(),
                capsule.file_count(),
                capsule.tab_count()
            )),
        );
    }
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let half = (width - 8.0) / 2.0;
        if theme::button_h(ui, "Cancel", theme::Btn::Secondary, accent, half, 28.0) {
            state.view = View::Overview;
        }
        let enabled = state.mode != RestoreMode::Clean || state.confirm_clean;
        ui.add_enabled_ui(enabled, |ui| {
            if theme::button_h(ui, "Restore", theme::Btn::Primary, accent, half, 28.0) {
                state.start_restore(cfg.capsule_chrome_cdp);
            }
        });
    });
}

fn restoring(ui: &mut egui::Ui, state: &mut CapsuleState, accent: egui::Color32, width: f32) {
    header(ui, "Restoring…", accent);
    let done = state
        .steps
        .iter()
        .filter(|s| {
            matches!(
                s.state,
                StepState::Done | StepState::Warning | StepState::Failed | StepState::Skipped
            )
        })
        .count();
    let total = state.steps.len().max(1);
    // Progress bar
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width - 8.0, 6.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 3.0, theme::card_hover());
    let mut fill = rect;
    fill.set_width(rect.width() * done as f32 / total as f32);
    ui.painter().rect_filled(fill, 3.0, accent);
    ui.add_space(6.0);
    egui::ScrollArea::vertical()
        .max_height((ui.available_height() - 40.0).max(30.0))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(width - 8.0);
            for s in &state.steps {
                ui.horizontal(|ui| {
                    let (glyph, color) = match s.state {
                        StepState::Done => (icons::CHECK, accent),
                        StepState::Running => (icons::CLOCK, accent),
                        StepState::Warning | StepState::Failed => (icons::CLOSE, theme::warning()),
                        StepState::Skipped => (icons::CLOSE, theme::text_faint()),
                        StepState::Pending => (icons::CLOCK, theme::text_faint()),
                    };
                    icons::ui_icon(ui, glyph, 14.0, color);
                    ui.add_space(4.0);
                    theme::one_line(ui, theme::dim(&s.label), width - 60.0);
                });
            }
        });
    if theme::button(ui, "Cancel", theme::Btn::Secondary, accent, 0.0) {
        if let Some(cancel) = &state.cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

fn report(ui: &mut egui::Ui, state: &mut CapsuleState, accent: egui::Color32, width: f32) {
    header(ui, "Restore report", accent);
    let Some(report) = state.report.clone() else {
        state.view = View::Overview;
        return;
    };
    theme::label(ui, theme::body(&report.summary()));
    ui.add_space(6.0);
    // List takes all height left after reserving the Done
    // row, so Done floats pinned bottom-right of the full
    // content box and rows never run under it or the nav.
    let list_h = (ui.available_height() - 42.0).max(30.0);
    egui::ScrollArea::vertical()
        .max_height(list_h)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(width - 8.0);
            ui.spacing_mut().item_spacing.y = 5.0;
            for entry in &report.entries {
                egui::Frame::new()
                    .fill(theme::card())
                    .stroke(egui::Stroke::new(1.0_f32, theme::border()))
                    .corner_radius(11.0)
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.set_width(width - 28.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            match entry.status {
                                ReportStatus::Restored => {
                                    icons::ui_icon(ui, icons::CHECK, 15.0, accent)
                                }
                                ReportStatus::Failed => {
                                    icons::ui_icon(ui, icons::CLOSE, 14.0, theme::danger_soft())
                                }
                                ReportStatus::Warning => {
                                    theme::label(
                                        ui,
                                        egui::RichText::new("!")
                                            .size(14.0)
                                            .strong()
                                            .color(theme::warning()),
                                    );
                                }
                                ReportStatus::Skipped => {
                                    theme::label(ui, theme::faint("–"));
                                }
                            }
                            let inner = width - 28.0;
                            let label_w = (inner * 0.36).min(145.0);
                            theme::one_line(ui, theme::body(&entry.label), label_w);
                            if let Some(note) = &entry.note {
                                let note_w = (inner - label_w - 34.0).max(40.0);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        theme::one_line(ui, theme::faint(note), note_w);
                                    },
                                );
                            }
                        });
                    });
            }
        });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if theme::button_h(ui, "Done", theme::Btn::Primary, accent, 96.0, 34.0) {
                state.view = View::Overview;
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_state() -> CapsuleState {
        let mut s = CapsuleState {
            store: CapsuleStore {
                schema_version: SCHEMA_VERSION,
                capsules: vec![Capsule {
                    id: "cap-1".into(),
                    name: "Study".into(),
                    schema_version: SCHEMA_VERSION,
                    updated_unix: crate::state::now_unix(),
                    apps: vec![AppEntry {
                        id: "app-1".into(),
                        app_name: "Acrobat".into(),
                        exe_path: r"C:\Adobe\Acrobat.exe".into(),
                        windows: vec![WindowEntry {
                            title: "Lecture 03.pdf".into(),
                            ..Default::default()
                        }],
                        files: vec![FileEntry {
                            path: r"C:\Docs\Lecture 03.pdf".into(),
                            name: "Lecture 03.pdf".into(),
                        }],
                    }],
                    browser_sessions: vec![BrowserSession {
                        browser: "Chrome".into(),
                        windows: vec![BrowserWindow {
                            tabs: vec![TabEntry {
                                url: "https://example.com".into(),
                                title: "Research".into(),
                                position: 0,
                            }],
                            window: None,
                        }],
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
            },
            ..Default::default()
        };
        s.selected = Some("cap-1".into());
        s
    }

    /// Headless render of every capsule view at exact notch
    /// content size: components must exist inside the rect
    /// (regression style of the blank-notes-editor bug).
    #[test]
    fn capsule_views_render_inside_notch() {
        for view in [
            View::Overview,
            View::Create,
            View::Detail,
            View::RestoreConfig,
            View::Restoring,
            View::Report,
        ] {
            let ctx = egui::Context::default();
            let mut state = sample_state();
            state.view = view;
            state.draft = state.store.capsules.first().cloned();
            state.draft_name = "Study".into();
            state.steps = vec![RestoreStep {
                label: "Chrome tabs".into(),
                state: StepState::Done,
            }];
            state.report = Some(RestoreReport {
                entries: vec![ReportEntry::new(
                    ReportStatus::Restored,
                    "Chrome",
                    Some("1 tab(s) opened".into()),
                )],
                ..Default::default()
            });
            let mut cfg = Config::default();
            let accent = egui::Color32::from_rgb(56, 189, 248);
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(404.0, 178.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.set_width(404.0);
                        ui.set_height(178.0);
                        let _ = ui_capsule(ui, &mut state, &mut cfg, accent);
                    });
                },
            );
            assert!(!out.shapes.is_empty(), "view produced no shapes");
            // Every text shape must start inside the content rect.
            for shape in &out.shapes {
                if let egui::Shape::Text(t) = &shape.shape {
                    assert!(
                        t.pos.x >= -1.0 && t.pos.x <= 405.0 && t.pos.y >= -1.0 && t.pos.y <= 179.0,
                        "text {:?} outside notch at {:?}",
                        t.galley.text(),
                        t.pos
                    );
                }
            }
        }
    }

    /// Regression (1 Jan 2027): opening Chrome consent
    /// pushed the app list below the nav. With consent
    /// open at exact 404x178, every text must stay inside
    /// and Enable/Cancel/Save must all be present.
    #[test]
    fn capsule_consent_open_fits_notch() {
        let ctx = egui::Context::default();
        let mut state = sample_state();
        state.view = View::Create;
        state.draft = state.store.capsules.first().cloned();
        state.draft_name = "My Capsule".into();
        state.chrome_partial = true;
        state.show_consent = true;
        let mut cfg = Config::default();
        let accent = egui::Color32::from_rgb(56, 189, 248);
        let mut texts: Vec<(egui::Pos2, String)> = Vec::new();
        for _ in 0..3 {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(404.0, 178.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.set_max_size(egui::vec2(404.0, 178.0));
                            let _ = super::ui(ui, &mut state, &mut cfg, accent);
                        });
                },
            );
            texts = out
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) => Some((t.pos, t.galley.text().to_string())),
                    _ => None,
                })
                .collect();
        }
        for (pos, text) in &texts {
            assert!(
                pos.x >= -1.0 && pos.x <= 404.0 && pos.y >= -1.0 && pos.y <= 178.0,
                "text {text:?} outside notch at {pos:?}"
            );
        }
        for want in ["Chrome integration", "Enable", "Cancel", "Save capsule"] {
            assert!(
                texts.iter().any(|(_, t)| t == want),
                "missing {want:?} in {texts:?}"
            );
        }
    }

    /// Restore report (1 Jan 2027): one row per app, short
    /// note beside its app, no paragraph lines, Done
    /// pinned bottom-right inside 404x178.
    #[test]
    fn restore_report_rows_note_and_done_bottom_right() {
        let ctx = egui::Context::default();
        let mut state = sample_state();
        state.view = View::Report;
        let mut report = RestoreReport::default();
        report.push(ReportStatus::Restored, "chrome", None);
        report.push(ReportStatus::Restored, "zen", None);
        report.push(
            ReportStatus::Restored,
            "rustyfiles",
            Some("started, window not arranged".into()),
        );
        report.warning_count = 1;
        report.push(
            ReportStatus::Failed,
            "code",
            Some("couldn't open — still installed?".into()),
        );
        assert_eq!(
            report.summary(),
            "3 restored · 0 skipped · 1 warnings · 1 failed"
        );
        state.report = Some(report);
        let mut cfg = Config::default();
        let accent = egui::Color32::from_rgb(56, 189, 248);
        let mut texts: Vec<(egui::Pos2, String)> = Vec::new();
        for _ in 0..3 {
            let out = ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(404.0, 178.0),
                    )),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ctx, |ui| {
                            ui.set_max_size(egui::vec2(404.0, 178.0));
                            let _ = super::ui(ui, &mut state, &mut cfg, accent);
                        });
                },
            );
            texts = out
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) => Some((t.pos, t.galley.text().to_string())),
                    _ => None,
                })
                .collect();
        }
        for (pos, text) in &texts {
            assert!(
                pos.x >= -1.0 && pos.x <= 404.0 && pos.y >= -1.0 && pos.y <= 178.0,
                "text {text:?} outside notch at {pos:?}"
            );
            assert!(
                !text.contains("didn't appear in time"),
                "paragraph note leaked: {text:?}"
            );
        }
        let pos_of = |want: &str| {
            texts
                .iter()
                .find(|(_, t)| t == want)
                .map(|(p, _)| *p)
                .unwrap_or_else(|| panic!("missing {want:?} in {texts:?}"))
        };
        // Note sits beside (same row, right of) its app.
        let app = pos_of("rustyfiles");
        let note = pos_of("started, window not arranged");
        assert!(
            note.x > app.x + 60.0,
            "note not right of app: {app:?} {note:?}"
        );
        assert!(
            (note.y - app.y).abs() < 6.0,
            "note not on app row: {app:?} {note:?}"
        );
        // Done pinned bottom-right of the content box.
        let done = pos_of("Done");
        assert!(done.x > 300.0, "Done not bottom-right: {done:?}");
        assert!(done.y > 135.0, "Done not at bottom: {done:?}");
    }

    /// Regression (1 Jan 2027): Rename edits the name in
    /// place at the top of the card; Delete confirmation
    /// sits beside Delete in the actions row. Both inside
    /// the card, above the nav, no Duplicate action.
    #[test]
    fn capsule_rename_and_delete_boxes_inside_card() {
        // Equal stretched widths: 4 buttons fill the row.
        assert_eq!(super::stretched_button_width(368.0, 4, 6.0), 87.5);
        assert_eq!(super::stretched_button_width(368.0, 5, 6.0), 68.8);
        for (mode, want) in [(2, "Preview"), (1, "Save"), (0, "Cancel")] {
            let rename = mode == 1;
            let ctx = egui::Context::default();
            let mut state = sample_state();
            state.view = View::Overview;
            if rename {
                state.rename_text = Some("Study".into());
            } else if mode == 0 {
                state.confirm_delete = true;
            }
            let mut cfg = Config::default();
            let accent = egui::Color32::from_rgb(56, 189, 248);
            let mut texts: Vec<(egui::Pos2, String)> = Vec::new();
            for _ in 0..3 {
                let out = ctx.run(
                    egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(404.0, 178.0),
                        )),
                        ..Default::default()
                    },
                    |ctx| {
                        egui::CentralPanel::default()
                            .frame(egui::Frame::NONE)
                            .show(ctx, |ui| {
                                ui.set_max_size(egui::vec2(404.0, 178.0));
                                let _ = super::ui(ui, &mut state, &mut cfg, accent);
                            });
                    },
                );
                texts = out
                    .shapes
                    .iter()
                    .filter_map(|shape| match &shape.shape {
                        egui::Shape::Text(t) => {
                            Some((t.pos + t.galley.size() / 2.0, t.galley.text().to_string()))
                        }
                        _ => None,
                    })
                    .collect();
            }
            assert!(
                !texts.iter().any(|(_, t)| t == "Duplicate"),
                "Duplicate still present: {texts:?}"
            );
            for (pos, text) in &texts {
                assert!(
                    pos.x >= -1.0 && pos.x <= 404.0 && pos.y >= -1.0 && pos.y <= 170.0,
                    "text {text:?} outside/over nav at {pos:?}"
                );
            }
            let pos_of = |want: &str| {
                texts
                    .iter()
                    .find(|(_, t)| t == want)
                    .map(|(p, _)| *p)
                    .unwrap_or_else(|| panic!("missing {want:?} in {texts:?}"))
            };
            assert!(
                !texts.iter().any(|(_, t)| t == "Delete this capsule?"),
                "delete paragraph/div leaked: {texts:?}"
            );
            let box_pos = pos_of(want);
            assert!(box_pos.y < 150.0, "box too low: {box_pos:?}");
            // Stretched equal buttons: action centers are
            // evenly spaced across the full card row.
            let labels: &[&str] = if mode == 0 {
                &["Preview", "Update", "Rename", "Delete", "Cancel"]
            } else {
                &["Preview", "Update", "Rename", "Delete"]
            };
            let centers: Vec<f32> = labels.iter().map(|l| pos_of(l).x).collect();
            for pair in centers.windows(2) {
                let gap = pair[1] - pair[0];
                let first = centers[1] - centers[0];
                assert!(
                    (gap - first).abs() < 1.5,
                    "action buttons not equal width: {labels:?} {centers:?}"
                );
            }
            if mode == 2 {
                continue;
            }
            let cancel = pos_of("Cancel");
            assert!(cancel.y < 150.0, "Cancel over nav: {cancel:?}");
            assert!(
                (cancel.y - box_pos.y).abs() < 8.0,
                "Cancel not in same row: {box_pos:?} {cancel:?}"
            );
            if rename {
                // Save/Cancel equal width (64 + 6 spacing).
                assert!(
                    ((cancel.x - box_pos.x) - 70.0).abs() < 1.5,
                    "Save/Cancel not equal: {box_pos:?} {cancel:?}"
                );
                // Text box in place of the name: "Study"
                // appears once, at the top of the card,
                // on the Save row.
                let names: Vec<_> = texts.iter().filter(|(_, t)| t == "Study").collect();
                assert_eq!(names.len(), 1, "name duplicated: {texts:?}");
                assert!(
                    names[0].0.y < 80.0,
                    "textbox not at name spot: {:?}",
                    names[0].0
                );
                assert!(
                    (names[0].0.y - box_pos.y).abs() < 8.0,
                    "Save not beside textbox: {:?} {box_pos:?}",
                    names[0].0
                );
            } else {
                // Confirm beside Delete in the actions row.
                let del = pos_of("Delete");
                let ren = pos_of("Rename");
                assert!(
                    (cancel.y - del.y).abs() < 8.0 && (cancel.y - ren.y).abs() < 8.0,
                    "confirm not in actions row: {del:?} {ren:?} {cancel:?}"
                );
                assert!(
                    cancel.x > del.x,
                    "Cancel not beside Delete: {del:?} {cancel:?}"
                );
            }
        }
    }

    // Alias so the test reads clearly.
    fn ui_capsule(
        ui: &mut egui::Ui,
        state: &mut CapsuleState,
        cfg: &mut Config,
        accent: egui::Color32,
    ) -> bool {
        super::ui(ui, state, cfg, accent)
    }
}
