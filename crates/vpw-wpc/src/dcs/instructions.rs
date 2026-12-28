//! ADSP-2105 instruction formats used by DCS. See PinMAME adsp2100_execute.
use super::{Dcs, registers::Cpu};

impl Cpu {
    fn condition(&mut self, op: usize) -> bool {
        let zero = self.flags & 1 != 0;
        let less = (self.flags & 2 != 0) ^ (self.flags & 4 != 0);
        let pass = match op & 14 {
            0 => zero,
            2 => !less && !zero,
            4 => less,
            6 => self.flags & 4 != 0,
            8 => self.flags & 8 != 0,
            10 => self.flags & 16 != 0,
            12 => self.flags & 64 != 0,
            _ if op & 1 != 0 => return true,
            _ => {
                self.counter = self.counter.saturating_sub(1);
                if self.counter != 0 {
                    return true;
                }
                self.counter = self.counters.pop().unwrap_or(0);
                return false;
            }
        };
        pass ^ (op & 1 != 0)
    }
    fn advance(&mut self) {
        if let Some(&(end, condition)) = self.loops.last()
            && self.pc == end
        {
            if self.condition(condition) {
                self.pc = self.calls.last().copied().unwrap_or(0);
                return;
            }
            self.loops.pop();
            self.calls.pop();
        }
        self.pc = (self.pc + 1) & 0x3fff;
    }
    pub fn interrupt(&mut self, command_ready: bool) {
        let level = if command_ready && self.control & 4 == 0 {
            32
        } else {
            0
        };
        let ready = (self.pending | level) & self.mask & 0x3f;
        if ready == 0 {
            return;
        }
        let priority = ready.leading_zeros() - 10;
        self.pending &= !(32 >> priority);
        self.push(self.pc);
        self.save_status();
        self.pc = 4 + priority as u16 * 4;
        self.idle = false;
        if self.control & 16 != 0 {
            self.mask &= !(63 >> priority);
        } else {
            self.mask = 0;
        }
    }
    fn update_mode(&mut self, op: usize) {
        let mut mode = self.mode;
        for (flag, bit) in [4, 6, 8, 10, 12, 14, 2].into_iter().enumerate() {
            if op & (2 << bit) != 0 {
                mode = (mode & !(1 << flag)) | (((op >> bit & 1) as u16) << flag);
            }
        }
        self.set_mode(mode);
    }
    fn stack_control(&mut self, op: usize) {
        if op & 16 != 0 {
            self.calls.pop();
        }
        if op & 8 != 0 {
            self.loops.pop();
        }
        if op & 4 != 0 {
            self.counter = self.counters.pop().unwrap_or(0);
        }
        match op & 3 {
            2 => self.save_status(),
            3 => self.restore_status(),
            _ => {}
        }
    }
}

impl Dcs {
    fn parallel_move(&mut self, op: usize, space: usize, store: bool, shift: bool) {
        let reg = (op >> 4) & 15;
        let address = self.cpu.address(op, if space == 1 { 0 } else { 4 });
        if store {
            let val = self.cpu.core.data[reg];
            if space == 0 {
                self.store_program(address, val)
            } else {
                self.store_data(address, val)
            }
        }
        if shift {
            self.cpu.shift(op, false)
        } else {
            self.cpu.compute(op, op & 0x40000 != 0)
        }
        if !store {
            let value = if space == 0 {
                self.read_program(address)
            } else {
                self.read_data(address)
            };
            self.write(0, reg, value);
        }
    }
    pub(super) fn step(&mut self) {
        let cpu = &mut self.cpu;
        let pc = cpu.pc;
        let op = self.program[pc as usize] as usize;
        cpu.advance();
        let code = op >> 16;
        let group = (code >> 2) & 3;
        let reg = op & 15;
        let destination = (op >> 4) & 15;
        let immediate = (op >> 4) as u16;
        let address = immediate & 0x3fff;
        match code {
            0x02 if op & 0x8000 != 0 => cpu.idle = true,
            0x03 if op & 2 == 0 => {
                if op & 1 != 0 {
                    cpu.push(cpu.pc);
                }
                cpu.pc = (address & 4095) | ((op as u16 & 12) << 10);
            }
            4 => cpu.stack_control(op),
            5 if cpu.flags & 64 != 0 => {
                cpu.core.set_accumulator(if cpu.core.data[13] & 128 != 0 {
                    i32::MIN as i64
                } else {
                    i32::MAX as i64
                });
            }
            6 | 7 => cpu.divide(op, code == 6),
            9 => {
                cpu.address(op, (op >> 2) & 4);
            }
            10 if cpu.condition(op) => {
                cpu.pc = cpu.calls.pop().unwrap_or(0);
                if op & 16 != 0 {
                    cpu.restore_status();
                }
            }
            11 if cpu.condition(op) => {
                if op & 16 != 0 {
                    cpu.push(cpu.pc);
                }
                cpu.pc = cpu.index[4 + ((op >> 6) & 3)];
            }
            12 => cpu.update_mode(op),
            13 => {
                let value = cpu.read((op >> 8) & 3, reg);
                self.write((op >> 10) & 3, destination, value);
            }
            14 if cpu.condition(op) => cpu.shift(op, false),
            15 => cpu.shift(op, true),
            16 => {
                cpu.shift(op, false);
                let value = cpu.core.data[reg];
                self.write(0, destination, value);
            }
            0x11..=0x13 => self.parallel_move(op, code - 0x11, op & 0x8000 != 0, true),
            0x14..=0x17 => {
                if cpu.loops.len() < 4 {
                    cpu.loops.push((address, reg));
                }
                cpu.push(cpu.pc);
            }
            0x18..=0x1f if cpu.condition(op) => {
                if code >= 0x1c {
                    cpu.push(cpu.pc);
                } else if address == pc && reg == 15 {
                    cpu.idle = true;
                }
                cpu.pc = address;
            }
            0x20..=0x27 if cpu.condition(op) => cpu.compute(op, code & 4 != 0),
            0x28..=0x2f => {
                let value = cpu.core.data[reg];
                cpu.compute(op, code & 4 != 0);
                self.write(0, destination, value);
            }
            0x30..=0x3f => self.write(group, reg, ((address << 2) as i16 >> 2) as u16),
            0x40..=0x4f => self.write(0, reg, immediate),
            0x50..=0x7f => self.parallel_move(op, (code >> 4) - 5, code & 8 != 0, false),
            0x80..=0x8f => {
                let value = self.read_data(address as usize);
                self.write(group, reg, value);
            }
            0x90..=0x9f => {
                let value = cpu.read(group, reg);
                self.store_data(address as usize, value);
            }
            0xa0..=0xbf => {
                let dest = cpu.address(op, (code >> 2) & 4);
                self.store_data(dest, immediate);
            }
            0xc0..=0xff => {
                cpu.compute(op, false);
                let data = cpu.address(op, 0);
                let program = cpu.address(op >> 4, 4);
                self.cpu.core.data[group] = self.read_data(data);
                self.cpu.core.data[4 + ((code >> 4) & 3)] = self.read_program(program);
            }
            _ => {} // NOP, unconnected external flags, or a false condition.
        }
    }
}
