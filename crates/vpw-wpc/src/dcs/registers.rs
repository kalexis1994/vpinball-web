//! ADSP-2105 register groups and the two data address generators.
//! Reference: PinMAME src/cpu/adsp2100/2100ops.c.
use super::Dcs;

#[derive(Default)]
pub(super) struct Core {
    pub data: [u16; 16],
    pub alu_feedback: u16,
    pub mac_feedback: u16,
    pub block_exponent: i16,
}

impl Core {
    pub fn accumulator(&self) -> i64 {
        ((self.data[13] as i8 as i64) << 32) | ((self.data[12] as i64) << 16) | self.data[11] as i64
    }
    pub fn set_accumulator(&mut self, value: i64) {
        self.data[11] = value as u16;
        self.data[12] = (value >> 16) as u16;
        self.data[13] = (value >> 32) as i8 as u16;
    }
}

#[derive(Default)]
pub(super) struct Cpu {
    pub core: Core,
    alternate: Core,
    pub pc: u16,
    pub flags: u16,
    pub mode: u16,
    pub mask: u16,
    pub control: u16,
    pub pending: u16,
    pub idle: bool,
    pub index: [u16; 8],
    pub length: [u16; 8],
    pub modify: [i16; 8],
    base: [u16; 8],
    pub extension: u8,
    pub counter: u16,
    pub calls: Vec<u16>,
    pub loops: Vec<(u16, usize)>,
    pub counters: Vec<u16>,
    pub status: Vec<(u16, u16, u16)>,
}
impl Cpu {
    /// An ADSP reset clears execution state but retains the data registers
    /// and both address generators (PinMAME adsp2100_reset).
    pub fn reset_execution(&mut self) {
        self.pc = 0;
        self.mode = 0;
        self.mask = 0;
        self.pending = 0;
        self.idle = false;
        self.calls.clear();
        self.counters.clear();
        self.loops.clear();
        self.status.clear();
        for i in 0..8 {
            self.set_index(i, self.index[i]);
        }
    }

    pub fn set_mode(&mut self, value: u16) {
        if (value ^ self.mode) & 1 != 0 {
            std::mem::swap(&mut self.core, &mut self.alternate)
        }
        self.mode = value & 127;
    }
    pub fn save_status(&mut self) {
        if self.status.len() < 4 {
            self.status.push((self.mode, self.flags, self.mask));
        }
    }
    pub fn restore_status(&mut self) {
        if let Some((mode, flags, mask)) = self.status.pop() {
            self.set_mode(mode);
            self.flags = flags;
            self.mask = mask;
        }
    }
    pub fn push(&mut self, pc: u16) {
        if self.calls.len() < 16 {
            self.calls.push(pc)
        }
    }
    pub fn set_index(&mut self, i: usize, val: u16) {
        self.index[i] = val & 0x3fff;
        self.base[i] = self.index[i] & !(self.length[i].next_power_of_two() - 1);
    }
    // Return the original address, then apply the signed post-modifier.
    pub fn address(&mut self, op: usize, bank: usize) -> usize {
        let i = bank + ((op >> 2) & 3);
        let address = self.index[i];
        let mut next = address.wrapping_add_signed(self.modify[bank + (op & 3)]) & 0x3fff;
        let base = self.base[i];
        let len = self.length[i];
        if next < base {
            next += len
        } else if next >= base + len {
            next -= len
        }
        self.index[i] = next & 0x3fff;
        if bank == 0 && self.mode & 2 != 0 {
            (address.reverse_bits() >> 2) as usize
        } else {
            address as usize
        }
    }
    pub fn read(&mut self, group: usize, reg: usize) -> u16 {
        match group {
            0 => self.core.data[reg],
            1 | 2 => {
                let i = 4 * (group - 1) + (reg & 3);
                match reg >> 2 {
                    0 => self.index[i],
                    1 => self.modify[i] as u16,
                    2 => self.length[i],
                    _ => 0,
                }
            }
            _ => match reg {
                0 => self.flags,
                1 => self.mode,
                2 => {
                    u16::from(self.calls.is_empty())
                        | u16::from(self.counters.is_empty()) << 2
                        | u16::from(self.status.is_empty()) << 4
                        | u16::from(self.loops.is_empty()) << 6
                }
                3 => self.mask,
                4 => self.control,
                5 => self.counter,
                6 => self.core.block_exponent as u16,
                7 => self.extension as u16,
                15 => self.calls.pop().unwrap_or(0),
                _ => 0,
            },
        }
    }
}

impl Dcs {
    pub(super) fn write(&mut self, group: usize, reg: usize, val: u16) {
        let cpu = &mut self.cpu;
        match group {
            0 => {
                if reg == 12 {
                    cpu.core.data[13] = (val as i16 >> 15) as u16
                }
                cpu.core.data[reg] = if matches!(reg, 9 | 13) {
                    val as i8 as u16
                } else {
                    val
                };
            }
            1 | 2 => {
                let i = 4 * (group - 1) + (reg & 3);
                match reg >> 2 {
                    0 => cpu.set_index(i, val),
                    1 => cpu.modify[i] = (val << 2) as i16 >> 2,
                    2 => {
                        cpu.length[i] = val & 0x3fff;
                        cpu.set_index(i, cpu.index[i]);
                    }
                    _ => {}
                }
            }
            _ => match reg {
                0 => cpu.flags = val & 255,
                1 => cpu.set_mode(val),
                3 => cpu.mask = val & 63,
                4 => cpu.control = val & 31,
                5 | 13 => {
                    if reg == 5 && cpu.counters.len() < 4 {
                        cpu.counters.push(cpu.counter);
                    }
                    cpu.counter = val & 0x3fff;
                }
                6 => cpu.core.block_exponent = (val << 11) as i16 >> 11,
                7 => cpu.extension = val as u8,
                11 => self.start_transmit(),
                12 => cpu.pending = (cpu.pending & !(val & 62)) | ((val >> 6) & 62),
                15 => cpu.push(val & 0x3fff),
                _ => {}
            },
        }
    }
}
