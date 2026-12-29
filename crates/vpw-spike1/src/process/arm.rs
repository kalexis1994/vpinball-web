//! Run straight through common ARM user instructions, following PinMAME's
//! user-bank specialization. Exceptions, Thumb and uncommon encodings are
//! executed by arm32_cpu with the architectural PC still on that instruction.
mod arithmetic;
mod signed_multiply;
pub(super) use signed_multiply::is_signed_multiply;
#[cfg(test)]
mod tests;
mod transfer;

use crate::memory::AddressSpace;
use arm32_cpu::{Cpu, Mode, reg};

pub(super) struct Burst {
    pub executed: u32,
    pub last_pc: u32,
}

const PC: usize = 15;
const LR: usize = 14;
const CARRY: u32 = 1 << 29;
const OVERFLOW: u32 = 1 << 28;
const SIGN: u32 = 1 << 31;
const ZERO: u32 = 1 << 30;

struct User {
    regs: [u32; 16],
    cpsr: u32,
}

impl User {
    #[inline]
    fn matches(&self, condition: u32) -> bool {
        let flags = self.cpsr;
        let ge = (flags ^ (flags << 3)) & SIGN == 0;
        let set = match condition >> 1 {
            0 => flags & ZERO != 0,
            1 => flags & CARRY != 0,
            2 => flags & SIGN != 0,
            3 => flags & OVERFLOW != 0,
            4 => flags & (CARRY | ZERO) == CARRY,
            5 => ge,
            6 => ge && flags & ZERO == 0,
            _ => return true,
        };
        set ^ (condition & 1 != 0)
    }

    #[inline]
    fn operand(&self, index: usize) -> u32 {
        if index == PC {
            self.regs[PC].wrapping_add(8)
        } else {
            self.regs[index]
        }
    }

    // The caller advances PC after a successful instruction. Returning false
    // leaves registers and data memory untouched for the reference decoder.
    #[inline]
    fn execute(&mut self, op: u32, memory: &mut AddressSpace) -> bool {
        let condition = op >> 28;
        if condition == 15 {
            return false;
        }
        if condition != 14 && !self.matches(condition) {
            return true;
        }
        match (op >> 25) & 7 {
            0 if op & 0x0fff_ffd0 == 0x012f_ff10 => {
                let target = self.operand((op & 15) as usize);
                if target & 3 != 0 || op & 15 == 15 {
                    return false;
                }
                if op & 32 != 0 {
                    self.regs[LR] = self.regs[PC].wrapping_add(4);
                }
                self.regs[PC] = target.wrapping_sub(4);
                true
            }
            0 if is_signed_multiply(op) => self.signed_multiply(op),
            0 if op & 0x90 == 0x90 && op & 0x60 != 0 => self.extra_transfer(op, memory),
            0 if op & 0x0fc0_00f0 == 0x90 || op & 0x0f80_00f0 == 0x0080_0090 => self.multiply(op),
            0 if op & 0x0fff_0ff0 == 0x016f_0f10 => {
                let dest = ((op >> 12) & 15) as usize;
                let source = (op & 15) as usize;
                if dest == PC || source == PC {
                    return false;
                }
                self.regs[dest] = self.regs[source].leading_zeros();
                true
            }
            0 if op & 0x90 == 0x10 => self.register_shift(op),
            0 if op & 0x10 != 0 => false,
            0 | 1 => self.arithmetic(op),
            2 | 3 => self.transfer(op, memory),
            4 => self.multiple(op, memory),
            5 => {
                let offset = ((op << 8) as i32 >> 6) as u32;
                let next = self.regs[PC].wrapping_add(4);
                if op & (1 << 24) != 0 {
                    self.regs[LR] = next;
                }
                self.regs[PC] = next.wrapping_add(offset);
                true
            }
            _ => false,
        }
    }
}

// Keep the interpreter loop separate from the scheduler and syscall dispatcher
// so a browser can tier up the hot code independently.
#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(super) fn run(cpu: &mut Cpu, memory: &mut AddressSpace, budget: u32) -> Burst {
    let mut user = User {
        regs: std::array::from_fn(|i| cpu.reg_get(Mode::User, i as u8)),
        cpsr: cpu.reg_get(Mode::User, reg::CPSR),
    };
    let mut executed = 0;
    let mut last_pc = user.regs[PC];
    while executed < budget {
        last_pc = user.regs[PC];
        // For unmapped/file-backed fetches the reference decoder must do
        // the fetch itself, preserving its fault and paging side effects.
        let Some(op) = memory.resident_word(last_pc) else {
            break;
        };
        if !user.execute(op, memory) {
            break;
        }
        user.regs[PC] = user.regs[PC].wrapping_add(4);
        executed += 1;
        if memory.fault.is_some() || user.cpsr & 32 != 0 {
            break;
        }
    }
    if executed != 0 {
        for (i, value) in user.regs.into_iter().enumerate() {
            cpu.reg_set(Mode::User, i as u8, value);
        }
        cpu.reg_set(Mode::User, reg::CPSR, user.cpsr);
    }
    Burst { executed, last_pc }
}
