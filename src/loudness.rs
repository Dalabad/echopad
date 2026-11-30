//! Loudness analysis: how much to scale a sound so all sounds play at a similar level.

/// Target loudness as RMS amplitude (about -20 dBFS): typical clips need little change.
pub const TARGET_RMS: f32 = 0.1;
/// Windows quieter than this (about -50 dBFS) count as silence and are ignored.
const SILENCE_MS: f32 = 1e-5;
const MIN_GAIN: f32 = 0.05;
const MAX_GAIN: f32 = 8.0;

/// Gain that brings interleaved `samples` to `TARGET_RMS`, measured over 50 ms windows
/// with silence skipped, and capped so the loudest peak does not clip.
pub fn gain_for(samples: impl Iterator<Item = f32>, channels: usize, sample_rate: u32) -> f32 {
    let window = (sample_rate as usize / 20).max(1) * channels.max(1);
    let (mut sum, mut n, mut peak) = (0f64, 0usize, 0f32);
    let (mut loud_sum, mut loud_windows) = (0f64, 0usize);
    let mut close = |sum: f64, n: usize| {
        if n > 0 {
            let ms = (sum / n as f64) as f32;
            if ms > SILENCE_MS {
                loud_sum += ms as f64;
                loud_windows += 1;
            }
        }
    };
    for s in samples {
        peak = peak.max(s.abs());
        sum += (s as f64) * (s as f64);
        n += 1;
        if n == window {
            close(sum, n);
            sum = 0.;
            n = 0;
        }
    }
    close(sum, n);
    if loud_windows == 0 {
        return 1.0;
    }
    let rms = ((loud_sum / loud_windows as f64) as f32).sqrt();
    let no_clip = if peak > 0. { 1. / peak } else { MAX_GAIN };
    (TARGET_RMS / rms).min(no_clip).clamp(MIN_GAIN, MAX_GAIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(amp: f32, secs: f32) -> Vec<f32> {
        let sr = 8000.;
        (0..(sr * secs) as usize).map(|i| amp * (i as f32 * 440. * std::f32::consts::TAU / sr).sin()).collect()
    }

    #[test]
    fn loud_sound_is_turned_down_and_quiet_up() {
        let loud = gain_for(sine(0.9, 1.).into_iter(), 1, 8000);
        let quiet = gain_for(sine(0.02, 1.).into_iter(), 1, 8000);
        assert!(loud < 0.3, "loud gain {loud}");
        assert!(quiet > 3.0, "quiet gain {quiet}");
        // After gain both land near the target RMS (sine RMS = amp / sqrt 2).
        for (amp, g) in [(0.9, loud), (0.02, quiet)] {
            let rms = amp / 2f32.sqrt() * g;
            assert!((rms - TARGET_RMS).abs() < 0.01, "rms {rms}");
        }
    }

    #[test]
    fn silence_does_not_drag_loudness_down() {
        let mut s = sine(0.5, 1.);
        s.extend(std::iter::repeat_n(0., 8000 * 5));
        let with_gap = gain_for(s.into_iter(), 1, 8000);
        let without = gain_for(sine(0.5, 1.).into_iter(), 1, 8000);
        assert!((with_gap - without).abs() < 0.01);
    }

    #[test]
    fn gain_never_clips_peaks() {
        // Mostly quiet with one full-scale spike: boosting it would clip.
        let mut s = sine(0.01, 1.);
        s[100] = 1.0;
        assert!(gain_for(s.into_iter(), 1, 8000) <= 1.0);
    }

    #[test]
    fn pure_silence_keeps_unity_gain() {
        assert_eq!(gain_for(std::iter::repeat_n(0., 8000), 1, 8000), 1.0);
    }
}
