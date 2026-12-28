//! Stern SAM stereo interface. See PinMAME sam.c: samxilinx_w, sam_port_w
//! and sam_sh_update. The ARM firmware produces the PCM, not a second CPU.
use std::collections::VecDeque;
const RATE: u32 = 24_000;
// SAM1 feeds six frames on every fast interrupt. PinMAME regulates the
// emulator clock to limit FIFO drift. Keep the game's clock deterministic
// and interpolate the excess 48 frames per second in the DAC instead.
const BURST: usize = 6;
const SOURCE_RATE: u32 = super::FIQ_HZ * BURST as u32;
const FIFO_CAPACITY: usize = RATE as usize / 10;
const OUTPUT_CAPACITY: usize = RATE as usize * 2;

#[derive(Default, Clone, Copy, Debug)]
pub struct AudioStats {
    pub written: u64,
    pub played: u64,
    pub nonzero: [u64; 2],
    pub peak: [u16; 2],
    pub distinct: u64,
    pub dropped: u64,
    pub volume: [u8; 2],
    pub control_words: u64,
}

#[derive(Default)]
pub(super) struct Audio {
    right: i16,
    frames: VecDeque<[i16; 2]>,
    stats: AudioStats,
    last: [i16; 2],
    serial: u16,
    bits: u8,
    mute: u8,
    disabled: u8,
    phase: u64,
    source_phase: u32,
    filter: vpw_audio::interpolator::Interpolator<2>,
    output: VecDeque<[f32; 2]>,
}
impl Audio {
    pub fn stats(&self) -> AudioStats {
        self.stats
    }
    // Low halfword latches right, high halfword commits the pair.
    pub fn write(&mut self, left: bool, word: u16) {
        if !left {
            self.right = word as i16;
            return;
        }
        if self.frames.len() >= FIFO_CAPACITY {
            self.frames.pop_front();
            self.stats.dropped += 1;
        }
        self.frames.push_back([word as i16, self.right]);
        self.stats.written += 1;
    }
    // PinMAME sends the PIO output level after every set/clear write.
    // A leading framing bit precedes the 16-bit PCM1755 register word.
    pub fn pins(&mut self, pins: u32) {
        if pins & 16 != 0 && self.bits < 17 {
            self.serial = (self.serial << 1) | ((pins >> 5) & 1) as u16;
            self.bits += 1;
        }
        if pins & 8 == 0 {
            return;
        }
        if self.bits >= 16 {
            let value = self.serial as u8;
            match self.serial >> 8 {
                0x10 => self.stats.volume[0] = value,
                0x11 => self.stats.volume[1] = value,
                0x12 => self.mute = value,
                0x13 => self.disabled = value,
                _ => {}
            }
            self.stats.control_words += 1;
        }
        self.bits = 0;
        self.serial = 0;
    }
    fn gain(&self, channel: usize) -> f32 {
        let value = self.stats.volume[channel];
        if (self.mute | self.disabled) & (1 << channel) != 0 || value <= 128 {
            return 0.;
        }
        f32::from(u16::from(value & 127) * 100 / 127) / 100.
    }

    pub fn advance(&mut self, cycles: u64) {
        self.phase += cycles * u64::from(RATE);
        let clock = u64::from(super::CLOCK);
        let gain = [self.gain(0), self.gain(1)];
        while self.phase >= clock {
            self.phase -= clock;
            if self.source_phase >= RATE {
                if self.frames.len() > BURST {
                    self.frames.pop_front();
                }
                self.source_phase -= RATE;
            }
            if let Some(frame) = self.frames.pop_front() {
                self.last = frame;
            }
            let next = self.frames.front().unwrap_or(&self.last);
            let fraction = self.source_phase as f32 / RATE as f32;
            self.source_phase += SOURCE_RATE - RATE;
            let current = std::array::from_fn(|channel| {
                let first = f32::from(self.last[channel]);
                let scaled =
                    (first + (f32::from(next[channel]) - first) * fraction) * gain[channel];
                let magnitude = scaled.abs() as u16;
                self.stats.nonzero[channel] += u64::from(magnitude != 0);
                self.stats.peak[channel] = self.stats.peak[channel].max(magnitude);
                scaled / 32768.
            });
            self.stats.played += 1;
            self.stats.distinct += u64::from(current[0] != current[1]);
            // Exactly two output frames per stereo word pair at 48 kHz.
            if self.output.len() >= OUTPUT_CAPACITY {
                self.output.drain(..2);
            }
            self.filter.push(current);
            for fraction in [0., 0.5] {
                self.output
                    .push_back(self.filter.at(fraction).map(|v| v.clamp(-1., 1.)));
            }
        }
    }
    pub fn take_stereo(&mut self) -> Vec<[f32; 2]> {
        self.output.drain(..).collect()
    }
}
