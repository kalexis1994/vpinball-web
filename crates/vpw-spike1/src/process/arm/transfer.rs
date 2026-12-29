use super::{PC, User};
use crate::memory::AddressSpace;
use arm32_cpu::Memory;

impl User {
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
