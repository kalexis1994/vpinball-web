//! Cabinet-level output, separate from the emulated BSMT register file.
use vpw_audio::PeakLimiter;

// Leave about 1 dB for interpolation and downstream mixing. Decay the
// detector by 6 dB/s, so the gain recovers smoothly between loud passages.
const CEILING: f32 = 0.89;

pub(super) struct Playback {
    gain: f32,
    limiter: PeakLimiter,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            gain: 1.0,
            limiter: PeakLimiter::new(CEILING, 1.0, 24000.0),
        }
    }
}

impl Playback {
    pub fn reset(&mut self) {
        self.limiter.reset();
    }

    pub fn set_gain(&mut self, gain: f32) {
        assert!(gain.is_finite() && gain >= 0.0);
        self.gain = gain;
    }

    pub fn set_rate(&mut self, rate: f64) {
        self.limiter.set_rate(rate);
    }

    pub fn process(&mut self, (left, right): (i32, i32)) -> f32 {
        let sample = (left as f32 + right as f32) * (self.gain / 65536.0);
        sample * self.limiter.gain_for_peak(sample.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_down_the_wide_signal_before_limiting() {
        let mut playback = Playback::default();
        assert_eq!(playback.process((48000, -48000)), 0.0);
        assert_eq!(playback.process((48000, -15232)), 0.5);
        assert_eq!(playback.process((-8192, -8192)), -0.25);
    }

    #[test]
    fn peaks_reduce_gain_immediately_then_release_at_the_chip_rate() {
        for rate in [24000, 32000] {
            let mut playback = Playback::default();
            playback.set_rate(f64::from(rate));
            let peak = playback.process((-65536, -65536));
            assert!((peak + CEILING).abs() < 0.00001);
            let quiet = (8192, 8192);
            let first = playback.process(quiet);
            for _ in 0..rate {
                playback.process(quiet);
            }
            assert!((playback.process(quiet) - 2.0 * first).abs() < 0.001);
            playback.reset();
            assert_eq!(playback.process(quiet), 0.25);
        }
    }
}
