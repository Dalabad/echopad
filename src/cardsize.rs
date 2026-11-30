//! Uniform card art size, derived from the largest image any sound uses.

use std::path::Path;

/// Art size (width, height) in px when no sound has a readable image.
pub const DEFAULT_ART: (f32, f32) = (184., 120.);
/// Upper bound so one huge photo does not blow up every card.
const MAX_ART: (f32, f32) = (320., 240.);
/// Lower bound so the name, burger and hotkey label still fit.
const MIN_ART: (f32, f32) = (140., 80.);

/// Pixel dimensions of an image file, read from its header only.
pub fn image_dims(path: &Path) -> Option<(u32, u32)> {
    let s = imagesize::size(path).ok()?;
    Some((s.width as u32, s.height as u32))
}

/// Art size for all cards: the largest image (by area), scaled down to fit
/// `MAX_ART` keeping its aspect ratio, then clamped to `MIN_ART`.
pub fn art_size(dims: impl IntoIterator<Item = (u32, u32)>) -> (f32, f32) {
    let Some((w, h)) = dims
        .into_iter()
        .filter(|&(w, h)| w > 0 && h > 0)
        .max_by_key(|&(w, h)| w as u64 * h as u64)
    else {
        return DEFAULT_ART;
    };
    let (w, h) = (w as f32, h as f32);
    let scale = (MAX_ART.0 / w).min(MAX_ART.1 / h).min(1.0);
    ((w * scale).round().max(MIN_ART.0), (h * scale).round().max(MIN_ART.1))
}

/// Cards per row the main window opens wide enough for.
pub const COLUMNS: f32 = 5.;
/// Grid gap (`gap_4`) and the grid's padding on each side (`p_6`), in px.
const GRID_GAP: f32 = 16.;
const GRID_PAD: f32 = 24.;
/// Slack for rounding and the window frame, so the last card never wraps.
const SLACK: f32 = 16.;
/// Never open narrower than this, so the toolbar fits on one line.
const MIN_WINDOW_W: f32 = 1000.;

/// Window width that fits `COLUMNS` cards of art width `art_w` on one row.
pub fn window_width(art_w: f32) -> f32 {
    (COLUMNS * art_w + (COLUMNS - 1.) * GRID_GAP + 2. * GRID_PAD + SLACK).max(MIN_WINDOW_W)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_fits_five_columns() {
        // 5*184 + 4*16 + 2*24 + 16 = 1048
        assert_eq!(window_width(DEFAULT_ART.0), 1048.);
        assert_eq!(window_width(320.), 1728.);
        assert_eq!(window_width(MIN_ART.0), 1000.); // toolbar floor
    }

    #[test]
    fn no_images_gives_default() {
        assert_eq!(art_size([]), DEFAULT_ART);
        assert_eq!(art_size([(0, 10)]), DEFAULT_ART);
    }

    #[test]
    fn largest_by_area_wins() {
        assert_eq!(art_size([(200, 100), (150, 120), (140, 140)]), (200., 100.));
    }

    #[test]
    fn huge_image_scales_to_fit_keeping_aspect() {
        assert_eq!(art_size([(1920, 1080)]), (320., 180.));
        assert_eq!(art_size([(1000, 2000)]), (140., 240.)); // 120 wide clamps to min
    }

    #[test]
    fn tiny_image_clamps_to_min() {
        assert_eq!(art_size([(32, 32)]), MIN_ART);
    }

    #[test]
    fn reads_png_header() {
        let dir = std::env::temp_dir().join(format!("echopad-img-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.png");
        // Minimal PNG signature + IHDR chunk declaring 300x150.
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&300u32.to_be_bytes());
        png.extend_from_slice(&150u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        std::fs::write(&p, png).unwrap();
        assert_eq!(image_dims(&p), Some((300, 150)));
        assert_eq!(image_dims(&dir.join("missing.png")), None);
        std::fs::remove_dir_all(dir).ok();
    }
}
