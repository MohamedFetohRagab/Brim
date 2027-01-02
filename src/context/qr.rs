//! Local QR code generation.
//!
//! Uses the `qrcode` crate with default features off: pure
//! Rust, no image/svg encoders, zero transitive dependencies.
//! Generation is fully local — the payload never leaves the
//! machine (important when the payload is a link the user
//! copied, and the reason sensitive content is never offered
//! a QR action at all; see `actions.rs`).

use qrcode::{Color, EcLevel, QrCode};

/// Largest payload we will encode. QR codes can physically
/// hold ~2.9 KB, but past ~1 KB the module density makes
/// scanning from a small notch unreliable, so we refuse
/// instead of showing an unscannable code.
pub const MAX_QR_BYTES: usize = 1024;

/// Encode `data` as a QR module matrix: `true` = dark module,
/// row-major (`matrix[y][x]`), square, **without** a quiet
/// zone — the renderer must add the standard 4-module white
/// border or scanners may fail to read it.
///
/// Errors on empty input or input over [`MAX_QR_BYTES`].
pub fn qr_matrix(data: &str) -> Result<Vec<Vec<bool>>, String> {
    if data.is_empty() {
        return Err("QR payload is empty".to_string());
    }
    if data.len() > MAX_QR_BYTES {
        return Err(format!(
            "QR payload is {} bytes; limit is {MAX_QR_BYTES}",
            data.len()
        ));
    }
    let code = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::M)
        .map_err(|e| format!("QR encoding failed: {e}"))?;
    let width = code.width();
    Ok((0..width)
        .map(|y| (0..width).map(|x| code[(x, y)] == Color::Dark).collect())
        .collect())
}

/// Render a QR matrix to PNG bytes (white quiet zone,
/// integer module scale) for "Save QR as image".
pub fn qr_png(matrix: &[Vec<bool>], scale: u32) -> Result<Vec<u8>, String> {
    use image::ImageEncoder;
    let n = matrix.len() as u32;
    if n == 0 || scale == 0 {
        return Err("empty QR matrix".to_string());
    }
    let quiet = 4u32;
    let side = (n + quiet * 2) * scale;
    let mut rgba = vec![255u8; (side * side * 4) as usize];
    for (y, row) in matrix.iter().enumerate() {
        for (x, dark) in row.iter().enumerate() {
            if !dark {
                continue;
            }
            let px = (x as u32 + quiet) * scale;
            let py = (y as u32 + quiet) * scale;
            for dy in 0..scale {
                for dx in 0..scale {
                    let i = (((py + dy) * side + px + dx) * 4) as usize;
                    rgba[i] = 0;
                    rgba[i + 1] = 0;
                    rgba[i + 2] = 0;
                }
            }
        }
    }
    let mut out = Vec::new();
    image::codecs::png::PngEncoder::new(&mut out)
        .write_image(&rgba, side, side, image::ExtendedColorType::Rgba8)
        .map_err(|e| format!("PNG encode failed: {e}"))?;
    Ok(out)
}

/// Save QR PNG under Pictures\\Brim (same default folder as
/// Camera). Returns the saved path. Explicit user action only.
pub fn save_qr_png(matrix: &[Vec<bool>]) -> Result<std::path::PathBuf, String> {
    let png = qr_png(matrix, 12)?;
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map_err(|_| "no home folder".to_string())?;
    let dir = std::path::Path::new(&home).join("Pictures").join("Brim");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("brim-qr-{stamp}.png"));
    std::fs::write(&path, png).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_square_matrix_with_finder_patterns() {
        let m = qr_matrix("https://example.com").unwrap();
        assert!(m.len() >= 21);
        assert!(m.iter().all(|row| row.len() == m.len()));
        // Finder pattern centres are dark at (3,3) and the
        // mirrored corners.
        assert!(m[3][3]);
        assert!(m[3][m.len() - 4]);
        assert!(m[m.len() - 4][3]);
        assert!(m[0][0] && m[0][6] && m[6][0]);
    }

    #[test]
    fn rejects_empty_and_oversized() {
        assert!(qr_matrix("").is_err());
        assert!(qr_matrix(&"a".repeat(MAX_QR_BYTES + 1)).is_err());
        assert!(qr_matrix(&"a".repeat(MAX_QR_BYTES)).is_ok());
    }

    #[test]
    fn png_has_signature() {
        let m = qr_matrix("https://example.com").unwrap();
        let png = qr_png(&m, 4).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    }

    #[test]
    fn unicode_payload() {
        assert!(qr_matrix("https://example.com/القاهرة").is_ok());
    }
}
