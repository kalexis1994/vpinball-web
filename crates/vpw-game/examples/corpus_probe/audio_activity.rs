//! Comparable 60 Hz windows for the Rust mixer input and PinMAME's
//! audio callback. Retain only aggregate levels and long gaps.
use serde_json::json;
use vpw_game::AUDIO_RATE;

#[derive(Default)]
pub(super) struct Activity {
    phase: u32,
    blocks: u32,
    active: u32,
    first: Option<u32>,
    peak: [u16; 2],
    window: [u16; 2],
    quiet: u32,
    gaps: Vec<[u32; 2]>,
}

impl Activity {
    pub fn observe(&mut self, queue: &[[f32; 2]], count: usize) {
        for i in 0..count {
            let frame = queue.get(i).copied().unwrap_or_default();
            for (maximum, value) in self.window.iter_mut().zip(frame) {
                *maximum = (*maximum).max((value.abs() * 32768.) as u16);
            }
            self.phase += 60;
            if self.phase >= AUDIO_RATE {
                self.phase -= AUDIO_RATE;
                self.finish_block();
            }
        }
    }

    fn finish_block(&mut self) {
        for (maximum, level) in self.peak.iter_mut().zip(self.window) {
            *maximum = (*maximum).max(level);
        }
        if self.window.iter().any(|&level| level > 10) {
            if self.first.is_some() && self.quiet >= 7 {
                self.gaps.push([self.blocks - self.quiet, self.quiet]);
            }
            self.first.get_or_insert(self.blocks);
            self.active += 1;
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        self.window = [0; 2];
        self.blocks += 1;
    }

    pub fn report(&self) -> serde_json::Value {
        json!({
            "frames":self.blocks, "active":self.active, "first":self.first,
            "peak":self.peak, "quiet_runs":self.gaps, "trailing_quiet":self.quiet
        })
    }
}

#[test]
fn activity_excludes_initial_silence_and_survives_split_buffers() {
    let mut monitor = Activity::default();
    let block = (AUDIO_RATE / 60) as usize;
    monitor.observe(&[], block * 2);
    monitor.observe(&[[0., 0.25]], 1);
    monitor.observe(&[], block * 8 - 1);
    monitor.observe(&[[0.5, 0.]], block);
    assert_eq!(monitor.first, Some(2));
    assert_eq!(monitor.active, 2);
    assert_eq!(monitor.gaps, [[3, 7]]);
    assert_eq!(monitor.peak, [16384, 8192]);
}
