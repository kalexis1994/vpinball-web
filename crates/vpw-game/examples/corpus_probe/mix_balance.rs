//! Compare gameplay bus levels over exactly the same output frames.
use serde_json::{Value, json};

#[derive(Default)]
struct StereoLevel {
    sum: [f64; 2],
    sum_squares: f64,
    peak: f32,
}

impl StereoLevel {
    fn observe(&mut self, frame: [f32; 2]) {
        for (sum, sample) in self.sum.iter_mut().zip(frame) {
            self.peak = self.peak.max(sample.abs());
            let sample = f64::from(sample);
            *sum += sample;
            self.sum_squares += sample * sample;
        }
    }

    fn rms(&self, frames: u64) -> f64 {
        let n = frames.max(1) as f64;
        let dc = self.sum.map(|sum| (sum / n).powi(2));
        ((self.sum_squares / n - dc[0] - dc[1]).max(0.) * 0.5).sqrt()
    }
}

#[derive(Default)]
pub(super) struct MixBalance {
    board: StereoLevel,
    table: StereoLevel,
    frames: u64,
    reduced: u64,
    max_reduction: f32,
}

impl MixBalance {
    pub(super) fn observe(&mut self, board: [f32; 2], table: [f32; 2], gain: f32) {
        self.board.observe(board);
        self.table.observe(table);
        self.frames += 1;
        self.reduced += u64::from(gain < 0.9);
        self.max_reduction = self.max_reduction.max(1. - gain);
    }

    pub(super) fn has_table_signal(&self) -> bool {
        // A constant sample is silent even when its peak is high.
        self.table.rms(self.frames) * 32768. >= 1.
    }

    pub(super) fn report(&self, table_volume: f32) -> Value {
        let board = self.board.rms(self.frames);
        let table = self.table.rms(self.frames);
        let relative = (board > 0. && table > 0.).then(|| 20. * (table / board).log10());
        json!({
            "table_volume":table_volume,
            "frames":self.frames, "board_rms_pcm16":board * 32768.,
            "table_rms_pcm16":table * 32768., "table_over_board_db":relative,
            "table_peak":self.table.peak, "board_peak":self.board.peak,
            "frames_reduced_over_10_percent":self.reduced,
            "max_gain_reduction":self.max_reduction
        })
    }
}

#[test]
fn balance_rejects_dc_per_channel_and_counts_limiter_reduction() {
    let mut mix = MixBalance::default();
    assert!(mix.report(1.)["table_over_board_db"].is_null());
    for signal in [-0.25, 0.25] {
        mix.observe(
            [signal; 2],
            [0.25 + signal * 2., -0.25 + signal * 2.],
            if signal > 0. { 0.75 } else { 1. },
        );
    }
    let result = mix.report(1.);
    assert_eq!(result["board_rms_pcm16"], 8192.);
    assert_eq!(result["table_rms_pcm16"], 16384.);
    assert!((result["table_over_board_db"].as_f64().unwrap() - 6.0206).abs() < 0.001);
    assert_eq!(result["frames_reduced_over_10_percent"], 1);
    assert!(mix.has_table_signal());
}

#[test]
fn loud_rom_cannot_mask_a_silent_or_stuck_table_channel() {
    let mut mix = MixBalance::default();
    for sample in [-0.8, 0.8] {
        mix.observe([sample; 2], [0.25, -0.25], 1.);
    }
    assert!(!mix.has_table_signal());
    assert!(mix.report(1.)["table_over_board_db"].is_null());
}
