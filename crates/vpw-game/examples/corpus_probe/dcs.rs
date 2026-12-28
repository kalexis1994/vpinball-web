//! Monitor the DAC separately from mechanical sounds. WPC can write the reset
//! register hundreds of times during one reset, so measure the actual gap.
use vpw_wpc::dcs::AudioStats;

#[derive(Default)]
pub(super) struct Monitor {
    initial: Option<AudioStats>,
    reset_writes: u32,
    last_nonzero: u64,
    reset_at: Option<u32>,
    resumed_at: Option<u32>,
}

impl Monitor {
    pub fn start(&mut self, stats: Option<AudioStats>) {
        if self.initial.is_none()
            && let Some(stats) = stats
        {
            self.initial = Some(stats);
            self.reset_writes = stats.resets;
            self.last_nonzero = stats.nonzero;
        }
    }

    pub fn observe(&mut self, tick: u32, stats: AudioStats) {
        if self.initial.is_none() {
            return;
        }
        if self.reset_writes != stats.resets {
            self.reset_at = Some(tick);
            self.resumed_at = None;
            self.reset_writes = stats.resets;
        } else if self.reset_at.is_some() && stats.nonzero > self.last_nonzero {
            self.resumed_at.get_or_insert(tick);
        }
        self.last_nonzero = stats.nonzero;
    }

    pub fn report(&self, stats: AudioStats) -> serde_json::Value {
        serde_json::json!({
            "board": "DCS",
            "samples": stats.samples,
            "peak": stats.peak,
            "nonzero": stats.nonzero,
            "commands": stats.commands,
            "overruns": stats.overruns,
            "replies": stats.replies,
            "reset_writes": stats.resets,
            "reset_writes_after_start": self.initial.map(|s| stats.resets.saturating_sub(s.resets)),
            "last_reset_ms": self.reset_at,
            "resumed_ms": self.resumed_at,
            "nonzero_after_start": self.initial.map(|s| stats.nonzero.saturating_sub(s.nonzero)),
        })
    }
}
