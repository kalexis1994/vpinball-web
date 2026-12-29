//! Player output after the emulated sound board and before user volume.
use crate::PeakLimiter;

// Leave about 1 dB for interpolation and downstream mixing. Decay the
// detector by 6 dB/s, so the gain recovers smoothly between loud passages.
const CEILING: f32 = 0.89;

pub struct CabinetPlayback {
    gain: f32,
    limiter: PeakLimiter,
}

impl Default for CabinetPlayback {
    fn default() -> Self {
        Self {
            gain: 1.0,
            limiter: PeakLimiter::new(CEILING, 1.0, 24000.0),
        }
    }
}

impl CabinetPlayback {
    pub fn with_gain(gain: f32) -> Self {
        let mut playback = Self::default();
        playback.set_gain(gain);
        playback
    }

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

    /// Accept unclipped stereo in signed 16-bit units from the BSMT accumulator.
    pub fn process_stereo_pcm(&mut self, (left, right): (i32, i32)) -> f32 {
        self.process_mono((left as f32 + right as f32) / 65536.0)
    }

    /// Accept a normalized sample, including any overshoot from resampling.
    pub fn process_mono(&mut self, input: f32) -> f32 {
        let sample = input * self.gain;
        sample * self.limiter.gain_for_peak(sample.abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_down_the_wide_signal_before_limiting() {
        let mut playback = CabinetPlayback::default();
        assert_eq!(playback.process_stereo_pcm((48000, -48000)), 0.0);
        assert_eq!(playback.process_stereo_pcm((48000, -15232)), 0.5);
        assert_eq!(playback.process_stereo_pcm((-8192, -8192)), -0.25);
    }

    #[test]
    fn peaks_reduce_gain_immediately_then_release_at_the_chip_rate() {
        for rate in [24000, 32000] {
            let mut playback = CabinetPlayback::default();
            playback.set_rate(f64::from(rate));
            let peak = playback.process_mono(-2.0);
            assert!((peak + CEILING).abs() < 0.00001);
            let quiet = 0.25;
            let first = playback.process_mono(quiet);
            for _ in 0..rate {
                playback.process_mono(quiet);
            }
            assert!((playback.process_mono(quiet) - 2.0 * first).abs() < 0.001);
            playback.reset();
            assert_eq!(playback.process_mono(quiet), 0.25);
        }
    }
}
