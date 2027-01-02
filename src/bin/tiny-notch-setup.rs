//! Brim setup: a small self-contained installer/uninstaller.
//! Installs to %LOCALAPPDATA%\Programs\Brim (no admin needed),
//! creates a Start Menu shortcut, registers an entry in Windows
//! Settings > Apps so it uninstalls like a real program, and can
//! enable start-with-Windows. The same binary copied as
//! uninstall.exe (or run with --uninstall) removes everything.

#![cfg_attr(windows, windows_subsystem = "windows")]

use eframe::egui;
use std::path::PathBuf;

const APP_EXE: &[u8] = include_bytes!(env!("BRIM_EXE"));
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn install_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("Programs").join("Brim")
}
fn shortcut_path() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Brim.lnk")
}
fn config_dir() -> PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("Brim")
}
// Pre-rename ("Tiny Notch", before that "Tony Notch")
// locations, cleaned on install/uninstall so an old copy does
// not linger, auto-start, or keep its own uninstall entry.
// Settings themselves are migrated by the app itself
// (%APPDATA%\TinyNotch -> %APPDATA%\Brim) on first run.
fn legacy_install_dirs() -> Vec<PathBuf> {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    ["TinyNotch", "TonyNotch"]
        .iter()
        .map(|n| PathBuf::from(&base).join("Programs").join(n))
        .collect()
}
fn legacy_shortcut_paths() -> Vec<PathBuf> {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    ["Tiny Notch.lnk", "Tony Notch.lnk"]
        .iter()
        .map(|n| {
            PathBuf::from(&base)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs")
                .join(n)
        })
        .collect()
}
fn legacy_config_dirs() -> Vec<PathBuf> {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    ["TinyNotch", "TonyNotch"]
        .iter()
        .map(|n| PathBuf::from(&base).join(n))
        .collect()
}
fn cleanup_old_install() {
    for path in legacy_shortcut_paths() {
        let _ = std::fs::remove_file(path);
    }
    for dir in legacy_install_dirs() {
        let _ = std::fs::remove_dir_all(dir);
    }
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        use windows::Win32::System::Registry::*;
        for sub in [
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\TinyNotch"),
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\TonyNotch"),
        ] {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, sub);
        }
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            None,
            KEY_SET_VALUE,
            &mut key,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(key, w!("TinyNotch"));
            let _ = RegDeleteValueW(key, w!("TonyNotch"));
            let _ = RegCloseKey(key);
        }
    }
}

// ---------- Installer wizard ----------
// Multi-step setup explaining what Brim is, why it was
// made, what it does, where it installs and which options are
// on, with real progress while installing. Same self-contained
// binary; uninstall mode gets the same wizard treatment.

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Welcome,
    Features,
    Options,
    Installing,
    Finish,
}

struct SetupApp {
    uninstall_mode: bool,
    step: Step,
    start_with_windows: bool,
    start_menu_shortcut: bool,
    launch_after: bool,
    progress: f32,
    progress_label: String,
    status: String,
    error: Option<String>,
    icon: Option<egui::TextureHandle>,
    work_rx: Option<std::sync::mpsc::Receiver<WorkMsg>>,
}

enum WorkMsg {
    Progress(f32, String),
    Done(Result<String, String>),
}

impl SetupApp {
    fn new(uninstall_mode: bool, ctx: &egui::Context) -> Self {
        let icon = image::load_from_memory(include_bytes!("../../assets/icon/icon-128.png"))
            .ok()
            .map(|img| {
                let img = img.to_rgba8();
                let (w, h) = img.dimensions();
                ctx.load_texture(
                    "setup-icon",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [w as usize, h as usize],
                        img.as_raw(),
                    ),
                    egui::TextureOptions::LINEAR,
                )
            });
        Self {
            uninstall_mode,
            step: Step::Welcome,
            start_with_windows: false, // opt-in only: never autostart unless ticked
            start_menu_shortcut: true,
            launch_after: true,
            progress: 0.0,
            progress_label: String::new(),
            status: String::new(),
            error: None,
            icon,
            work_rx: None,
        }
    }

    fn steps(&self) -> &'static [(&'static str, Step)] {
        if self.uninstall_mode {
            &[
                ("Welcome", Step::Welcome),
                ("Removing", Step::Installing),
                ("Finish", Step::Finish),
            ]
        } else {
            &[
                ("Welcome", Step::Welcome),
                ("Features", Step::Features),
                ("Options", Step::Options),
                ("Installing", Step::Installing),
                ("Finish", Step::Finish),
            ]
        }
    }

    fn start_work(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel::<WorkMsg>();
        self.work_rx = Some(rx);
        self.step = Step::Installing;
        self.progress = 0.0;
        self.error = None;
        let uninstall_mode = self.uninstall_mode;
        let (start, shortcut, launch) = (
            self.start_with_windows,
            self.start_menu_shortcut,
            self.launch_after,
        );
        std::thread::spawn(move || {
            let mut report = |frac: f32, label: &str| {
                let _ = tx.send(WorkMsg::Progress(frac, label.to_string()));
                // Let the progress bar be seen even though the
                // real work is fast.
                std::thread::sleep(std::time::Duration::from_millis(220));
            };
            let result = if uninstall_mode {
                report(0.15, "Closing Brim…");
                report(0.45, "Removing shortcut and Windows entry…");
                report(0.75, "Removing settings…");
                let r = uninstall();
                report(1.0, "Done");
                r
            } else {
                install_with_progress(start, shortcut, launch, &mut report)
            };
            let _ = tx.send(WorkMsg::Done(result));
        });
    }

    fn poll_work(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.work_rx {
            loop {
                match rx.try_recv() {
                    Ok(WorkMsg::Progress(frac, label)) => {
                        self.progress = frac;
                        self.progress_label = label;
                    }
                    Ok(WorkMsg::Done(result)) => {
                        match result {
                            Ok(msg) => self.status = msg,
                            Err(e) => self.error = Some(e),
                        }
                        self.step = Step::Finish;
                        self.work_rx = None;
                        break;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        self.work_rx = None;
                        break;
                    }
                }
            }
            ctx.request_repaint();
        }
    }
}

// Brim's own design tokens (theme.rs "classic" dark palette +
// the default Sky accent from config.rs), mirrored here because
// the setup binary is self-contained and does not link the app.
const ACCENT: egui::Color32 = egui::Color32::from_rgb(56, 189, 248);
const ON_ACCENT: egui::Color32 = egui::Color32::from_rgb(8, 20, 30);
const BG: egui::Color32 = egui::Color32::from_rgb(11, 12, 15);
const SIDEBAR: egui::Color32 = egui::Color32::from_rgb(16, 18, 23);
const CARD: egui::Color32 = egui::Color32::from_rgb(27, 29, 36);
const CARD_BORDER: egui::Color32 = egui::Color32::from_rgb(46, 49, 59);
const INK: egui::Color32 = egui::Color32::from_rgb(248, 248, 248);
const DIM: egui::Color32 = egui::Color32::from_rgb(172, 176, 186);
const FAINT: egui::Color32 = egui::Color32::from_rgb(132, 137, 148);
const DANGER: egui::Color32 = egui::Color32::from_rgb(255, 99, 88);
const SUCCESS: egui::Color32 = egui::Color32::from_rgb(74, 222, 128);

fn heading(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(24.0).strong().color(INK));
    ui.add_space(8.0);
}
fn body(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(13.5).color(DIM));
    ui.add_space(10.0);
}
fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD)
        .stroke(egui::Stroke::new(1.0_f32, CARD_BORDER))
        .corner_radius(14.0)
        .inner_margin(egui::Margin::same(14))
}

/// One feature tile. Fixed height so the 2x3 grid can never
/// overlap or push the footer out of the window.
fn feature_card(ui: &mut egui::Ui, width: f32, glyph: &str, title: &str, desc: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 92.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(width - 28.0);
                ui.set_height(64.0);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(glyph).size(15.0).color(ACCENT));
                    ui.label(egui::RichText::new(title).size(13.5).strong().color(INK));
                });
                ui.add_space(4.0);
                ui.label(egui::RichText::new(desc).size(12.0).color(DIM));
            });
        },
    );
}

/// A small drawn preview of the notch itself: the collapsed
/// pill at the top of the screen, clock inside, accent dot.
fn notch_preview(ui: &mut egui::Ui) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 96.0), egui::Sense::hover());
    let painter = ui.painter();
    // Faint "desktop" panel behind the pill.
    painter.rect_filled(rect, 14.0, CARD);
    painter.rect_stroke(
        rect,
        14.0,
        egui::Stroke::new(1.0_f32, CARD_BORDER),
        egui::StrokeKind::Inside,
    );
    // The pill, flush to the top edge like the real notch.
    let pill = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + 24.0),
        egui::vec2(210.0, 48.0),
    );
    painter.rect_filled(pill, 24.0, egui::Color32::BLACK);
    painter.rect_stroke(
        pill,
        24.0,
        egui::Stroke::new(1.0_f32, CARD_BORDER),
        egui::StrokeKind::Inside,
    );
    painter.circle_filled(egui::pos2(pill.left() + 26.0, pill.center().y), 5.0, ACCENT);
    painter.text(
        pill.center(),
        egui::Align2::CENTER_CENTER,
        "9:41",
        egui::FontId::proportional(17.0),
        INK,
    );
    // Equalizer bars on the right of the pill.
    for (i, h) in [8.0_f32, 14.0, 10.0].iter().enumerate() {
        let x = pill.right() - 38.0 + i as f32 * 9.0;
        let bar = egui::Rect::from_center_size(egui::pos2(x, pill.center().y), egui::vec2(4.0, *h));
        painter.rect_filled(bar, 2.0, ACCENT);
    }
    painter.text(
        egui::pos2(rect.center().x, rect.bottom() - 20.0),
        egui::Align2::CENTER_CENTER,
        "Hover the pill and it springs open — move away and it shrinks back.",
        egui::FontId::proportional(12.0),
        FAINT,
    );
    ui.add_space(14.0);
}

fn fact_chip(ui: &mut egui::Ui, width: f32, title: &str, desc: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 62.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            card_frame().show(ui, |ui| {
                ui.set_width(width - 28.0);
                ui.set_height(34.0);
                ui.label(egui::RichText::new(title).size(13.0).strong().color(ACCENT));
                ui.label(egui::RichText::new(desc).size(11.5).color(DIM));
            });
        },
    );
}

/// One install option: checkbox + title + plain explanation,
/// inside its own card so each choice reads as a unit.
fn option_row(ui: &mut egui::Ui, value: &mut bool, title: &str, desc: &str) {
    card_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.checkbox(value, "")
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(title).size(13.5).strong().color(INK));
                ui.label(egui::RichText::new(desc).size(12.0).color(DIM));
            });
        });
    });
    ui.add_space(10.0);
}

fn primary_button(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add_sized(
        [156.0, 42.0],
        egui::Button::new(
            egui::RichText::new(label)
                .size(14.0)
                .strong()
                .color(ON_ACCENT),
        )
        .fill(ACCENT)
        .corner_radius(11.0),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}
fn ghost_button(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add_sized(
        [110.0, 42.0],
        egui::Button::new(egui::RichText::new(label).size(14.0).color(DIM))
            .fill(CARD)
            .stroke(egui::Stroke::new(1.0_f32, CARD_BORDER))
            .corner_radius(11.0),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

impl eframe::App for SetupApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_work(ctx);
        // Dark visuals so checkboxes / progress / separators
        // match the Brim theme instead of egui's default light.
        ctx.set_visuals(egui::Visuals {
            dark_mode: true,
            override_text_color: Some(INK),
            panel_fill: BG,
            window_fill: BG,
            faint_bg_color: CARD,
            extreme_bg_color: BG,
            hyperlink_color: ACCENT,
            selection: egui::style::Selection {
                bg_fill: ACCENT.gamma_multiply(0.35),
                stroke: egui::Stroke::new(1.0_f32, ACCENT),
            },
            widgets: egui::style::Widgets {
                noninteractive: egui::style::WidgetVisuals {
                    bg_fill: CARD,
                    weak_bg_fill: CARD,
                    bg_stroke: egui::Stroke::new(1.0_f32, CARD_BORDER),
                    fg_stroke: egui::Stroke::new(1.0_f32, DIM),
                    corner_radius: egui::CornerRadius::same(8),
                    expansion: 0.0,
                },
                inactive: egui::style::WidgetVisuals {
                    bg_fill: CARD,
                    weak_bg_fill: CARD,
                    bg_stroke: egui::Stroke::new(1.0_f32, CARD_BORDER),
                    fg_stroke: egui::Stroke::new(1.0_f32, INK),
                    corner_radius: egui::CornerRadius::same(8),
                    expansion: 0.0,
                },
                hovered: egui::style::WidgetVisuals {
                    bg_fill: egui::Color32::from_rgb(38, 41, 50),
                    weak_bg_fill: egui::Color32::from_rgb(38, 41, 50),
                    bg_stroke: egui::Stroke::new(1.0_f32, ACCENT),
                    fg_stroke: egui::Stroke::new(1.0_f32, INK),
                    corner_radius: egui::CornerRadius::same(8),
                    expansion: 0.0,
                },
                active: egui::style::WidgetVisuals {
                    bg_fill: ACCENT.gamma_multiply(0.4),
                    weak_bg_fill: ACCENT.gamma_multiply(0.4),
                    bg_stroke: egui::Stroke::new(1.0_f32, ACCENT),
                    fg_stroke: egui::Stroke::new(1.0_f32, INK),
                    corner_radius: egui::CornerRadius::same(8),
                    expansion: 0.0,
                },
                open: egui::style::WidgetVisuals {
                    bg_fill: CARD,
                    weak_bg_fill: CARD,
                    bg_stroke: egui::Stroke::new(1.0_f32, CARD_BORDER),
                    fg_stroke: egui::Stroke::new(1.0_f32, INK),
                    corner_radius: egui::CornerRadius::same(8),
                    expansion: 0.0,
                },
            },
            ..egui::Visuals::dark()
        });

        // Sidebar: brand + numbered step list.
        egui::SidePanel::left("setup-sidebar")
            .exact_width(208.0)
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(SIDEBAR)
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(ctx, |ui| {
                if let Some(icon) = &self.icon {
                    ui.image((icon.id(), egui::vec2(56.0, 56.0)));
                    ui.add_space(10.0);
                }
                ui.label(
                    egui::RichText::new("Brim")
                        .size(22.0)
                        .strong()
                        .color(egui::Color32::WHITE),
                );
                ui.label(
                    egui::RichText::new(format!("Version {VERSION}"))
                        .size(11.5)
                        .color(FAINT),
                );
                ui.add_space(30.0);
                let steps = self.steps();
                let current = steps.iter().position(|(_, s)| *s == self.step).unwrap_or(0);
                for (i, (label, step)) in steps.iter().enumerate() {
                    let active = *step == self.step;
                    let done = i < current;
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                        let painter = ui.painter();
                        if active {
                            painter.circle_filled(rect.center(), 11.0, ACCENT);
                        } else if done {
                            painter.circle_filled(rect.center(), 11.0, ACCENT.gamma_multiply(0.3));
                        } else {
                            painter.circle_stroke(
                                rect.center(),
                                10.5,
                                egui::Stroke::new(1.0_f32, CARD_BORDER),
                            );
                        }
                        let mark = if done {
                            "✓".to_string()
                        } else {
                            format!("{}", i + 1)
                        };
                        painter.text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            mark,
                            egui::FontId::proportional(11.0),
                            if active {
                                ON_ACCENT
                            } else if done {
                                ACCENT
                            } else {
                                FAINT
                            },
                        );
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(*label).size(13.5).strong().color(
                            if active {
                                INK
                            } else if done {
                                DIM
                            } else {
                                FAINT
                            },
                        ));
                    });
                    ui.add_space(14.0);
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.label(
                        egui::RichText::new("Free and open source\nMIT License")
                            .size(11.0)
                            .color(FAINT),
                    );
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(egui::Margin::same(28)),
            )
            .show(ctx, |ui| {
                let content_h = ui.available_height() - 62.0;
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), content_h),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| match self.step {
                        Step::Welcome => {
                            if self.uninstall_mode {
                                heading(ui, "Uninstall Brim");
                                body(ui, "This removes Brim from your PC: the program, its Start Menu shortcut, its entry in Windows Settings > Apps, its start-with-Windows entry if you enabled one, and its settings.");
                                body(ui, "Your own files are not touched. Anything you dropped into the Shelf was only a temporary copy and is removed with the settings.");
                                body(ui, "Nothing happens until you click Uninstall below.");
                            } else {
                                heading(ui, "Welcome to Brim");
                                body(ui, "Brim is a small, customizable notch that lives at the top of your Windows screen — one hover away from your music, notifications, clipboard and tools, then gone again. It replaces a dozen trips to the taskbar, Action Center and Settings with one light pill that uses very little memory.");
                                notch_preview(ui);
                                let w = (ui.available_width() - 20.0) / 3.0;
                                ui.horizontal(|ui| {
                                    fact_chip(ui, w, "No admin rights", "Installs for your user only");
                                    ui.add_space(10.0);
                                    fact_chip(ui, w, "Under a minute", "Three short steps");
                                    ui.add_space(10.0);
                                    fact_chip(ui, w, "Clean uninstall", "Windows Settings > Apps");
                                });
                            }
                        }
                        Step::Features => {
                            heading(ui, "Everything in one hover");
                            body(ui, "Select text anywhere, copy something, or just hover the pill — Brim meets you where you already are:");
                            let w = (ui.available_width() - 10.0) / 2.0;
                            let rows: [[(&str, &str, &str); 2]; 3] = [
                                [
                                    ("●", "Selection actions", "Select a link, email, phone, address or path — Brim offers open, compose, call, Maps or a QR code."),
                                    ("●", "Smart Clipboard", "Copies are understood, not just stored, with privacy controls and excluded apps."),
                                ],
                                [
                                    ("●", "Capsule", "Save open windows (and Chrome tabs, if allowed) and restore the whole workspace in one click."),
                                    ("●", "Pen", "Draw on screen: freehand plus square, circle, triangle, line and arrow shapes."),
                                ],
                                [
                                    ("●", "Notes, Camera & Music", "Quick Notes, a camera peek, and control of whatever is playing, with cover art and seek bar."),
                                    ("●", "And the everyday bits", "Notifications, Bluetooth battery, timer, HUDs, shelf and shortcuts — reorder, restyle, switch off."),
                                ],
                            ];
                            for row in rows {
                                ui.horizontal(|ui| {
                                    feature_card(ui, w, row[0].0, row[0].1, row[0].2);
                                    ui.add_space(10.0);
                                    feature_card(ui, w, row[1].0, row[1].1, row[1].2);
                                });
                                ui.add_space(10.0);
                            }
                        }
                        Step::Options => {
                            heading(ui, "Install options");
                            ui.label(
                                egui::RichText::new("INSTALL LOCATION")
                                    .size(10.5)
                                    .strong()
                                    .color(FAINT),
                            );
                            ui.add_space(6.0);
                            card_frame().show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    egui::RichText::new(install_dir().display().to_string())
                                        .size(13.0)
                                        .monospace()
                                        .color(INK),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    egui::RichText::new("Your user folder only — no admin rights, no background services, settings kept in your AppData folder.")
                                        .size(12.0)
                                        .color(DIM),
                                );
                            });
                            ui.add_space(14.0);
                            option_row(
                                ui,
                                &mut self.start_with_windows,
                                "Start Brim with Windows",
                                "Off by default. Brim only starts with Windows if you tick this — you can change it later in Brim's Settings.",
                            );
                            option_row(
                                ui,
                                &mut self.start_menu_shortcut,
                                "Create a Start Menu shortcut",
                                "Adds Brim to the Start Menu so you can launch it like any other program.",
                            );
                            option_row(
                                ui,
                                &mut self.launch_after,
                                "Launch Brim when setup finishes",
                                "Opens Brim right away so you can hover the pill and try it.",
                            );
                        }
                        Step::Installing => {
                            heading(
                                ui,
                                if self.uninstall_mode {
                                    "Removing Brim…"
                                } else {
                                    "Installing Brim…"
                                },
                            );
                            ui.add_space(18.0);
                            ui.label(
                                egui::RichText::new(format!(
                                    "{}%",
                                    (self.progress * 100.0).round() as i32
                                ))
                                .size(40.0)
                                .strong()
                                .color(ACCENT),
                            );
                            ui.add_space(12.0);
                            ui.add(
                                egui::ProgressBar::new(self.progress)
                                    .desired_width(ui.available_width())
                                    .desired_height(12.0)
                                    .corner_radius(6.0)
                                    .fill(ACCENT),
                            );
                            ui.add_space(14.0);
                            body(ui, &self.progress_label.clone());
                            body(ui, "Please keep this window open — it only takes a few seconds.");
                        }
                        Step::Finish => {
                            if let Some(err) = &self.error {
                                heading(ui, "Something went wrong");
                                ui.label(egui::RichText::new(err).size(13.5).color(DANGER));
                                ui.add_space(10.0);
                                body(ui, "Try running setup again. If it keeps failing, the portable brim.exe needs no installation at all.");
                            } else if self.uninstall_mode {
                                heading(ui, "Brim removed");
                                body(ui, &self.status.clone());
                                body(ui, "The program, shortcut, Windows entry and settings are gone. Thanks for trying Brim.");
                            } else {
                                // Accent check medallion.
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(52.0, 52.0),
                                    egui::Sense::hover(),
                                );
                                ui.painter().circle_filled(rect.center(), 25.0, ACCENT);
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "✓",
                                    egui::FontId::proportional(26.0),
                                    ON_ACCENT,
                                );
                                ui.add_space(14.0);
                                heading(ui, "You're all set");
                                body(ui, &self.status.clone());
                                card_frame().show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    for line in [
                                        "Hover the pill at the top-center of your screen to open Brim.",
                                        "Select text in any app and watch the notch offer the right action.",
                                        "Right-click the pill to hide it; the tray icon has Settings and Quit.",
                                        "To uninstall later: Windows Settings > Apps > Brim.",
                                    ] {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("●")
                                                    .size(8.0)
                                                    .color(SUCCESS),
                                            );
                                            ui.label(
                                                egui::RichText::new(line)
                                                    .size(12.5)
                                                    .color(DIM),
                                            );
                                        });
                                        ui.add_space(6.0);
                                    }
                                });
                            }
                        }
                    },
                );

                // Footer navigation.
                ui.separator();
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    match self.step {
                        Step::Welcome => {
                            if ghost_button(ui, "Cancel") {
                                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if self.uninstall_mode {
                                    if primary_button(ui, "Uninstall") {
                                        self.start_work();
                                    }
                                } else if primary_button(ui, "See features") {
                                    self.step = Step::Features;
                                }
                            });
                        }
                        Step::Features => {
                            if ghost_button(ui, "Back") {
                                self.step = Step::Welcome;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if primary_button(ui, "Install options") {
                                    self.step = Step::Options;
                                }
                            });
                        }
                        Step::Options => {
                            if ghost_button(ui, "Back") {
                                self.step = Step::Features;
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if primary_button(ui, "Install Brim") {
                                    self.start_work();
                                }
                            });
                        }
                        Step::Installing => {
                            ui.label(egui::RichText::new("Please wait…").size(13.0).color(DIM));
                        }
                        Step::Finish => {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if primary_button(ui, "Finish") {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            });
                        }
                    }
                });
            });
    }
}

fn install_with_progress(
    start_with_windows: bool,
    start_menu_shortcut: bool,
    launch_after: bool,
    report: &mut dyn FnMut(f32, &str),
) -> Result<String, String> {
    if APP_EXE.is_empty() {
        return Err("installer was built without the app embedded".into());
    }
    report(0.08, "Preparing install folder…");
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    report(0.22, "Closing any running copy…");
    kill_running();
    report(0.42, "Copying Brim…");
    let exe = dir.join("brim.exe");
    std::fs::write(&exe, APP_EXE).map_err(|e| e.to_string())?;
    // Uninstaller = a copy of this setup binary.
    if let Ok(self_exe) = std::env::current_exe() {
        let _ = std::fs::copy(&self_exe, dir.join("uninstall.exe"));
    }
    if start_menu_shortcut {
        report(0.62, "Creating Start Menu shortcut…");
        create_shortcut(&exe)?;
    }
    report(0.76, "Registering with Windows…");
    register_uninstall_entry(&dir)?;
    cleanup_old_install();
    report(0.88, "Applying your options…");
    set_run_key(start_with_windows, &exe);
    if launch_after {
        report(0.96, "Launching Brim…");
        let _ = std::process::Command::new(&exe).spawn();
    }
    report(1.0, "Done");
    Ok("Brim is installed and lives in your system tray.".into())
}

fn uninstall() -> Result<String, String> {
    kill_running();
    let _ = std::fs::remove_file(shortcut_path());
    unregister_uninstall_entry();
    set_run_key(false, &install_dir().join("brim.exe"));
    let _ = std::fs::remove_dir_all(config_dir());
    for dir in legacy_config_dirs() {
        let _ = std::fs::remove_dir_all(dir);
    }
    cleanup_old_install();
    let dir = install_dir();
    let _ = std::fs::remove_file(dir.join("brim.exe"));
    // Self-delete the uninstaller + folder after we exit.
    schedule_self_delete(&dir);
    Ok("Uninstalled. Thanks for trying Brim.".into())
}

fn kill_running() {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        for image in ["brim.exe", "tiny-notch.exe", "tony-notch.exe"] {
            let _ = std::process::Command::new("taskkill")
                .args(["/IM", image, "/F"])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
}

fn schedule_self_delete(dir: &std::path::Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let self_exe = std::env::current_exe().unwrap_or_else(|_| dir.join("uninstall.exe"));
        let script = format!(
            "ping -n 3 127.0.0.1 >nul & del /f /q \"{}\" & rmdir \"{}\"",
            self_exe.display(),
            dir.display()
        );
        let _ = std::process::Command::new("cmd")
            .args(["/C", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(not(windows))]
    let _ = dir;
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn create_shortcut(target: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        use windows::core::*;
        use windows::Win32::System::Com::*;
        use windows::Win32::UI::Shell::*;
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
        link.SetPath(PCWSTR(wide(&target.to_string_lossy()).as_ptr()))
            .map_err(|e| e.to_string())?;
        if let Some(parent) = target.parent() {
            let _ = link.SetWorkingDirectory(PCWSTR(wide(&parent.to_string_lossy()).as_ptr()));
        }
        let _ = link.SetDescription(w!("Brim"));
        // Shortcut shows the app icon embedded in the exe.
        let _ = link.SetIconLocation(PCWSTR(wide(&target.to_string_lossy()).as_ptr()), 0);
        let persist: IPersistFile = link.cast().map_err(|e| e.to_string())?;
        let path = shortcut_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        persist
            .Save(PCWSTR(wide(&path.to_string_lossy()).as_ptr()), true)
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(windows))]
    let _ = target;
    Ok(())
}

#[cfg(windows)]
fn reg_set_string(key: windows::Win32::System::Registry::HKEY, name: &str, value: &str) {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::*;
    let v = wide(value);
    let bytes = unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2) };
    unsafe {
        let _ = RegSetValueExW(key, PCWSTR(wide(name).as_ptr()), None, REG_SZ, Some(bytes));
    }
}

fn register_uninstall_entry(dir: &std::path::Path) -> Result<(), String> {
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        use windows::Win32::System::Registry::*;
        let mut key = HKEY::default();
        let path = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Brim");
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path,
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut key,
            None,
        )
        .ok()
        .map_err(|e| e.to_string())?;
        reg_set_string(key, "DisplayName", "Brim");
        reg_set_string(key, "DisplayVersion", VERSION);
        reg_set_string(key, "Publisher", "Mohamed Fetoh");
        reg_set_string(key, "InstallLocation", &dir.to_string_lossy());
        reg_set_string(
            key,
            "UninstallString",
            &format!("\"{}\"", dir.join("uninstall.exe").display()),
        );
        reg_set_string(
            key,
            "DisplayIcon",
            &format!("{},0", dir.join("brim.exe").to_string_lossy()),
        );
        let size_kb = (APP_EXE.len() / 1024) as u32;
        let _ = RegSetValueExW(
            key,
            w!("EstimatedSize"),
            None,
            REG_DWORD,
            Some(&size_kb.to_le_bytes()),
        );
        for name in ["NoModify", "NoRepair"] {
            let one = 1u32;
            let _ = RegSetValueExW(
                key,
                windows::core::PCWSTR(wide(name).as_ptr()),
                None,
                REG_DWORD,
                Some(&one.to_le_bytes()),
            );
        }
        let _ = RegCloseKey(key);
    }
    #[cfg(not(windows))]
    let _ = dir;
    Ok(())
}

fn unregister_uninstall_entry() {
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        use windows::Win32::System::Registry::*;
        let _ = RegDeleteTreeW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Brim"),
        );
    }
}

fn set_run_key(enable: bool, exe: &std::path::Path) {
    #[cfg(windows)]
    unsafe {
        use windows::core::w;
        use windows::Win32::System::Registry::*;
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Run"),
            None,
            KEY_SET_VALUE,
            &mut key,
        )
        .is_ok()
        {
            let _ = RegDeleteValueW(key, w!("TonyNotch"));
            let _ = RegDeleteValueW(key, w!("TinyNotch"));
            if enable {
                reg_set_string(key, "Brim", &format!("\"{}\"", exe.display()));
            } else {
                let _ = RegDeleteValueW(key, w!("Brim"));
            }
            let _ = RegCloseKey(key);
        }
    }
    #[cfg(not(windows))]
    let _ = (enable, exe);
}

fn app_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../../assets/icon/icon-64.png"))
        .expect("embedded app icon")
        .to_rgba8();
    let (width, height) = img.dimensions();
    egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let exe_name = std::env::current_exe()
        .map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let uninstall_mode = exe_name.contains("uninstall") || args.iter().any(|a| a == "--uninstall");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if uninstall_mode {
                "Uninstall Brim"
            } else {
                "Install Brim"
            })
            .with_inner_size([780.0, 540.0])
            .with_resizable(false)
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Brim Setup",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            cc.egui_ctx.all_styles_mut(|style| {
                style.interaction.selectable_labels = false;
                style.interaction.multi_widget_text_select = false;
            });
            Ok(Box::new(SetupApp::new(uninstall_mode, &cc.egui_ctx)))
        }),
    )
}

fn install_fonts(ctx: &egui::Context) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    let regular = std::fs::read(format!(r"{windir}\Fonts\SegUIVar.ttf"))
        .or_else(|_| std::fs::read(format!(r"{windir}\Fonts\segoeui.ttf")));
    if let Ok(bytes) = regular {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "segoe-ui".to_owned(),
            std::sync::Arc::new(egui::FontData::from_owned(bytes)),
        );
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, "segoe-ui".to_owned());
        }
        ctx.set_fonts(fonts);
    }
}
