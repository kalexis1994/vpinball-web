//! ADSP-2105 computational units. All three consume the old operands
//! before a parallel load commits its destination.
use super::registers::Cpu;
const ZERO: u16 = 1;
const NEGATIVE: u16 = 2;
const OVERFLOW: u16 = 4;
const CARRY: u16 = 8;
const SIGN: u16 = 16;
const QUOTIENT: u16 = 32;
const MAC_OVERFLOW: u16 = 64;
const SHIFT_SIGN: u16 = 128;
impl Cpu {
    fn x(&self, op: usize, unit: usize) -> u16 {
        let select = (op >> 8) & 7;
        self.core.data[match select {
            0 | 1 if unit == 8 => 8,
            0 | 1 => unit + select,
            _ => 8 + select,
        }]
    }
    fn y(&self, op: usize, mac: bool) -> u16 {
        match (op >> 11) & 3 {
            i @ 0..=1 => self.core.data[4 + 2 * usize::from(mac) + i],
            2 if mac => self.core.mac_feedback,
            2 => self.core.alu_feedback,
            _ => 0,
        }
    }
    pub fn divide(&mut self, op: usize, initial: bool) {
        let x = self.x(op, 0);
        let previous = self.core.alu_feedback;
        let partial = if initial {
            self.y(op, false)
        } else if self.flags & QUOTIENT != 0 {
            previous.wrapping_add(x)
        } else {
            previous.wrapping_sub(x)
        };
        let sign = (partial ^ x) >> 15;
        self.flags = (self.flags & !QUOTIENT) | (sign << 5);
        self.core.alu_feedback = (partial << 1) | (self.core.data[4] >> 15);
        self.core.data[4] = (self.core.data[4] << 1) | (sign ^ u16::from(!initial));
    }
    pub fn compute(&mut self, op: usize, feedback: bool) {
        if op & (1 << 17) == 0 {
            self.multiply(op, feedback)
        } else {
            self.alu(op, feedback)
        }
    }
    fn alu(&mut self, op: usize, feedback: bool) {
        let x = i32::from(self.x(op, 0));
        let mut y = i32::from(self.y(op, false));
        let carry = i32::from(self.flags & CARRY != 0);
        let function = (op >> 13) & 15;
        let result = match function {
            0 => y,
            1 => y + 1,
            2 => {
                y += carry;
                x + y
            }
            3 => x + y,
            4 => y ^ 65535,
            5 => -y,
            6 => x - y + carry - 1,
            7 => x - y,
            8 => y - 1,
            9 => y - x,
            10 => y - x + carry - 1,
            11 => x ^ 65535,
            12 => x & y,
            13 => x | y,
            14 => x ^ y,
            _ => (x as i16 as i32).abs(),
        };
        let mut value = result as u16;
        self.flags &= if self.mode & 4 != 0 { 0xf4 } else { 0xf0 };
        if value == 0 {
            self.flags |= ZERO;
        }
        if value & 0x8000 != 0 {
            self.flags |= NEGATIVE;
        }
        let (overflow, carry_out) = match function {
            1 => (y == 32767, y == 65535),
            5 | 8 => (y == 32768, y == 0),
            2 | 3 | 6 | 7 | 9 | 10 => (
                ((x ^ y ^ result ^ (result >> 1)) & 0x8000) != 0,
                (result & 0x10000 != 0) ^ (function > 3),
            ),
            15 => {
                self.flags = (self.flags & !SIGN) | (((x as u16) >> 15) * SIGN);
                (x == 32768, false)
            }
            _ => (false, false),
        };
        if overflow {
            self.flags |= OVERFLOW
        }
        if carry_out {
            self.flags |= CARRY
        }
        if feedback {
            self.core.alu_feedback = value
        } else {
            if self.mode & 8 != 0 && self.flags & OVERFLOW != 0 {
                value = if carry_out { 0x8000 } else { 0x7fff };
            }
            self.core.data[10] = value;
        }
    }
    fn multiply(&mut self, op: usize, feedback: bool) {
        let function = (op >> 13) & 15;
        if function == 0 {
            return;
        }
        let extend = |v: u16, bit| {
            if function >= 4 && function & bit != 0 {
                v as i32
            } else {
                v as i16 as i32
            }
        };
        let x = extend(self.x(op, 2), 2);
        let y = extend(self.y(op, true), 1);
        let product = i64::from(x.wrapping_mul(y) << u32::from(self.mode & 16 == 0));
        let mut result = match function {
            2 | 8..=11 => self.core.accumulator() + product,
            3 | 12..=15 => self.core.accumulator() - product,
            _ => product,
        };
        if function < 4 {
            result += 0x8000;
            if product & 65535 == 0x8000 {
                result &= !0x10000
            }
        }
        if feedback {
            self.core.mac_feedback = (result >> 16) as u16
        } else {
            self.flags &= !MAC_OVERFLOW;
            if !matches!((result >> 31) & 511, 0 | 511) {
                self.flags |= MAC_OVERFLOW
            }
            self.core.set_accumulator(result);
        }
    }
    pub fn shift(&mut self, op: usize, immediate: bool) {
        let function = op >> 11 & 15;
        let x = self.x(op, 8);
        let count = if immediate {
            op as i8
        } else {
            self.core.data[9] as i8
        } as i32;
        if function >= 12 {
            let negative = x & 0x8000 != 0;
            let leading = if negative {
                x.leading_ones()
            } else {
                x.leading_zeros()
            };
            let exponent = 1 - leading as i16;
            match function {
                12 | 13 => {
                    let overflow = function == 13 && self.flags & OVERFLOW != 0;
                    self.flags =
                        (self.flags & !SHIFT_SIGN) | (u16::from(negative ^ overflow) * SHIFT_SIGN);
                    self.core.data[9] = if overflow { 1 } else { exponent as u16 };
                }
                14 if self.core.data[9] == (-15i16) as u16 => {
                    let extra = if self.flags & SHIFT_SIGN != 0 {
                        x.leading_ones()
                    } else {
                        x.leading_zeros()
                    };
                    self.core.data[9] = (-15 - extra as i16) as u16;
                }
                15 => self.core.block_exponent = self.core.block_exponent.max(exponent),
                _ => {}
            }
            return;
        }
        let mut word = if function & 2 == 0 {
            (x as u32) << 16
        } else if function & 4 != 0 {
            x as i16 as u32
        } else {
            x as u32
        };
        let amount = count.unsigned_abs();
        let value = match function {
            8 | 9 if count > 0 => {
                word = (word >> 1) | (u32::from(self.flags & CARRY != 0) << 31);
                (word as i32 >> (amount - 1).min(31)) as u32
            }
            8..=11 if count > 0 => word.checked_shr(amount).unwrap_or(0),
            4..=7 if count < 0 => (word as i32 >> amount.min(31)) as u32,
            _ if (function >= 8) ^ (count >= 0) => word.checked_shl(amount).unwrap_or(0),
            _ => word.checked_shr(amount).unwrap_or(0),
        };
        if function & 1 == 0 {
            self.core.data[14] = value as u16;
            self.core.data[15] = (value >> 16) as u16;
        } else {
            self.core.data[14] |= value as u16;
            self.core.data[15] |= (value >> 16) as u16;
        }
    }
}
