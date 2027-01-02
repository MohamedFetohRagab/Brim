//! Settings Quick Controls: Windows master volume and
//! display brightness sliders at the top of Settings.
//!
//! Threading / polling contract: nothing here polls. The
//! Settings page asks for one refresh when it opens, sets
//! are applied as the user drags/scrolls (coalesced on a
//! worker thread, so a slow WMI/DDC call can never freeze
//! the notch), and one read-back confirms the actual value
//! after a change finishes. Between opens the last known
//! values stay cached and are shown instantly.
//!
//! The worker owns the platform backend
//! (`crate::win::QuickBackend`): Core Audio
//! `IAudioEndpointVolume` for volume, WMI
//! `WmiMonitorBrightnessMethods` for internal panels with
//! a DDC/CI (Dxva2) fallback for external monitors.
//! Unsupported hardware (no output device, a display with
//! neither WMI nor DDC/CI brightness — common in VMs/CI)
//! surfaces as `ControlState::Unsupported`, never a panic
//! or a slider that silently does nothing.

use eframe::egui;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

/// One quick control as the UI should render it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ControlState {
    /// First read after opening Settings has not landed yet.
    Loading,
    Ready {
        /// 0..=100.
        percent: f32,
        /// Volume only; always false for brightness.
        muted: bool,
    },
    /// No usable device/display for this control.
    Unsupported,
}

impl ControlState {
    pub fn percent(&self) -> Option<f32> {
        match self {
            ControlState::Ready { percent, .. } => Some(*percent),
            _ => None,
        }
    }
    pub fn is_ready(&self) -> bool {
        matches!(self, ControlState::Ready { .. })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuickState {
    pub volume: ControlState,
    pub brightness: ControlState,
}

impl Default for QuickState {
    fn default() -> Self {
        Self {
            volume: ControlState::Loading,
            brightness: ControlState::Loading,
        }
    }
}

// ---- Pure mapping logic (unit-tested) ----

/// Clamp to a displayable percent. NaN (a broken backend
/// read) becomes 0 rather than poisoning the slider math.
pub fn clamp_percent(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 100.0)
    }
}

/// Core Audio scalar (0.0..=1.0) to percent.
pub fn scalar_to_percent(scalar: f32) -> f32 {
    clamp_percent(scalar * 100.0)
}

/// Percent to Core Audio scalar (0.0..=1.0).
pub fn percent_to_scalar(percent: f32) -> f32 {
    clamp_percent(percent) / 100.0
}

/// One mouse-wheel notch moves 2%, matching the Windows
/// volume keys. egui reports a notch as 40 raw scroll
/// points (`line_scroll_speed`), so trackpad pixel deltas
/// scale proportionally instead of jumping a full step.
pub const SCROLL_PERCENT_PER_NOTCH: f32 = 2.0;
pub const SCROLL_POINTS_PER_NOTCH: f32 = 40.0;

/// Percent change for a raw egui scroll delta. Positive
/// `raw_y` is wheel-up and raises the value.
pub fn scroll_delta_percent(raw_y: f32) -> f32 {
    if raw_y.is_nan() {
        0.0
    } else {
        raw_y / SCROLL_POINTS_PER_NOTCH * SCROLL_PERCENT_PER_NOTCH
    }
}

/// Apply a scroll delta to a percent, clamped at both ends
/// (scrolling past 0/100 stays there, no wrap or overshoot
/// debt to scroll back through).
pub fn apply_scroll(percent: f32, raw_y: f32) -> f32 {
    clamp_percent(percent + scroll_delta_percent(raw_y))
}

/// Percent for a pointer x on a slider track. The track
/// spans `left..=left + width`; positions outside clamp.
pub fn percent_from_track_x(x: f32, left: f32, width: f32) -> f32 {
    if width <= 0.0 || x.is_nan() {
        return 0.0;
    }
    clamp_percent((x - left) / width * 100.0)
}

/// DDC/CI raw brightness (min..=max, monitor-defined) to
/// percent. `None` when the monitor reports a degenerate
/// range, which is how unsupported displays present.
pub fn ddc_percent(min: u32, current: u32, max: u32) -> Option<f32> {
    if max <= min {
        return None;
    }
    let current = current.clamp(min, max);
    Some(clamp_percent(
        (current - min) as f32 / (max - min) as f32 * 100.0,
    ))
}

/// Percent back to a DDC/CI raw value inside min..=max.
pub fn ddc_raw(min: u32, max: u32, percent: f32) -> u32 {
    if max <= min {
        return min;
    }
    let raw = min as f32 + clamp_percent(percent) / 100.0 * (max - min) as f32;
    (raw.round() as u32).clamp(min, max)
}

/// WMI `CurrentBrightness` is already a percent (uint8),
/// but drivers occasionally report above 100.
pub fn wmi_percent(level: u8) -> f32 {
    clamp_percent(level as f32)
}

/// Percent to the uint8 `WmiSetBrightness` expects.
pub fn percent_to_wmi(percent: f32) -> u8 {
    clamp_percent(percent).round() as u8
}

// ---- Worker + cached state ----

enum Cmd {
    /// Settings opened: read both controls.
    Refresh,
    SetVolume(f32),
    SetBrightness(f32),
    /// A drag/scroll burst finished: read the actual value
    /// back once (DDC/WMI may quantize what was asked for).
    ConfirmVolume,
    ConfirmBrightness,
}

struct Shared {
    state: QuickState,
    /// Latest UI context, so the worker can wake egui when
    /// a read lands instead of waiting for the next input.
    ctx: Option<egui::Context>,
    /// Bumped on every optimistic UI set. The worker only
    /// publishes a batch if no newer set landed while it
    /// was applying the previous one, so a slow WMI/DDC
    /// call can never yank the thumb back to a stale value
    /// mid-drag; the queued newer set publishes next.
    generation: u64,
}

struct Client {
    tx: Sender<Cmd>,
    shared: Arc<Mutex<Shared>>,
}

static CLIENT: OnceLock<Client> = OnceLock::new();

fn client(ctx: &egui::Context) -> &'static Client {
    let client = CLIENT.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Cmd>();
        let shared = Arc::new(Mutex::new(Shared {
            state: QuickState::default(),
            ctx: None,
            generation: 0,
        }));
        let worker_shared = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("brim-quick-controls".into())
            .spawn(move || worker(rx, worker_shared))
            .expect("spawn quick-controls worker");
        Client { tx, shared }
    });
    if let Ok(mut shared) = client.shared.lock() {
        shared.ctx = Some(ctx.clone());
    }
    client
}

/// Cached state for rendering. Never blocks on hardware.
pub fn snapshot(ctx: &egui::Context) -> QuickState {
    client(ctx)
        .shared
        .lock()
        .map(|shared| shared.state)
        .unwrap_or_default()
}

/// Read both controls (Settings just opened). The cached
/// values keep rendering until the fresh read lands.
pub fn refresh(ctx: &egui::Context) {
    let _ = client(ctx).tx.send(Cmd::Refresh);
}

/// Set master volume. The cache updates optimistically so
/// the thumb tracks the pointer even while the worker is
/// still applying the previous step; dragging above 0
/// also unmutes (the user is plainly asking for sound).
pub fn set_volume(ctx: &egui::Context, percent: f32) {
    let percent = clamp_percent(percent);
    let client = client(ctx);
    if let Ok(mut shared) = client.shared.lock() {
        if shared.state.volume.is_ready() {
            shared.state.volume = ControlState::Ready {
                percent,
                muted: percent <= 0.0
                    && matches!(shared.state.volume, ControlState::Ready { muted: true, .. }),
            };
            shared.generation += 1;
        }
    }
    let _ = client.tx.send(Cmd::SetVolume(percent));
}

pub fn set_brightness(ctx: &egui::Context, percent: f32) {
    let percent = clamp_percent(percent);
    let client = client(ctx);
    if let Ok(mut shared) = client.shared.lock() {
        if shared.state.brightness.is_ready() {
            shared.state.brightness = ControlState::Ready {
                percent,
                muted: false,
            };
            shared.generation += 1;
        }
    }
    let _ = client.tx.send(Cmd::SetBrightness(percent));
}

pub fn confirm_volume(ctx: &egui::Context) {
    let _ = client(ctx).tx.send(Cmd::ConfirmVolume);
}

pub fn confirm_brightness(ctx: &egui::Context) {
    let _ = client(ctx).tx.send(Cmd::ConfirmBrightness);
}

fn publish(shared: &Arc<Mutex<Shared>>, state: QuickState, generation: u64) {
    if let Ok(mut shared) = shared.lock() {
        if shared.generation != generation {
            return;
        }
        shared.state = state;
        if let Some(ctx) = &shared.ctx {
            ctx.request_repaint();
        }
    }
}

fn worker(rx: Receiver<Cmd>, shared: Arc<Mutex<Shared>>) {
    let mut backend = crate::win::QuickBackend::new();
    while let Ok(first) = rx.recv() {
        // Coalesce everything already queued: during a drag
        // only the latest value per control matters, and a
        // refresh superseded by a set in the same batch is
        // answered by that set's confirm read instead.
        let mut refresh = false;
        let mut set_volume: Option<f32> = None;
        let mut set_brightness: Option<f32> = None;
        let mut confirm_volume = false;
        let mut confirm_brightness = false;
        let mut fold = |cmd: Cmd| match cmd {
            Cmd::Refresh => refresh = true,
            Cmd::SetVolume(p) => set_volume = Some(p),
            Cmd::SetBrightness(p) => set_brightness = Some(p),
            Cmd::ConfirmVolume => confirm_volume = true,
            Cmd::ConfirmBrightness => confirm_brightness = true,
        };
        fold(first);
        while let Ok(cmd) = rx.try_recv() {
            fold(cmd);
        }

        let (mut state, generation) = shared
            .lock()
            .map(|s| (s.state, s.generation))
            .unwrap_or_default();

        // A failed set (device vanished/changed) forces a
        // re-read so the slider shows truth, not the
        // optimistic value the hardware never accepted.
        if let Some(percent) = set_volume {
            if backend.set_volume(percent) {
                state.volume = ControlState::Ready {
                    percent,
                    muted: percent <= 0.0
                        && matches!(state.volume, ControlState::Ready { muted: true, .. }),
                };
            } else {
                confirm_volume = true;
            }
        }
        if let Some(percent) = set_brightness {
            if backend.set_brightness(percent) {
                state.brightness = ControlState::Ready {
                    percent,
                    muted: false,
                };
            } else {
                confirm_brightness = true;
            }
        }

        // Reads: a refresh with no competing set is strict
        // (no device = Unsupported). A confirm read that
        // transiently fails keeps the optimistic value
        // instead of flipping a working slider to disabled.
        if refresh && set_volume.is_none() {
            state.volume = match backend.read_volume() {
                Some((percent, muted)) => ControlState::Ready { percent, muted },
                None => ControlState::Unsupported,
            };
        } else if confirm_volume {
            if let Some((percent, muted)) = backend.read_volume() {
                state.volume = ControlState::Ready { percent, muted };
            }
        }
        if refresh && set_brightness.is_none() {
            state.brightness = match backend.read_brightness() {
                Some(percent) => ControlState::Ready {
                    percent,
                    muted: false,
                },
                None => ControlState::Unsupported,
            };
        } else if confirm_brightness {
            if let Some(percent) = backend.read_brightness() {
                state.brightness = ControlState::Ready {
                    percent,
                    muted: false,
                };
            }
        }

        publish(&shared, state, generation);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_clamps_and_nan_is_safe() {
        assert_eq!(clamp_percent(-5.0), 0.0);
        assert_eq!(clamp_percent(0.0), 0.0);
        assert_eq!(clamp_percent(42.5), 42.5);
        assert_eq!(clamp_percent(100.0), 100.0);
        assert_eq!(clamp_percent(140.0), 100.0);
        assert_eq!(clamp_percent(f32::NAN), 0.0);
        assert_eq!(clamp_percent(f32::INFINITY), 100.0);
    }

    #[test]
    fn scalar_percent_round_trip() {
        assert_eq!(scalar_to_percent(0.0), 0.0);
        assert_eq!(scalar_to_percent(0.5), 50.0);
        assert_eq!(scalar_to_percent(1.0), 100.0);
        assert_eq!(scalar_to_percent(1.2), 100.0);
        assert_eq!(percent_to_scalar(0.0), 0.0);
        assert_eq!(percent_to_scalar(25.0), 0.25);
        assert_eq!(percent_to_scalar(100.0), 1.0);
        assert_eq!(percent_to_scalar(-10.0), 0.0);
    }

    #[test]
    fn scroll_steps_two_percent_per_notch() {
        // One notch up/down in egui raw points.
        assert_eq!(scroll_delta_percent(40.0), 2.0);
        assert_eq!(scroll_delta_percent(-40.0), -2.0);
        assert_eq!(apply_scroll(50.0, 40.0), 52.0);
        assert_eq!(apply_scroll(50.0, -40.0), 48.0);
        // Trackpad pixel deltas accumulate proportionally:
        // ten 4-point events equal one notch.
        let mut value = 50.0;
        for _ in 0..10 {
            value = apply_scroll(value, 4.0);
        }
        assert!((value - 52.0).abs() < 0.001);
        // Ends clamp without overshoot debt.
        assert_eq!(apply_scroll(99.0, 400.0), 100.0);
        assert_eq!(apply_scroll(1.0, -400.0), 0.0);
        assert_eq!(apply_scroll(100.0, 40.0), 100.0);
        assert_eq!(apply_scroll(0.0, -40.0), 0.0);
    }

    #[test]
    fn track_x_maps_and_clamps() {
        assert_eq!(percent_from_track_x(100.0, 100.0, 200.0), 0.0);
        assert_eq!(percent_from_track_x(200.0, 100.0, 200.0), 50.0);
        assert_eq!(percent_from_track_x(300.0, 100.0, 200.0), 100.0);
        assert_eq!(percent_from_track_x(40.0, 100.0, 200.0), 0.0);
        assert_eq!(percent_from_track_x(999.0, 100.0, 200.0), 100.0);
        assert_eq!(percent_from_track_x(150.0, 100.0, 0.0), 0.0);
    }

    #[test]
    fn ddc_mapping_handles_monitor_ranges() {
        // Typical external monitor: raw 0..=100.
        assert_eq!(ddc_percent(0, 0, 100), Some(0.0));
        assert_eq!(ddc_percent(0, 65, 100), Some(65.0));
        assert_eq!(ddc_raw(0, 100, 65.0), 65);
        // Offset range (some panels report e.g. 20..=80).
        assert_eq!(ddc_percent(20, 20, 80), Some(0.0));
        assert_eq!(ddc_percent(20, 50, 80), Some(50.0));
        assert_eq!(ddc_percent(20, 80, 80), Some(100.0));
        assert_eq!(ddc_raw(20, 80, 0.0), 20);
        assert_eq!(ddc_raw(20, 80, 50.0), 50);
        assert_eq!(ddc_raw(20, 80, 100.0), 80);
        // Out-of-range reads clamp; degenerate range is
        // the unsupported-display signature.
        assert_eq!(ddc_percent(0, 250, 100), Some(100.0));
        assert_eq!(ddc_percent(50, 50, 50), None);
        assert_eq!(ddc_percent(80, 50, 20), None);
        assert_eq!(ddc_raw(50, 50, 70.0), 50);
    }

    #[test]
    fn wmi_mapping_clamps() {
        assert_eq!(wmi_percent(0), 0.0);
        assert_eq!(wmi_percent(73), 73.0);
        assert_eq!(wmi_percent(255), 100.0);
        assert_eq!(percent_to_wmi(0.0), 0);
        assert_eq!(percent_to_wmi(73.4), 73);
        assert_eq!(percent_to_wmi(73.6), 74);
        assert_eq!(percent_to_wmi(140.0), 100);
        assert_eq!(percent_to_wmi(-3.0), 0);
    }
}
