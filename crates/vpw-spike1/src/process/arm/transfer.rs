use super::{PC, User};
use crate::memory::AddressSpace;
use arm32_cpu::Memory;

impl User {
    /// ARM addressing mode 3. Leave uncommon doubleword encodings to the reference CPU.
    #[inline]
    pub(super) fn extra_transfer(&mut self, op: u32, memory: &mut AddressSpace) -> bool {
        let base = ((op >> 16) & 15) as usize;
        let dest = ((op >> 12) & 15) as usize;
        let pre = op & (1 << 24) != 0;
        let load = op & (1 << 20) != 0;
        let update = op & (1 << 21) != 0;
        let writeback = !pre || update;
        if dest == PC || (writeback && base == PC) {
            return false;
        }
        let immediate = op & (1 << 22) != 0;
        let offset = if immediate {
            ((op >> 4) & 0xf0) | (op & 15)
        } else {
            if op & 0xf00 != 0 || op & 15 == 15 {
                return false;
            }
            self.regs[(op & 15) as usize]
        };
        let start = self.operand(base);
        let end = if op & (1 << 23) != 0 {
            start.wrapping_add(offset)
        } else {
            start.wrapping_sub(offset)
        };
        let address = if pre { end } else { start };
        match (load, (op >> 5) & 3) {
            (true, 1) => self.regs[dest] = u32::from(memory.r16(address & !1)),
            (true, 2) => self.regs[dest] = memory.r8(address) as i8 as u32,
            (true, 3) => self.regs[dest] = memory.r16(address & !1) as i16 as u32,
            (false, 1) => memory.w16(address & !1, self.regs[dest] as u16),
            (false, kind @ (2 | 3)) => {
                if !immediate
                    || dest & 1 != 0
                    || dest >= 14
                    || address & 7 != 0
                    || (!pre && update)
                    || (writeback && (base == dest || base == dest + 1))
                {
                    return false;
                }
                if kind == 2 {
                    self.regs[dest] = memory.load_word(address);
                    self.regs[dest + 1] = memory.load_word(address + 4);
                } else {
                    memory.store_word(address, self.regs[dest]);
                    memory.store_word(address + 4, self.regs[dest + 1]);
                }
            }
            _ => return false,
        }
        if writeback && (!load || base != dest) {
            self.regs[base] = end;
        }
        true
    }

    #[inline]
    pub(super) fn transfer(&mut self, op: u32, memory: &mut AddressSpace) -> bool {
        let base = ((op >> 16) & 15) as usize;
        let dest = ((op >> 12) & 15) as usize;
        let pre = op & (1 << 24) != 0;
        let load = op & (1 << 20) != 0;
        let writeback = !pre || op & (1 << 21) != 0;
        if dest == PC || (writeback && base == PC) {
            return false;
        }
        let offset = if op & (1 << 25) == 0 {
            op & 4095
        } else {
            if op & 0x70 != 0 || op & 15 == 15 {
                return false;
            }
            self.regs[(op & 15) as usize] << ((op >> 7) & 31)
        };
        let start = self.operand(base);
        let end = if op & (1 << 23) != 0 {
            start.wrapping_add(offset)
        } else {
            start.wrapping_sub(offset)
        };
        let addr = if pre { end } else { start };
        match (load, op & (1 << 22) != 0) {
            (true, false) => self.regs[dest] = memory.load_word(addr),
            (true, true) => self.regs[dest] = u32::from(memory.r8(addr)),
            (false, false) => memory.store_word(addr, self.regs[dest]),
            (false, true) => memory.w8(addr, self.regs[dest] as u8),
        }
        if writeback && (!load || dest != base) {
            self.regs[base] = end;
        }
        true
    }

    pub(super) fn multiple(&mut self, op: u32, memory: &mut AddressSpace) -> bool {
        let mut list = op & 0xffff;
        let base = ((op >> 16) & 15) as usize;
        let load = op & (1 << 20) != 0;
        if list == 0
            || base == PC
            || list & (1 << base) != 0
            || op & (1 << 22) != 0
            || (!load && list & 0x8000 != 0)
        {
            return false;
        }
        let up = op & (1 << 23) != 0;
        let pre = op & (1 << 24) != 0;
        let bytes = list.count_ones() * 4;
        let start = self.regs[base];
        let end = if up {
            start.wrapping_add(bytes)
        } else {
            start.wrapping_sub(bytes)
        };
        let mut addr = (if up { start } else { end }).wrapping_add(u32::from(up == pre) * 4);
        if op & (1 << 21) != 0 {
            self.regs[base] = end;
        }
        while list != 0 {
            let index = list.trailing_zeros() as usize;
            if load {
                let value = memory.load_word(addr);
                if index == PC {
                    self.cpsr |= (value & 1) << 5;
                    self.regs[PC] = (value & !1).wrapping_sub(4);
                } else {
                    self.regs[index] = value;
                }
            } else {
                memory.store_word(addr, self.regs[index]);
            }
            addr = addr.wrapping_add(4);
            list &= list - 1;
        }
        true
    }
}
