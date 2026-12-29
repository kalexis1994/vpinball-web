//! 128 x 32 monochrome SPI panel. Plane zero has the shortest PWM slot.
use crate::memory::AddressSpace;
use arm32_cpu::Memory;
const FRAME_NS: u64 = 15_750_000;

pub(crate) struct Display {
    pub pixels: Box<[u8; 4096]>,
    pub frames: u64,
    pub next_ns: u64,
}
impl Display {
    pub fn new() -> Self {
        Self {
            pixels: Box::new([0; 4096]),
            frames: 0,
            next_ns: 0,
        }
    }
    pub fn write(&mut self, mem: &mut AddressSpace, address: u32, now: u64) -> Result<u32, i32> {
        if !mem.accessible(address, 2048) {
            return Err(-14);
        }
        for (i, level) in self.pixels.iter_mut().enumerate() {
            *level = 0;
            for plane in 0..4 {
                let byte = mem.r8(address + 512 * plane + (i / 8) as u32);
                *level |= ((byte >> (7 - i % 8)) & 1) << plane;
            }
        }
        self.frames += 1;
        let scheduled = self.next_ns != 0 && self.next_ns + FRAME_NS > now;
        self.next_ns = if scheduled { self.next_ns } else { now } + FRAME_NS;
        Ok(2048)
    }
}
