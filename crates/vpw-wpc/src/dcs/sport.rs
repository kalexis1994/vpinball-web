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
    quadrant: u16,
    // In quarter-sample units so odd buffer lengths retain their full period.
    progress: u32,
    fifo: VecDeque<i16>,
    last_sample: i16,
    period: u32,
    elapsed: u32,
    samples: VecDeque<i16>,
    pub(super) stats: AudioStats,
    filter: vpw_audio::interpolator::Interpolator<1>,
    phase: u64,
}
impl Transmitter {
    pub fn stop(&mut self) {
        self.length = 0;
        self.progress = 0;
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
        tx.quadrant = 0;
        tx.progress = 0;
        tx.start = self.cpu.index[index].wrapping_sub(tx.stride) & 0x3fff;
        tx.period = 32 * (1 + u32::from(self.control[17]));
        tx.elapsed = 0;
        // PinMAME adsp_txCallback primes one quadrant and arms a timer
        // with zero initial delay, making a second quadrant available.
        self.transfer_quadrant(true);
        self.transfer_quadrant(false);
    }
    fn transfer_quadrant(&mut self, startup: bool) {
        let tx = &mut self.transmitter;
        if tx.quadrant == 4 {
            tx.quadrant = 0;
            self.cpu.pending |= 4;
        }
        let count = tx.length / tx.stride;
        let first = count * tx.quadrant / 4;
        tx.quadrant += 1;
        let end = count * tx.quadrant / 4;
        let next = (end * tx.stride) % tx.length;
        self.cpu.index[tx.index] = (tx.start + next) & 0x3fff;
        // dcs_txData replaces up to 20 ms in the initial transfer. It
        // consumes those words so playback is not delayed by extra frames.
        let silence = if startup {
            DSP_HZ / tx.period / 50 + 1
        } else {
            0
        };
        for index in first..end {
            let address = (tx.start + index * tx.stride) & 0x3fff;
            let sample = if u32::from(index) < silence {
                0
            } else {
                self.data[address as usize] as i16
            };
            if tx.fifo.len() == 8192 {
                tx.fifo.pop_front();
            }
            tx.fifo.push_back(sample);
        }
    }
    fn clock_sample(&mut self) {
        let tx = &mut self.transmitter;
        // dcs_dacUpdate drains queued words across DSP resets and holds
        // the DAC level until the next transfer. A cold reset clears it.
        let sample = tx.fifo.pop_front().unwrap_or(tx.last_sample);
        tx.last_sample = sample;
        tx.sample(sample);
        if tx.length == 0 {
            return;
        }
        tx.stats.samples += 1;
        tx.stats.nonzero += u64::from(sample != 0);
        tx.stats.peak = tx.stats.peak.max(sample.unsigned_abs());
        tx.progress += 4;
        let count = u32::from(tx.length / tx.stride);
        while self.transmitter.progress >= count {
            self.transmitter.progress -= count;
            self.transfer_quadrant(false);
        }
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
    /// The raw board and its DAC counters remain at firmware levels. Only
    /// the player opts into cabinet amplification after interpolation.
    pub(crate) fn set_playback_gain(&mut self, gain: f32) {
        let mut playback = vpw_audio::CabinetPlayback::default();
        playback.set_gain(gain);
        self.playback = Some(playback);
    }

    /// Resample without restarting the fractional phase at frame boundaries.
    pub fn take_audio_at(&mut self, rate: u32) -> Vec<f32> {
        if rate == 0 {
            return Vec::new();
        }
        if let Some(playback) = &mut self.playback {
            playback.set_rate(f64::from(rate));
        }
        let tx = &mut self.transmitter;
        let interval = u64::from(rate) * u64::from(tx.period);
        let mut out = Vec::with_capacity(tx.samples.len() * 2);
        for value in tx.samples.drain(..) {
            tx.filter.push([f32::from(value) / 32768.]);
            while tx.phase < interval {
                let mix = tx.phase as f32 / interval as f32;
                let sample = tx.filter.at(mix)[0];
                out.push(match &mut self.playback {
                    Some(playback) => playback.process_mono(sample),
                    None => sample.clamp(-1., 1.),
                });
                tx.phase += u64::from(DSP_HZ);
            }
            tx.phase -= interval;
        }
        out
    }
}
