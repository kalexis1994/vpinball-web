//! The sound board, as the CPU board sees it.
//!
//! A thin thing on purpose: the board itself is [`vpw_at91`], and all this
//! does is run it alongside the game and pass the commands along. The two run
//! on different clocks — the game's 6809 at 2 MHz, the sound board's ARM at
//! 40 MHz — so the sound board is caught up in board time rather than
//! interleaved, which is what the real pair do anyway: the CPU board writes a
//! byte and gets on with the game.

use vpw_arm7::Cpu;
use vpw_at91::Sound;
use vpw_at91::board::CLOCK_HZ as ARM_HZ;
use vpw_audio::CabinetPlayback;

use crate::CPU_CLOCK_HZ as GAME_HZ;

/// The sound board and its processor.
pub struct SoundBoard {
    cpu: Cpu,
    board: Box<Sound>,
    /// Cycles of the ARM's own clock.
    cycle: u64,
    /// Samples produced, for a host that wants to know whether it is working.
    pub produced: u64,
    /// Where the output rate is between the last two of the board's samples,
    /// and the one before, for [`SoundBoard::take_audio_at`].
    phase: f64,
    previous: f32,
    playback: Option<CabinetPlayback>,
}

impl SoundBoard {
    pub fn new() -> Self {
        let mut cpu = Cpu::new();
        cpu.reset();
        Self {
            cpu,
            board: Box::new(Sound::new()),
            cycle: 0,
            produced: 0,
            phase: 0.0,
            previous: 0.0,
            playback: None,
        }
    }

    pub fn board_mut(&mut self) -> &mut Sound {
        &mut self.board
    }

    /// A sound command from the CPU board.
    pub fn send(&mut self, command: u8) {
        self.board.send(command);
    }

    /// Runs the sound board up to the game's cycle count.
    ///
    /// The ARM runs twenty times faster than the game's processor, so the
    /// target is scaled rather than shared.
    pub fn catch_up(&mut self, game_cycle: u64) {
        let target = game_cycle * u64::from(ARM_HZ) / u64::from(GAME_HZ);
        // A bound, because a host that has not called this for a while would
        // otherwise be made to emulate minutes of ARM in one go.
        let most = u64::from(ARM_HZ) / 10;
        let target = target.min(self.cycle + most);
        while self.cycle < target {
            let n = self.cpu.step(&mut *self.board);
            self.cycle += u64::from(n);
            self.cpu.irq = self.board.tick(n);
            self.cpu.fiq = self.board.fiq();
        }
    }

    /// SSTO, the one line the sound board answers the CPU board on.
    ///
    /// Bit 1 of the status byte at `$3700`. It is P4 of the AT91's parallel
    /// port — "P4 Connected to SST0 line -> bit 6 of U202" (`desound.c:817`),
    /// which the CPU board's `dmdstatus_r` shifts into place (`se.c:753`).
    pub fn sst0(&self) -> bool {
        self.board.pio.data & 0x10 != 0
    }

    /// PLIN, the byte the sound board puts on the CPU board's `$3500`.
    ///
    /// Eight parallel port lines in two runs — P16 to P20 and P23 to P25 —
    /// gathered into one byte (`arm_port_w`, `desound.c:838`). Named for a
    /// plasma display the Whitestar design never got: "ironically not used for
    /// Plasma info, but Sound Info" (`se.c:760`).
    pub fn plin(&self) -> u8 {
        let pins = self.board.pio.data;
        (((pins & 0x001f_0000) >> 16) | ((pins & 0x0380_0000) >> 18)) as u8
    }

    /// What the board has been up to: commands taken off the queue, and the
    /// four read counters — command bytes, command words, sample bytes,
    /// sample words.
    pub fn diagnostics(&self) -> (u64, [u64; 4], u32, u32) {
        (
            self.board.commands_taken,
            self.board.reads,
            self.board.aic.enabled,
            self.cpu.r[15],
        )
    }

    /// The stereo samples the board has made, at its own rate.
    pub fn take_audio(&mut self) -> Vec<(i16, i16)> {
        let out = self.board.take_audio();
        self.produced += out.len() as u64;
        out
    }

    /// Apply cabinet gain only to the player's mono stream.
    pub fn set_playback_gain(&mut self, gain: f32) {
        self.playback = Some(CabinetPlayback::with_gain(gain));
    }

    /// The same audio as one mono stream at `rate`, ready for a mixer.
    ///
    /// The board runs at whatever its firmware programmed — a shade over
    /// twenty-four kilohertz on the games seen so far — and the mixer runs at
    /// forty-eight, so this resamples. Linear interpolation is enough for
    /// close to a doubling: the error it makes is at half the output rate and
    /// there is nothing up there to alias down. It is also the only kind of
    /// resampling that survives a rate that changes underneath it, which this
    /// one can, because a firmware is free to reprogram its timer.
    pub fn take_audio_at(&mut self, rate: u32) -> Vec<f32> {
        let from = self.board.sample_rate();
        if from <= 0.0 || rate == 0 || self.board.queued() == 0 {
            return Vec::new();
        }
        let taken = self.take_audio();
        self.resample(taken, from, rate)
    }

    fn resample(&mut self, taken: Vec<(i16, i16)>, from: f64, rate: u32) -> Vec<f32> {
        if let Some(playback) = &mut self.playback {
            playback.set_rate(from);
        }
        // How far the output walks along the input for each output sample.
        let step = from / f64::from(rate);
        let mut out = Vec::with_capacity((taken.len() as f64 / step) as usize + 2);
        for (l, r) in taken {
            let mono = (f32::from(l) + f32::from(r)) / 65536.0;
            let sample = match &mut self.playback {
                Some(playback) => playback.process_mono(mono),
                None => mono,
            };
            while self.phase < 1.0 {
                let at = self.phase as f32;
                out.push(self.previous + (sample - self.previous) * at);
                self.phase += step;
            }
            self.phase -= 1.0;
            self.previous = sample;
        }
        out
    }
}

impl Default for SoundBoard {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::SoundBoard;

    #[test]
    fn at91_playback_folds_stereo_before_applying_cabinet_gain() {
        let frames = vec![(20000, -20000), (4000, -2000), (0, 0)];
        let mut raw = SoundBoard::new();
        let original = raw.resample(frames.clone(), 24000., 48000);
        assert_eq!(original[2], 0.);
        assert_eq!(original[4], 1000. / 32768.);

        let mut player = SoundBoard::new();
        player.set_playback_gain(5.);
        let output = player.resample(frames, 24000., 48000);
        assert_eq!(output, original.iter().map(|v| v * 5.).collect::<Vec<_>>());
    }

    #[test]
    fn at91_peak_limiter_and_resampler_survive_buffer_boundaries() {
        let mut frames = vec![(1024, 1024); 256];
        frames[63] = (i16::MIN, i16::MIN);
        let mut player = SoundBoard::new();
        player.set_playback_gain(5.);
        let whole = player.resample(frames.clone(), 24000., 44100);
        let mut split = SoundBoard::new();
        split.set_playback_gain(5.);
        let mut output = Vec::new();
        for chunk in frames.chunks(64) {
            output.extend(split.resample(chunk.to_vec(), 24000., 44100));
        }
        assert_eq!(output, whole);
        assert!(output.iter().any(|sample| *sample < -0.5));
        assert!(output.iter().all(|sample| sample.abs() < 0.891));
        assert!(*output.last().unwrap() < 0.04);
    }
}
