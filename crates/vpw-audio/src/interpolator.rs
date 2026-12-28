//! Streaming windowed-sinc interpolation for upsampling pinball DACs.
//! PinMAME uses libsamplerate's sinc path in src/sound/mixer.c. Keep one
//! shared phase table for the fixed-rate board streams on native and WASM.
use std::sync::LazyLock;

const TAPS: usize = 40;
const PHASES: usize = 256;
static KERNELS: LazyLock<Vec<[f32; TAPS]>> = LazyLock::new(|| {
    use std::f64::consts::PI;
    (0..PHASES)
        .map(|phase| {
            let offset = (TAPS / 2 - 1) as f64 + phase as f64 / PHASES as f64;
            let kernel: [f64; TAPS] = std::array::from_fn(|tap| {
                let x = tap as f64 - offset;
                let angle = PI * x / (TAPS / 2) as f64;
                // Blackman window, with a transition band below Nyquist.
                let window = 0.42 + 0.5 * angle.cos() + 0.08 * (2. * angle).cos();
                let sinc = if x == 0. {
                    0.9
                } else {
                    (PI * 0.9 * x).sin() / (PI * x)
                };
                window * sinc
            });
            let sum = kernel.iter().sum::<f64>();
            kernel.map(|weight| (weight / sum) as f32)
        })
        .collect()
});

pub struct Interpolator<const CHANNELS: usize> {
    // Mirroring the delay line makes the dot product contiguous at wrap.
    history: [[f32; CHANNELS]; TAPS * 2],
    oldest: usize,
}
impl<const N: usize> Default for Interpolator<N> {
    fn default() -> Self {
        Self {
            history: [[0.; N]; TAPS * 2],
            oldest: 0,
        }
    }
}
impl<const N: usize> Interpolator<N> {
    pub fn push(&mut self, frame: [f32; N]) {
        self.history[self.oldest] = frame;
        self.history[self.oldest + TAPS] = frame;
        self.oldest = (self.oldest + 1) % TAPS;
    }
    /// Fraction of the current input interval, delayed by half a kernel.
    pub fn at(&self, fraction: f32) -> [f32; N] {
        let phase = ((fraction * PHASES as f32) as usize).min(PHASES - 1);
        let weights = &KERNELS[phase];
        let mut frame = [0.; N];
        for (input, weight) in self.history[self.oldest..self.oldest + TAPS]
            .iter()
            .zip(weights)
        {
            for (out, sample) in frame.iter_mut().zip(input) {
                *out += sample * weight;
            }
        }
        frame
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dc_gain_and_channel_isolation_survive_wraparound() {
        let mut filter = Interpolator::default();
        for _ in 0..TAPS * 3 + 7 {
            filter.push([0.625, 0.]);
        }
        for phase in 0..PHASES {
            let [left, right] = filter.at(phase as f32 / PHASES as f32);
            assert!((left - 0.625).abs() < 1e-6);
            assert_eq!(right, 0.);
        }
    }

    #[test]
    fn high_frequency_interpolation_tracks_the_known_signal_better_than_linear() {
        let mut filter = Interpolator::default();
        let signal = |t: f32| (std::f32::consts::TAU * 0.32 * t).sin();
        let mut errors = [0f32; 2];
        for i in 0..1000 {
            filter.push([signal(i as f32)]);
            if i >= TAPS {
                let t = (i - TAPS / 2) as f32;
                let reference = signal(t + 0.5);
                errors[0] += (reference - filter.at(0.5)[0]).powi(2);
                errors[1] += (reference - 0.5 * (signal(t) + signal(t + 1.))).powi(2);
            }
        }
        assert!(errors[0] < errors[1] * 0.001, "{errors:?}");
    }
}
