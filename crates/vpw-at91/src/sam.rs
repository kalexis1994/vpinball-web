//! Stern SAM generation 1 CPU board (PinMAME src/wpc/sam.c).
mod audio;
mod io;
mod memory;
#[cfg(test)]
mod tests;
pub use audio::AudioStats;
pub use io::{Outputs, Switches};
use memory::Memory;
use vpw_arm7::Cpu;

const CLOCK: u32 = 40_000_000;
const FIQ_HZ: u32 = 4008;

pub struct Sam {
    cpu: Cpu,
    memory: Memory,
    cycles_due: f64,
    fast_phase: u32,
    mains_phase: u32,
}

impl Sam {
    /// PinMAME SAM1_ROM32MB(twenty4_150).
    pub fn new(flash: Vec<u8>, saved: Option<&[u8]>) -> Result<Self, String> {
        if flash.len() != 0x1ca8e50 {
            return Err("invalid size for 24_150a.bin".into());
        }
        let mut memory = Memory::new(flash);
        if let Some(bytes) = saved {
            if bytes.len() != memory.nvram.len() {
                return Err("invalid SAM NVRAM size".into());
            }
            memory.nvram.copy_from_slice(bytes);
        }
        Ok(Self {
            cpu: Cpu::new(),
            memory,
            cycles_due: 0.,
            fast_phase: 0,
            mains_phase: 0,
        })
    }
    pub fn run_seconds(&mut self, seconds: f64) {
        self.run_slice(seconds, true)
    }

    fn run_slice(&mut self, seconds: f64, allow_idle: bool) {
        // A short backward branch can be an idle loop. Skip whole iterations
        // only after observing the same complete CPU state twice, with no
        // stores or peripheral reads. Stop before either interrupt clock.
        let mut checkpoint: Option<(Cpu, i64)> = None;
        let mut previous_target = None;
        self.cycles_due += seconds * f64::from(CLOCK);
        let mut cycles = self.cycles_due as i64;
        let budget = cycles;
        let mut last_audio = budget;
        while cycles > 0 {
            self.cpu.fiq = self.fast_phase >= CLOCK;
            if self.cpu.fiq {
                self.fast_phase -= CLOCK;
                self.memory.audio.advance((last_audio - cycles) as u64);
                last_audio = cycles;
            }
            let pc = self.cpu.r[15];
            let mut step = self.cpu.step(&mut self.memory);
            if allow_idle && pc.wrapping_sub(self.cpu.r[15]) <= 32 {
                let target = self.cpu.r[15];
                let remaining = cycles - i64::from(step);
                if !self.memory.side_effect
                    && previous_target == Some(target)
                    && !self.cpu.fiq
                    && !self.cpu.irq
                    && remaining > 0
                {
                    if let Some((state, prior)) = &checkpoint
                        && state == &self.cpu
                    {
                        let period = (prior - remaining) as u32;
                        let available = (CLOCK - self.fast_phase)
                            .div_ceil(FIQ_HZ)
                            .min(self.memory.peripherals.cycles_to_event())
                            .saturating_sub(step)
                            .min(remaining as u32);
                        if let Some(full_periods) = available.checked_div(period) {
                            step += full_periods * period;
                        }
                        checkpoint = None;
                    } else {
                        checkpoint = Some((self.cpu.clone(), remaining));
                    }
                } else {
                    checkpoint = None;
                }
                previous_target = Some(target);
                self.memory.side_effect = false;
            }
            self.cpu.irq = self.memory.peripherals.tick(step);
            self.fast_phase += step * FIQ_HZ;
            self.mains_phase += step * 120;
            if self.mains_phase >= CLOCK {
                self.mains_phase -= CLOCK;
                self.memory.zero_cross = !self.memory.zero_cross;
                if !self.memory.zero_cross {
                    self.memory.outputs.finish_lamp_scan();
                }
            }
            cycles -= i64::from(step);
        }
        self.cycles_due -= (budget - cycles) as f64;
        self.memory.audio.advance((last_audio - cycles) as u64);
    }
    pub fn audio_stats(&self) -> AudioStats {
        self.memory.audio.stats()
    }
    /// Left/right frames at the player's fixed 48 kHz mixer rate.
    pub fn take_stereo(&mut self) -> Vec<[f32; 2]> {
        self.memory.audio.take_stereo()
    }
    /// Side-effect-free reads for host diagnostics. Never touch I/O registers.
    pub fn ram_byte(&self, address: usize) -> Option<u8> {
        match address {
            0..=0xfffff => self.memory.peripherals.page0.get(address).copied(),
            0x0210_0000..=0x0211_ffff => self.memory.nvram.get(address - 0x0210_0000).copied(),
            _ => None,
        }
    }

    pub fn nvram(&self) -> &[u8] {
        &self.memory.nvram
    }
    pub fn outputs(&self) -> &Outputs {
        &self.memory.outputs
    }
    pub fn switches(&self) -> &Switches {
        &self.memory.switches
    }
    pub fn set_switch(&mut self, n: i32, on: bool) -> bool {
        self.memory.switches.set(n, on)
    }
    pub fn coil(&self, n: u8) -> bool {
        match n {
            1..=32 => self.outputs().coils & (1 << (n - 1)) != 0,
            33 => self.memory.ram[0x6ec1e] == 1,
            _ => false,
        }
    }
    pub fn dmd(&self) -> Vec<u8> {
        let [foreground, background] = self
            .outputs()
            .video_pages
            .map(|page| 0x80000 + usize::from(page) * 4096);
        let pixel = |index| self.memory.ram.get(index).copied().unwrap_or(0u8);
        (0..4096)
            .map(|i| {
                let front = pixel(foreground + i);
                let mask = front >> 4;
                let value = (pixel(background + i) & mask) | (front & (mask ^ 15));
                let intensity = (value & 7) + 5 * (value >> 3);
                (u16::from(intensity) * 255 / 12) as u8
            })
            .collect()
    }
}
