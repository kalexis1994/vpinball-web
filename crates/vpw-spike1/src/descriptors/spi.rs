//! Linux spidev returns the CPU board input levels on each transfer.
use crate::memory::AddressSpace;
use arm32_cpu::Memory;

#[derive(Default)]
pub(crate) struct Inputs {
    closed: u64,
    changed: u64,
    sampled: u64,
    active_high: u64,
}
impl Inputs {
    pub fn set(&mut self, closed: u64, active_high: u64) {
        self.changed |= self.closed ^ closed;
        self.closed = closed;
        self.active_high = active_high;
    }
    pub fn message(&mut self, mem: &mut AddressSpace, request: u32, arg: u32) -> Result<i32, i32> {
        let size = (request >> 16) & 0x3fff;
        if !size.is_multiple_of(32) {
            return Err(-22);
        }
        if !mem.accessible(arg, size) {
            return Err(-14);
        }
        let mut total = 0u32;
        for i in 0..size / 32 {
            let record = arg + i * 32;
            let rx = mem.r32(record + 8);
            let length = mem.r32(record + 16);
            total = total
                .checked_add(length)
                .filter(|n| *n <= 65536)
                .ok_or(-90)?;
            if rx == 0 || length == 0 {
                continue;
            }
            if !mem.accessible(rx, length) {
                return Err(-14);
            }
            // A short press between samples must survive for one read.
            let mask = u64::MAX >> ((8 - length.min(8)) * 8);
            self.sampled ^= ((self.sampled ^ self.closed) | self.changed) & mask;
            self.changed &= !mask;
            let levels = (!(self.sampled ^ self.active_high)).to_le_bytes();
            for j in 0..length {
                mem.w8(rx + j, levels.get(j as usize).copied().unwrap_or(0xff));
            }
        }
        Ok(total as i32)
    }
}
