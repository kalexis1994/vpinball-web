//! A sample peak limiter with immediate attack and exponential release.

pub struct PeakLimiter {
    ceiling: f32,
    peak: f32,
    release_half_life_seconds: f64,
    rate: f64,
    release: f32,
}

impl PeakLimiter {
    pub fn new(ceiling: f32, release_half_life_seconds: f64, rate: f64) -> Self {
        assert!(ceiling > 0.0 && ceiling <= 1.0);
        assert!(release_half_life_seconds > 0.0);
        let mut limiter = Self {
            ceiling,
            peak: ceiling,
            release_half_life_seconds,
            rate: 0.0,
            release: 1.0,
        };
        limiter.set_rate(rate);
        limiter
    }

    pub fn reset(&mut self) {
        self.peak = self.ceiling;
    }

    pub fn set_rate(&mut self, rate: f64) {
        assert!(rate > 0.0);
        if self.rate != rate {
            self.rate = rate;
            self.release = 0.5_f64.powf(1.0 / (rate * self.release_half_life_seconds)) as f32;
        }
    }

    /// Call once per frame with the maximum absolute channel value.
    /// Apply the same gain to every channel to preserve stereo placement.
    #[inline]
    pub fn gain_for_peak(&mut self, peak: f32) -> f32 {
        self.peak = (self.peak * self.release).max(peak).max(self.ceiling);
        if self.peak > self.ceiling {
            self.ceiling / self.peak
        } else {
            1.0
        }
    }
}
