//! SPIKE DAC timing and stereo PCM queue, independent of the host audio device.
use super::Wait;
use crate::memory::AddressSpace;
use arm32_cpu::Memory;
use std::collections::VecDeque;

const RATES: [u32; 7] = [8000, 11025, 22050, 24000, 32000, 44100, 48000];
pub(crate) struct Audio {
    code: usize,
    until_ns: u64,
    queue: VecDeque<[i16; 2]>,
}
impl Audio {
    pub fn new() -> Self {
        Self {
            code: 5,
            until_ns: 0,
            queue: VecDeque::new(),
        }
    }
    pub fn rate(&self) -> u32 {
        RATES[self.code]
    }
    pub fn drain(&mut self) -> impl Iterator<Item = [i16; 2]> {
        self.queue.drain(..)
    }
    pub fn configure(&mut self, request: u32, arg: u32, mem: &mut AddressSpace) -> Option<i32> {
        if !mem.accessible(arg, 4) {
            return Some(-14);
        }
        match request {
            0x3e00 => {
                let code = mem.r32(arg) as usize;
                if code >= RATES.len() {
                    return Some(-22);
                }
                self.code = code;
            }
            0x3e01 => mem.w32(arg, self.code as u32),
            _ => return None,
        }
        Some(0)
    }

    pub fn write(
        &mut self,
        mem: &mut AddressSpace,
        address: u32,
        size: u32,
        now: u64,
        volume: [i32; 2],
    ) -> Result<u32, Wait> {
        let rate = u64::from(self.rate());
        let buffer_ns = 735 * 1_000_000_000 / rate;
        if self.until_ns > now + buffer_ns {
            return Err(Wait(self.until_ns - buffer_ns));
        }
        let bytes = size.min(65536);
        if !mem.accessible(address, bytes) {
            return Ok((-14_i32) as u32);
        }
        for i in 0..bytes / 4 {
            let frame = std::array::from_fn(|ch| {
                let sample = mem.r16(address + 4 * i + 2 * ch as u32) as i16;
                (i32::from(sample) * volume[ch] / 128) as i16
            });
            self.queue.push_back(frame);
        }
        let excess = self.queue.len().saturating_sub(rate as usize);
        self.queue.drain(..excess);
        self.until_ns = self.until_ns.max(now) + u64::from(bytes / 4) * 1_000_000_000 / rate;
        Ok(bytes)
    }
}
