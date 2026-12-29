//! One emulated cycle per interpreted instruction plus explicit idle cycles.
use crate::memory::AddressSpace;
use arm32_cpu::Memory;
const SECOND: u64 = 1_000_000_000;
const BOOT_NS: u64 = 10 * SECOND;

pub(crate) struct Clock {
    pub cycles: u64,
    wall_base_ns: u64,
}
impl Clock {
    pub fn new() -> Self {
        // A fixed RTC epoch keeps replays independent of the host clock.
        Self {
            cycles: 0,
            wall_base_ns: 1_577_836_800 * SECOND,
        }
    }
    pub fn now(&self) -> u64 {
        self.cycles / 2 * 5 + self.cycles % 2 * 2
    }
    pub fn until(&self, deadline: u64) -> u64 {
        let delta = deadline.saturating_sub(self.now());
        delta / 5 * 2 + (delta % 5 * 2).div_ceil(5)
    }
    fn base(&self, id: u32) -> u64 {
        if id == 0 { self.wall_base_ns } else { BOOT_NS }
    }
    pub fn deadline(
        &self,
        mem: &mut AddressSpace,
        addr: u32,
        absolute: Option<u32>,
    ) -> Result<u64, i32> {
        if !mem.accessible(addr, 8) {
            return Err(-14);
        }
        let seconds = mem.r32(addr);
        let ns = mem.r32(addr + 4);
        if seconds > i32::MAX as u32 || ns >= SECOND as u32 {
            return Err(-22);
        }
        let time = u64::from(seconds) * SECOND + u64::from(ns);
        Ok(match absolute {
            Some(clock) => time.saturating_sub(self.base(clock)),
            None => self.now().saturating_add(time),
        })
    }
    pub fn call(
        &mut self,
        nr: u32,
        [a, b, ..]: [u32; 6],
        mem: &mut AddressSpace,
    ) -> Result<u32, i32> {
        let wall = self.wall_base_ns + self.now();
        let uptime = BOOT_NS + self.now();
        let pair =
            |seconds: u64, fraction: u64| (seconds as u32 as u64 | fraction << 32).to_le_bytes();
        match nr {
            13 => {
                let seconds = (wall / SECOND) as u32;
                if a != 0 {
                    mem.copy_out(a, &seconds.to_le_bytes())?;
                }
                return Ok(seconds);
            }
            43 => {
                let ticks = (uptime / 10_000_000) as u32;
                if a != 0 {
                    mem.copy_out(a, &u128::from(ticks).to_le_bytes())?;
                }
                return Ok(ticks);
            }
            78 if a != 0 => {
                mem.copy_out(a, &pair(wall / SECOND, wall % SECOND / 1000))?;
            }
            79 if a != 0 => {
                if !mem.accessible(a, 8) {
                    return Err(-14);
                }
                let micros = mem.r32(a + 4);
                let next = u64::from(mem.r32(a)) * SECOND + u64::from(micros) * 1000;
                if micros >= 1_000_000 || next < uptime {
                    return Err(-22);
                }
                self.wall_base_ns = next - self.now();
            }
            116 => {
                let mut info = [0; 64];
                for (offset, value) in [
                    (0, (uptime / SECOND) as u32),
                    (16, 256 << 20),
                    (20, 128 << 20),
                    (52, 1),
                ] {
                    info[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
                }
                mem.copy_out(a, &info)?;
            }
            263 => {
                let time = self.base(a) + self.now();
                mem.copy_out(b, &pair(time / SECOND, time % SECOND))?;
            }
            264 if b != 0 => {
                mem.copy_out(b, &pair(0, 1))?;
            }
            _ => (),
        }
        Ok(0)
    }
}
