//! v19 idle/sleep GIF: the user uploads a .gif in Settings and
//! it plays in the collapsed pill when idle (replacing the
//! default mascot). Frames are decoded once, downscaled to fit
//! the pill, and capped so a huge GIF cannot blow up RAM:
//! file <= 10 MB, <= 120 frames, each frame <= 96x96 px
//! (120 * 96 * 96 * 4 B ~= 4.4 MB worst case, usually far less).

use eframe::egui;
use std::time::Duration;

pub const MAX_GIF_BYTES: u64 = 10 * 1024 * 1024;
pub const MAX_FRAMES: usize = 120;
pub const MAX_FRAME_PX: u32 = 96;
/// Native canvas cap: frames are composited at native size
/// by the decoder before downscaling, so an uncapped
/// 8000x8000 GIF would transiently allocate ~256 MB per
/// frame even though the stored textures are tiny
/// (audit M14). 4096x4096 RGBA ~= 64 MB worst transient.
pub const MAX_CANVAS_PX: u32 = 4096;

pub struct IdleGif {
    pub frames: Vec<(egui::TextureHandle, Duration)>,
    pub total: Duration,
}

impl IdleGif {
    /// Frame to show `elapsed` after the idle state started.
    pub fn frame_at(&self, elapsed: Duration) -> Option<&egui::TextureHandle> {
        frame_index_at(self.frames.iter().map(|(_, d)| *d), self.total, elapsed)
            .map(|i| &self.frames[i].0)
    }
}

/// Index of the frame showing `elapsed` into a looping
/// animation with these per-frame delays. Pure, so playback
/// timing is unit-testable without textures.
fn frame_index_at(
    mut delays: impl Iterator<Item = Duration>,
    total: Duration,
    elapsed: Duration,
) -> Option<usize> {
    if total.is_zero() {
        // No frames, or all-zero delays: first frame if any.
        return delays.next().map(|_| 0);
    }
    let mut t = Duration::from_nanos((elapsed.as_nanos() % total.as_nanos()) as u64);
    let mut last = 0;
    for (i, delay) in delays.enumerate() {
        last = i;
        if t < delay {
            return Some(i);
        }
        t -= delay;
    }
    Some(last)
}

/// GIF frame delay in ms from the decoder's rational value.
/// Browsers clamp tiny delays to ~100 ms; do the same so a
/// 0-delay GIF does not spin.
fn clamp_delay_ms(num: u32, den: u32) -> u64 {
    let ms = num.checked_div(den).unwrap_or(100);
    if ms < 20 {
        100
    } else {
        ms as u64
    }
}

/// GIF87a / GIF89a signature check.
fn is_gif_header(bytes: &[u8]) -> bool {
    bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a")
}

/// True only for a plain file name (no separators, no `..`).
/// The stored idle-GIF name comes back from config, so the
/// delete path must never let it escape the config folder.
fn is_plain_file_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', '\0'])
        && std::path::Path::new(name)
            .file_name()
            .is_some_and(|f| f.to_str() == Some(name))
}

/// Decode GIF bytes into capped, downscaled textures.
/// Returns Err with a user-readable reason on bad/oversize input.
///
/// Frames are decoded and downscaled ONE AT A TIME
/// (audit M14): previously all <=120 frames were collected
/// at native resolution first — a 2000x2000 GIF meant
/// ~1.9 GB transient. Now at most one native frame (canvas
/// capped at MAX_CANVAS_PX) exists beside the downscaled
/// textures.
pub fn load_idle_gif(ctx: &egui::Context, bytes: &[u8]) -> Result<IdleGif, String> {
    use image::{AnimationDecoder, ImageDecoder};
    if bytes.len() as u64 > MAX_GIF_BYTES {
        return Err("GIF is larger than 10 MB".into());
    }
    let decoder = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(bytes))
        .map_err(|_| "That file is not a valid GIF".to_string())?;
    let (cw, ch) = decoder.dimensions();
    if cw == 0 || ch == 0 || cw > MAX_CANVAS_PX || ch > MAX_CANVAS_PX {
        return Err("That GIF is too large".into());
    }
    let mut out: Vec<(egui::TextureHandle, Duration)> = Vec::new();
    let mut total = Duration::ZERO;
    for frame in decoder.into_frames().take(MAX_FRAMES) {
        let frame = frame.map_err(|_| "Could not decode that GIF".to_string())?;
        let (num, den) = frame.delay().numer_denom_ms();
        let delay = Duration::from_millis(clamp_delay_ms(num, den));
        total += delay;
        let img = frame.into_buffer();
        // A frame buffer larger than the canvas cap should
        // not happen, but never downscale-allocate blindly.
        if img.width() > MAX_CANVAS_PX || img.height() > MAX_CANVAS_PX {
            return Err("That GIF is too large".into());
        }
        let img = if img.width() > MAX_FRAME_PX || img.height() > MAX_FRAME_PX {
            image::imageops::resize(
                &img,
                MAX_FRAME_PX,
                MAX_FRAME_PX,
                image::imageops::FilterType::Triangle,
            )
        } else {
            img
        };
        let size = [img.width() as usize, img.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
        let tex = ctx.load_texture(
            format!("idle-gif-{}", out.len()),
            color,
            egui::TextureOptions::LINEAR,
        );
        out.push((tex, delay));
        // `img` (native frame) drops here, before the next
        // frame is decoded.
    }
    if out.is_empty() {
        return Err("That GIF has no frames".into());
    }
    Ok(IdleGif { frames: out, total })
}

/// Load an idle GIF from disk checking the size BEFORE
/// reading it (audit M14: the caller previously read the
/// whole file unbounded and only then hit the 10 MB check
/// in load_idle_gif). The read itself is also capped, so a
/// file that grows between metadata and read cannot blow
/// past the limit.
#[allow(dead_code)] // app.rs switch to this is a follow-up outside this pass
pub fn load_idle_gif_file(ctx: &egui::Context, path: &std::path::Path) -> Result<IdleGif, String> {
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if meta.len() > MAX_GIF_BYTES {
        return Err("GIF is larger than 10 MB".into());
    }
    let bytes = read_capped(path, MAX_GIF_BYTES)?;
    load_idle_gif(ctx, &bytes)
}

/// Read at most `cap` bytes; error if the file is larger.
fn read_capped(path: &std::path::Path, cap: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(cap + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > cap {
        return Err("GIF is larger than 10 MB".into());
    }
    Ok(bytes)
}

/// Validate + copy an uploaded GIF into the config folder.
/// Returns the stored file name for config.
pub fn store_idle_gif(src: &std::path::Path) -> Result<String, String> {
    // Size check before read, and the read is capped too
    // (audit M14).
    let meta = std::fs::metadata(src).map_err(|e| e.to_string())?;
    if meta.len() > MAX_GIF_BYTES {
        return Err("GIF is larger than 10 MB".into());
    }
    let bytes = read_capped(src, MAX_GIF_BYTES)?;
    if !is_gif_header(&bytes) {
        return Err("That file is not a GIF".into());
    }
    let dir = crate::config::config_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = "idle.gif".to_string();
    // Atomic-ish store: write a temp file in the same
    // folder, then rename over the old GIF, so a crash or
    // full disk mid-write cannot leave a truncated
    // idle.gif that fails to decode on every start.
    let tmp = dir.join("idle.gif.tmp");
    std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(&name)).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    Ok(name)
}

pub fn remove_idle_gif(name: &str) {
    if is_plain_file_name(name) {
        if let Err(e) = std::fs::remove_file(crate::config::config_dir().join(name)) {
            crate::log::warn(&format!("idle gif delete failed: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn delays(ms: &[u64]) -> Vec<Duration> {
        ms.iter().map(|m| Duration::from_millis(*m)).collect()
    }

    fn index_at(d: &[Duration], elapsed: Duration) -> Option<usize> {
        frame_index_at(d.iter().copied(), d.iter().sum(), elapsed)
    }

    #[test]
    fn caps_are_sane() {
        assert_eq!(MAX_FRAMES, 120);
        assert_eq!(MAX_GIF_BYTES, 10 * 1024 * 1024);
        assert_eq!(MAX_CANVAS_PX, 4096);
        // Worst-case decoded RAM stays bounded (~4.4 MB).
        let worst = MAX_FRAMES as u64 * MAX_FRAME_PX as u64 * MAX_FRAME_PX as u64 * 4;
        assert!(worst <= 5 * 1024 * 1024);
    }

    #[test]
    fn frame_index_walks_and_loops() {
        let d = delays(&[100, 200, 100]);
        let at = |ms| index_at(&d, Duration::from_millis(ms));
        assert_eq!(at(0), Some(0));
        assert_eq!(at(99), Some(0));
        assert_eq!(at(100), Some(1)); // boundary: next frame
        assert_eq!(at(299), Some(1));
        assert_eq!(at(300), Some(2));
        assert_eq!(at(399), Some(2));
        assert_eq!(at(400), Some(0)); // loop wraps
        assert_eq!(at(400 * 25 + 150), Some(1));
    }

    #[test]
    fn frame_index_degenerate_inputs() {
        let none: Vec<Duration> = vec![];
        assert_eq!(index_at(&none, Duration::ZERO), None);
        let zero = delays(&[0, 0]);
        assert_eq!(index_at(&zero, Duration::from_secs(5)), Some(0));
        let single = delays(&[50]);
        assert_eq!(index_at(&single, Duration::from_secs(60)), Some(0));
        // A zero-delay frame in the middle is skipped, not stuck on.
        let mixed = delays(&[100, 0, 100]);
        assert_eq!(index_at(&mixed, Duration::from_millis(100)), Some(2));
    }

    #[test]
    fn delay_clamping() {
        assert_eq!(clamp_delay_ms(0, 1), 100);
        assert_eq!(clamp_delay_ms(10, 1), 100);
        assert_eq!(clamp_delay_ms(19, 1), 100);
        assert_eq!(clamp_delay_ms(20, 1), 20);
        assert_eq!(clamp_delay_ms(100, 1), 100);
        assert_eq!(clamp_delay_ms(1, 0), 100); // zero denominator
        assert_eq!(clamp_delay_ms(200, 2), 100); // rational value
    }

    #[test]
    fn gif_header_check() {
        assert!(is_gif_header(b"GIF87a...."));
        assert!(is_gif_header(b"GIF89a...."));
        assert!(!is_gif_header(b"GIF8"));
        assert!(!is_gif_header(b"GIF80a...."));
        assert!(!is_gif_header(b"\x89PNG\r\n\x1a\n"));
        assert!(!is_gif_header(b""));
    }

    #[test]
    fn plain_file_name_guard() {
        assert!(is_plain_file_name("idle.gif"));
        assert!(!is_plain_file_name(""));
        assert!(!is_plain_file_name("."));
        assert!(!is_plain_file_name(".."));
        assert!(!is_plain_file_name("../brim.json"));
        assert!(!is_plain_file_name("..\\brim.json"));
        assert!(!is_plain_file_name("sub/idle.gif"));
        assert!(!is_plain_file_name("/etc/passwd"));
        assert!(!is_plain_file_name("C:\\idle.gif"));
    }
}
