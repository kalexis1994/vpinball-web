use super::{CARRY, OVERFLOW, PC, SIGN, User, ZERO};

impl User {
    /// Register-controlled shifts use the low byte, including counts >= 32.
    /// Leave flag updates and the pipelined PC to the reference decoder.
    #[inline]
    pub(super) fn register_shift(&mut self, op: u32) -> bool {
        let dest = ((op >> 12) & 15) as usize;
        let source = (op & 15) as usize;
        let count = ((op >> 8) & 15) as usize;
        let left = ((op >> 16) & 15) as usize;
        if op & (1 << 20) != 0 || dest == PC || source == PC || count == PC || left == PC {
            return false;
        }
        let value = self.regs[source];
        let shift = self.regs[count] & 255;
        let shifted = match (op >> 5) & 3 {
            0 => value.checked_shl(shift).unwrap_or(0),
            1 => value.checked_shr(shift).unwrap_or(0),
            2 => ((value as i32) >> shift.min(31)) as u32,
            _ => value.rotate_right(shift),
        };
        self.regs[dest] = match (op >> 21) & 15 {
            12 => self.regs[left] | shifted,
            13 if left == 0 => shifted,
            _ => return false,
        };
        true
    }

    // DSP code uses both 32-bit multiply-accumulate and 64-bit products.
    #[inline]
    pub(super) fn multiply(&mut self, op: u32) -> bool {
        let hi = ((op >> 16) & 15) as usize;
        let lo = ((op >> 12) & 15) as usize;
        let rs = ((op >> 8) & 15) as usize;
        let rm = (op & 15) as usize;
        if hi == PC || lo == PC || rs == PC || rm == PC {
            return false;
        }
        let a = self.regs[rs];
        let b = self.regs[rm];
        let accumulate = op & (1 << 21) != 0;
        let (upper, zero) = if op & (1 << 23) != 0 {
            let mut product = if op & (1 << 22) != 0 {
                (i64::from(a as i32) * i64::from(b as i32)) as u64
            } else {
                u64::from(a) * u64::from(b)
            };
            if accumulate {
                let addend = (u64::from(self.regs[hi]) << 32) | u64::from(self.regs[lo]);
                product = product.wrapping_add(addend);
            }
            self.regs[hi] = (product >> 32) as u32;
            self.regs[lo] = product as u32;
            ((product >> 32) as u32, product == 0)
        } else {
            let mut product = a.wrapping_mul(b);
            if accumulate {
                product = product.wrapping_add(self.regs[lo]);
            }
            self.regs[hi] = product;
            (product, product == 0)
        };
        if op & (1 << 20) != 0 {
            self.cpsr = (self.cpsr & !(SIGN | ZERO)) | (upper & SIGN) | (u32::from(zero) << 30);
        }
        true
    }

    #[inline]
    pub(super) fn arithmetic(&mut self, op: u32) -> bool {
        let operation = (op >> 21) & 15;
        let flags = op & (1 << 20) != 0;
        let dest = ((op >> 12) & 15) as usize;
        // Exclude status-register instructions and writes to PC.
        if dest == PC || (!flags && (8..12).contains(&operation)) {
            return false;
        }
        let left = self.operand(((op >> 16) & 15) as usize);
        let (right, carry) = if op & (1 << 25) != 0 {
            let shift = ((op >> 8) & 15) * 2;
            let value = (op & 255).rotate_right(shift);
            (
                value,
                if shift == 0 {
                    self.cpsr & CARRY
                } else {
                    (value >> 2) & CARRY
                },
            )
        } else {
            let value = self.operand((op & 15) as usize);
            let shift = (op >> 7) & 31;
            let kind = (op >> 5) & 3;
            if shift == 0 {
                if kind != 0 {
                    return false;
                }
                (value, self.cpsr & CARRY)
            } else if kind == 0 {
                (value << shift, (value.rotate_left(shift) & 1) << 29)
            } else {
                let shifted = match kind {
                    1 => value >> shift,
                    2 => ((value as i32) >> shift) as u32,
                    _ => value.rotate_right(shift),
                };
                (shifted, ((value >> (shift - 1)) & 1) << 29)
            }
        };
        let mut cv = carry | (self.cpsr & OVERFLOW);
        let value = match operation {
            0 | 8 => left & right,
            1 | 9 => left ^ right,
            2 | 3 | 10 => {
                let (a, b) = if operation == 3 {
                    (right, left)
                } else {
                    (left, right)
                };
                let result = a.wrapping_sub(b);
                if flags {
                    cv = u32::from(a >= b) << 29 | (((a ^ b) & (result ^ a) & SIGN) >> 3);
                }
                result
            }
            4 | 11 => {
                let result = left.wrapping_add(right);
                if flags {
                    cv = u32::from(result < left) << 29
                        | ((!(left ^ right) & (result ^ left) & SIGN) >> 3);
                }
                result
            }
            5 if !flags => left.wrapping_add(right).wrapping_add((self.cpsr >> 29) & 1),
            6 if !flags => left
                .wrapping_sub(right)
                .wrapping_sub((!self.cpsr >> 29) & 1),
            12 => left | right,
            13 => right,
            14 => left & !right,
            15 => !right,
            _ => return false,
        };
        if flags {
            self.cpsr =
                (self.cpsr & 0x0fff_ffff) | cv | (value & SIGN) | if value == 0 { ZERO } else { 0 };
        }
        if !(8..12).contains(&operation) {
            self.regs[dest] = value;
        }
        true
    }
}
