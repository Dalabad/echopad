//! Geometry for the playback progress border drawn around a card.

use std::f32::consts::{FRAC_PI_2, PI};

const ARC_STEPS: usize = 8;

/// Full outline of a `w`×`h` rounded rect with corner radius `r`, as a closed polyline
/// starting at the top-center and running clockwise (y grows downwards).
fn outline(w: f32, h: f32, r: f32) -> Vec<(f32, f32)> {
    let r = r.clamp(0., w.min(h) / 2.);
    // (corner center, start angle) for top-right, bottom-right, bottom-left, top-left.
    let corners = [
        ((w - r, r), -FRAC_PI_2),
        ((w - r, h - r), 0.),
        ((r, h - r), FRAC_PI_2),
        ((r, r), PI),
    ];
    let mut pts = vec![(w / 2., 0.)];
    for ((cx, cy), a0) in corners {
        for i in 0..=ARC_STEPS {
            let a = a0 + FRAC_PI_2 * i as f32 / ARC_STEPS as f32;
            pts.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    pts.push((w / 2., 0.));
    pts
}

fn dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
}

/// The first `frac` (0..=1) of the outline, as polyline points relative to the rect's
/// top-left corner. Fewer than 2 points means there is nothing to draw.
pub fn progress_outline(w: f32, h: f32, r: f32, frac: f32) -> Vec<(f32, f32)> {
    let full = outline(w, h, r);
    let total: f32 = full.windows(2).map(|p| dist(p[0], p[1])).sum();
    let mut left = total * frac.clamp(0., 1.);
    let mut out = vec![full[0]];
    for seg in full.windows(2) {
        let len = dist(seg[0], seg[1]);
        if left <= 0. {
            break;
        }
        if len <= left {
            out.push(seg[1]);
            left -= len;
        } else {
            let t = left / len;
            out.push((seg[0].0 + (seg[1].0 - seg[0].0) * t, seg[0].1 + (seg[1].1 - seg[0].1) * t));
            break;
        }
    }
    if out.len() < 2 { vec![] } else { out }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: (f32, f32), b: (f32, f32)) -> bool {
        dist(a, b) < 0.01
    }

    #[test]
    fn zero_is_empty() {
        assert!(progress_outline(100., 50., 10., 0.).is_empty());
    }

    #[test]
    fn full_loop_returns_to_start() {
        let p = progress_outline(100., 50., 10., 1.0);
        assert!(close(p[0], (50., 0.)));
        assert!(close(*p.last().unwrap(), (50., 0.)));
    }

    #[test]
    fn square_corners_quarter_is_top_right_then_down() {
        // Perimeter 400 for a 100x100 square; a quarter (100) from top-center ends at (100, 50).
        let p = progress_outline(100., 100., 0., 0.25);
        assert!(close(*p.last().unwrap(), (100., 50.)), "{:?}", p.last());
    }

    #[test]
    fn half_ends_at_bottom_center() {
        let p = progress_outline(120., 80., 12., 0.5);
        assert!(close(*p.last().unwrap(), (60., 80.)), "{:?}", p.last());
    }

    #[test]
    fn out_of_range_is_clamped() {
        assert_eq!(progress_outline(10., 10., 2., 2.0), progress_outline(10., 10., 2., 1.0));
        assert!(progress_outline(10., 10., 2., -1.0).is_empty());
    }
}
