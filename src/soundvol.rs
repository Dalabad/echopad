//! Per-sound gain slider math in decibels (kept out of the UI so it can be tested anywhere).

/// Slider range in dB. 0 dB leaves the sound unchanged.
pub const MIN_DB: f32 = -24.0;
pub const MAX_DB: f32 = 12.0;
/// Values are rounded to this step.
const STEP_DB: f32 = 0.5;
/// Values this close to 0 dB snap to exactly 0 dB.
const SNAP_DB: f32 = 0.75;

/// Gain in dB for a pointer at `x` over a track starting at `left` and `width` wide.
pub fn db_at(x: f32, left: f32, width: f32) -> f32 {
    if width <= 0. {
        return 0.0;
    }
    let f = ((x - left) / width).clamp(0., 1.);
    let db = ((MIN_DB + f * (MAX_DB - MIN_DB)) / STEP_DB).round() * STEP_DB;
    if db.abs() < SNAP_DB { 0.0 } else { db }
}

/// Position of `db` along the track, 0..=1.
pub fn fraction(db: f32) -> f32 {
    ((db - MIN_DB) / (MAX_DB - MIN_DB)).clamp(0., 1.)
}

/// Linear amplitude factor for `db` (+6 dB is about 2x, -6 dB about 0.5x).
pub fn multiplier(db: f32) -> f32 {
    10f32.powf(db / 20.)
}

pub fn label(db: f32) -> String {
    let num = if db.fract() == 0. { format!("{}", db.abs() as i32) } else { format!("{:.1}", db.abs()) };
    let sign = if db > 0. { "+" } else if db < 0. { "-" } else { "" };
    format!("{sign}{num} dB")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_track_position_to_db() {
        assert_eq!(db_at(0., 0., 360.), MIN_DB);
        assert_eq!(db_at(360., 0., 360.), MAX_DB);
        // 0 dB sits two thirds of the way along (-24..+12).
        assert_eq!(db_at(240., 0., 360.), 0.0);
        assert_eq!(db_at(120., 0., 360.), -12.0);
        // Offset track and pointer beyond the ends.
        assert_eq!(db_at(250., 10., 360.), 0.0);
        assert_eq!(db_at(-50., 0., 360.), MIN_DB);
        assert_eq!(db_at(999., 0., 360.), MAX_DB);
    }

    #[test]
    fn rounds_to_half_db_and_snaps_to_zero() {
        assert_eq!(db_at(245., 0., 360.), 0.0); // +0.5 dB snaps
        assert_eq!(db_at(250., 0., 360.), 1.0);
        assert_eq!(db_at(195., 0., 360.), -4.5);
    }

    #[test]
    fn zero_width_track_is_safe() {
        assert_eq!(db_at(10., 0., 0.), 0.0);
    }

    #[test]
    fn multiplier_follows_decibels() {
        assert_eq!(multiplier(0.), 1.0);
        assert!((multiplier(6.) - 1.995).abs() < 0.01);
        assert!((multiplier(-20.) - 0.1).abs() < 1e-4);
    }

    #[test]
    fn fraction_and_label() {
        assert_eq!(fraction(MIN_DB), 0.0);
        assert_eq!(fraction(MAX_DB), 1.0);
        assert_eq!(fraction(99.), 1.0);
        assert_eq!(label(0.), "0 dB");
        assert_eq!(label(3.), "+3 dB");
        assert_eq!(label(-4.5), "-4.5 dB");
    }
}
