use super::{CARRY, OVERFLOW, PC, SIGN, User, ZERO};

impl User {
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
