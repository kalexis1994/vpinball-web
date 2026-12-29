//! SPIKE 1 I2C devices shared by all guest handles, reset on cold boot.
use crate::memory::AddressSpace;
use arm32_cpu::Memory;

pub(super) struct Bus {
    chips: [Vec<u8>; 2],
    pointers: [u16; 2],
    registers: [[u16; 16]; 3],
    selected: [usize; 3],
}
impl Bus {
    pub fn volume(&self) -> [i32; 2] {
        std::array::from_fn(|ch| i32::from(self.registers[0][ch].min(128)))
    }
    pub fn new() -> Self {
        let mut pot = [0; 16];
        pot[0] = 64;
        pot[1] = 64;
        pot[4] = 0x1ff;
        Self {
            chips: std::array::from_fn(|_| vec![0xff; 65536]),
            pointers: [0; 2],
            registers: [pot; 3],
            selected: [0; 3],
        }
    }

    pub fn transaction(&mut self, mem: &mut AddressSpace, arg: u32) -> Result<i32, i32> {
        if !mem.accessible(arg, 8) {
            return Err(-14);
        }
        let first = mem.r32(arg);
        let count = mem.r32(arg + 4);
        if count > 42 {
            return Err(-22);
        }
        if !mem.accessible(first, 12 * count) {
            return Err(-14);
        }
        for i in 0..count {
            let at = first + 12 * i;
            let slave = mem.r16(at);
            let read = mem.r16(at + 2) & 1 != 0;
            let len = u32::from(mem.r16(at + 4));
            let buf = mem.r32(at + 8);
            self.transfer(mem, slave, read, buf, len)?;
        }
        Ok(count as i32)
    }
    pub fn transfer(
        &mut self,
        mem: &mut AddressSpace,
        slave: u16,
        read: bool,
        buf: u32,
        len: u32,
    ) -> Result<i32, i32> {
        if len > 65536 {
            return Err(-22);
        }
        if !mem.accessible(buf, len) {
            return Err(-14);
        }
        match slave {
            0x50..=0x51 => {
                let i = usize::from(slave - 0x50);
                let address = &mut self.pointers[i];
                if !read && len >= 2 {
                    *address = mem.r16(buf).swap_bytes()
                }
                for offset in (if read { 0 } else { 2 })..len {
                    let byte = &mut self.chips[i][*address as usize];
                    if read {
                        mem.w8(buf + offset, *byte)
                    } else {
                        *byte = mem.r8(buf + offset)
                    }
                    *address = address.wrapping_add(1);
                }
            }
            0x28..=0x2a => {
                let i = usize::from(slave - 0x28);
                let selected = &mut self.selected[i];
                if read {
                    let value = self.registers[i][*selected].to_be_bytes();
                    for j in 0..len {
                        mem.w8(buf + j, value[(j % 2) as usize])
                    }
                } else {
                    for j in 0..len / 2 {
                        let command = mem.r16(buf + j * 2).swap_bytes();
                        *selected = usize::from(command >> 12);
                        if command & 0xc00 == 0 {
                            self.registers[i][*selected] = command & 0x3ff
                        }
                    }
                }
            }
            _ => return Err(-6),
        }
        Ok(len as i32)
    }
}
