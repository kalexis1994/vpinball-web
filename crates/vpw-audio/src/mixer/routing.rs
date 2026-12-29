//! Stereo device mappings from Visual Pinball's MixNode.cpp.

#[derive(Clone, Copy)]
pub enum Output {
    /// Linear low-level mixer input with equal-power panning.
    Direct,
    /// Positional mono signal after the playfield downmix.
    Playfield,
    /// Preserve the stereo image and attenuate only the opposite side.
    Backglass,
}

pub(super) struct VoiceLevels {
    pub output: Output,
    balance: [f32; 2],
    gain: f32,
}

impl VoiceLevels {
    pub fn new(output: Output, pan: f32, gain: f32) -> Self {
        let pan = pan.clamp(-1., 1.);
        let balance = match output {
            Output::Direct => super::pan_gains(pan, 1.).into(),
            Output::Playfield => [0.5 * (1. - pan), 0.5 * (1. + pan)],
            Output::Backglass => [1. - pan.max(0.), 1. + pan.min(0.)],
        };
        Self {
            output,
            balance,
            gain,
        }
    }

    pub fn gains(&self, machine: f32, table: f32) -> [f32; 2] {
        // SoundPlayer::ApplyVolume saturates after applying the output fader.
        // Both factors are already square roots. Keep the player's optional
        // boost above unity outside VP's normal control range.
        let fader = match self.output {
            Output::Direct => return self.balance.map(|v| v * self.gain * table),
            Output::Playfield => table,
            Output::Backglass => machine,
        };
        let level = (self.gain * fader).min(fader.max(1.));
        self.balance.map(|v| v * level)
    }
}
