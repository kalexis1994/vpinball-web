//! SPORT1 streams one signed mono word per 16 serial clocks. Use the
//! WPC time base even during idle instructions and between host reads.
use super::Dcs;
use std::collections::VecDeque;
const DSP_HZ: u32 = 10_000_000;
const DEFAULT_PERIOD: u32 = 320;

/// Count the DAC output before mixing in mechanical sounds or resampling.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioStats {
    pub samples: u64,
    pub nonzero: u64,
    pub peak: u16,
    pub resets: u32,
    pub commands: u64,
    pub overruns: u64,
    pub replies: u64,
}

#[derive(Default)]
pub(super) struct Transmitter {
    index: usize,
    start: u16,
    stride: u16,
    length: u16,
    offset: u16,
    period: u32,
    elapsed: u32,
    samples: VecDeque<i16>,
    pub(super) stats: AudioStats,
    previous: i16,
    phase: u64,
}
impl Transmitter {
    pub fn stop(&mut self) {
        self.length = 0;
        self.period = DEFAULT_PERIOD;
        self.elapsed = 0;
    }
    fn sample(&mut self, value: i16) {
        // A headless player can run for minutes without pulling audio.
        if self.samples.len() >= 32768 {
            self.samples.pop_front();
        }
        self.samples.push_back(value);
    }
}

impl Dcs {
    pub(super) fn start_transmit(&mut self) {
        let config = self.control[15];
        if self.control[31] & 0x800 == 0 || config & 2 == 0 {
            return;
        }
        let index = usize::from(config >> 9 & 7);
        let modifier = usize::from(config >> 7 & 3) | (index & 4);
        let stride = self.cpu.modify[modifier];
        let length = self.cpu.length[index];
        if stride <= 0 || length < stride as u16 {
            return;
        }
        let tx = &mut self.transmitter;
        tx.index = index;
        tx.stride = stride as u16;
        tx.length = length;
        tx.offset = 0;
        tx.start = self.cpu.index[index].wrapping_sub(tx.stride) & 0x3fff;
        tx.period = 32 * (1 + u32::from(self.control[17]));
        tx.elapsed = 0;
    }
    fn clock_sample(&mut self) {
        let tx = &mut self.transmitter;
        if tx.length == 0 {
            tx.sample(0);
            return;
        }
        let address = (tx.start + tx.offset) & 0x3fff;
        let sample = self.data[address as usize] as i16;
        tx.sample(sample);
        tx.stats.samples += 1;
        tx.stats.nonzero += u64::from(sample != 0);
        tx.stats.peak = tx.stats.peak.max(sample.unsigned_abs());
        tx.offset += tx.stride;
        if tx.offset >= tx.length {
            tx.offset = 0;
            self.cpu.pending |= 4;
        }
        self.cpu.index[tx.index] = (tx.start + tx.offset) & 0x3fff;
    }
    pub fn advance(&mut self, host_cycles: u32) {
        let mut cycles = host_cycles * 5;
        while cycles != 0 {
            if self.cpu.mask != 0 {
                self.cpu.interrupt(self.command_ready);
            }
            let spent = if self.cpu.idle {
                cycles.min(self.transmitter.period - self.transmitter.elapsed)
            } else {
                self.step();
                1
            };
            cycles -= spent;
            self.transmitter.elapsed += spent;
            if self.transmitter.elapsed >= self.transmitter.period {
                self.transmitter.elapsed = 0;
                self.clock_sample();
            }
        }
    }
    pub fn audio_stats(&self) -> AudioStats {
        self.transmitter.stats
    }
    /// Resample without restarting the fractional phase at frame boundaries.
    pub fn take_audio_at(&mut self, rate: u32) -> Vec<f32> {
        let tx = &mut self.transmitter;
        let interval = u64::from(rate) * u64::from(tx.period);
        let mut out = Vec::with_capacity(tx.samples.len() * 2);
        for value in tx.samples.drain(..) {
            while tx.phase < interval {
                let mix = tx.phase as f32 / interval as f32;
                out.push((f32::from(tx.previous) * (1. - mix) + f32::from(value) * mix) / 32768.);
                tx.phase += u64::from(DSP_HZ);
            }
            tx.phase -= interval;
            tx.previous = value;
        }
        out
    }
}
