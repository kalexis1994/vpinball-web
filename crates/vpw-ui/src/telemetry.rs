//! Frame pacing for the in-game monitor. Keep timestamps in the engine so
//! the host's slower UI refresh cannot erase individual stalls.
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MonitorMode {
    #[default]
    Off,
    Minimal,
    Compact,
    Full,
}

impl MonitorMode {
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Minimal,
            Self::Minimal => Self::Compact,
            Self::Compact => Self::Full,
            Self::Full => Self::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Minimal => "Minimal",
            Self::Compact => "Compact",
            Self::Full => "Full",
        }
    }
}

impl From<bool> for MonitorMode {
    fn from(enabled: bool) -> Self {
        if enabled { Self::Full } else { Self::Off }
    }
}

const WINDOW: usize = 120;

#[derive(Default)]
pub struct FrameHistory {
    last_ms: Option<f64>,
    pub(crate) times_ms: VecDeque<f32>,
}

pub(crate) struct FrameSummary {
    pub fps: f32,
    pub mean_ms: f32,
    pub peak_ms: f32,
    pub low_fps: f32,
}

impl FrameHistory {
    pub fn interrupt(&mut self) {
        self.last_ms = None;
    }

    pub fn present(&mut self, now_ms: f64) {
        if !now_ms.is_finite() || self.last_ms.is_some_and(|last| now_ms <= last) {
            return;
        }
        let Some(last) = self.last_ms.replace(now_ms) else {
            return;
        };
        if self.times_ms.len() == WINDOW {
            self.times_ms.pop_front();
        }
        self.times_ms.push_back((now_ms - last) as f32);
    }

    pub(crate) fn summary(&self) -> Option<FrameSummary> {
        let n = self.times_ms.len();
        if n == 0 {
            return None;
        }
        let mean_ms = self.times_ms.iter().rev().take(60).sum::<f32>() / n.min(60) as f32;
        let mut sorted = [0.; WINDOW];
        for (sample, time) in sorted.iter_mut().zip(&self.times_ms) {
            *sample = *time;
        }
        sorted[..n].sort_unstable_by(f32::total_cmp);
        let p99 = sorted[(99 * n).div_ceil(100) - 1];
        Some(FrameSummary {
            fps: 1000. / mean_ms,
            mean_ms,
            peak_ms: sorted[n - 1],
            low_fps: 1000. / p99,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacing_uses_real_frames_and_ignores_pauses() {
        let mut history = FrameHistory::default();
        history.present(0.);
        history.present(500.);
        history.interrupt();
        history.present(10_000.);
        history.present(10_000.);
        history.present(10_080.);
        history.present(10_120.);
        for i in 1..=118 {
            history.present(10_120. + 10. * i as f64);
        }
        let summary = history.summary().unwrap();
        assert_eq!(history.times_ms.len(), WINDOW);
        assert_eq!(summary.fps, 100.);
        assert_eq!(summary.low_fps, 25.);
        assert_eq!(summary.peak_ms, 80.);
    }
}
