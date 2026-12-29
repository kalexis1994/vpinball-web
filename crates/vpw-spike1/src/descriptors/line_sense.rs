//! Reproduce the SPIKE 1 line-sense ADC's 60 Hz cycle at 3600 samples/s.
use crate::memory::AddressSpace;
use arm32_cpu::Memory;

#[derive(Default)]
pub(super) struct LineSense {
    next_ns: u64,
    phase: u32,
}

impl LineSense {
    pub fn ready(&self, now: u64) -> bool {
        self.next_ns != 0 && now >= self.next_ns
    }
    pub fn read(
        &mut self,
        mem: &mut AddressSpace,
        address: u32,
        bytes: u32,
        now: u64,
    ) -> Result<u32, super::Wait> {
        let count = bytes.min(65536) / 2;
        if count == 0 {
            return Ok(0);
        }
        if !mem.accessible(address, count * 2) {
            return Ok((-14_i32) as u32);
        }
        let span = u64::from(count) * 1_000_000_000 / 3600;
        if self.next_ns == 0 {
            self.next_ns = now + span
        }
        if now < self.next_ns {
            return Err(super::Wait(self.next_ns));
        }
        for i in 0..count {
            let phase = (self.phase + i) % 60;
            let sample = if phase >= 52 {
                2000
            } else {
                let angle = std::f64::consts::PI * (f64::from(phase) + 0.5) / 52.0;
                999 - (849.0 * angle.sin()).round() as u16
            };
            mem.w16(address + 2 * i, sample);
        }
        self.phase = (self.phase + count) % 60;
        self.next_ns += span;
        if self.next_ns < now {
            self.next_ns = now + span
        }
        Ok(count * 2)
    }
}
