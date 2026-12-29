//! ARMv5TE signed halfword products. arm32_cpu treats these encodings as
//! status-register operations, so the single-step path also dispatches here.
use super::{PC, User};

pub(crate) fn is_signed_multiply(op: u32) -> bool {
    op & 0x0f90_0090 == 0x0100_0080
}

fn halfword(value: u32, top: bool) -> i32 {
    let half = if top { value >> 16 } else { value };
    i32::from(half as i16)
}

impl User {
    pub(super) fn signed_multiply(&mut self, op: u32) -> bool {
        let dest = ((op >> 16) & 15) as usize;
        let acc = ((op >> 12) & 15) as usize;
        let rs = ((op >> 8) & 15) as usize;
        let rm = (op & 15) as usize;
        if [dest, acc, rs, rm].contains(&PC) {
            return false;
        }
        let kind = (op >> 21) & 3;
        let x = op & 32 != 0;
        let y = op & 64 != 0;
        let rhs = halfword(self.regs[rs], y);
        let product = if kind == 1 {
            // SMLAWy / SMULWy keep bits 47:16 of the 32 by 16 product.
            ((i64::from(self.regs[rm] as i32) * i64::from(rhs)) >> 16) as i32
        } else {
            halfword(self.regs[rm], x) * rhs
        };
        match kind {
            2 => {
                if dest == acc {
                    return false;
                }
                let pair = (u64::from(self.regs[dest]) << 32) | u64::from(self.regs[acc]);
                let sum = pair.wrapping_add_signed(i64::from(product));
                self.regs[acc] = sum as u32;
                self.regs[dest] = (sum >> 32) as u32;
            }
            0 | 1 if kind == 0 || !x => {
                let (result, overflow) = product.overflowing_add(self.regs[acc] as i32);
                self.regs[dest] = result as u32;
                // Q is sticky. These instructions leave NZCV unchanged.
                if overflow {
                    self.cpsr |= 1 << 27;
                }
            }
            _ if acc == 0 => self.regs[dest] = product as u32,
            _ => return false,
        }
        true
    }
}
