//! Deterministic user-mode ARM execution. No guest syscall reaches the host OS.
use crate::{Game, executable, memory::AddressSpace};
use arm32_cpu::{Cpu, Memory, Mode, reg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Budget,
    Exit(i32),
    UnsupportedCall { pc: u32, number: u32 },
    InvalidInstruction { pc: u32 },
    MemoryFault { pc: u32, address: u32 },
}

pub struct Process {
    cpu: Cpu,
    memory: AddressSpace,
    instructions: u64,
    calls: u64,
    stopped: Option<Stop>,
    signal_actions: [[u32; 5]; 64],
    blocked_signals: u64,
    executable_path: String,
}

impl Process {
    pub fn load(game: Game, program: &[u8]) -> Result<Self, String> {
        let executable = executable::load(program, game.folder)?;
        let mut cpu = Cpu::new();
        let thumb = (executable.entry & 1) << 5;
        cpu.reg_set(Mode::User, reg::CPSR, 0x10 | thumb);
        cpu.reg_set(Mode::User, reg::PC, executable.entry & !1);
        cpu.reg_set(Mode::User, reg::SP, executable.stack);
        Ok(Self {
            cpu,
            memory: executable.memory,
            instructions: 0,
            calls: 0,
            stopped: None,
            signal_actions: [[0; 5]; 64],
            blocked_signals: 0,
            executable_path: format!("/games/{}/game", game.folder),
        })
    }

    pub fn instructions(&self) -> u64 {
        self.instructions
    }
    pub fn syscalls(&self) -> u64 {
        self.calls
    }
    pub fn pc(&self) -> u32 {
        self.cpu.reg_get(Mode::User, reg::PC)
    }

    /// A budget expiration is resumable. Faults and exit are latched.
    pub fn run(&mut self, budget: u32) -> Stop {
        if let Some(stop) = self.stopped {
            return stop;
        }
        for _ in 0..budget {
            let pc = self.pc();
            self.instructions += 1;
            let decoded = self.cpu.step(&mut self.memory);
            let mut stop = match (decoded, self.cpu.mode()) {
                (true, Mode::User) => None,
                (true, Mode::Supervisor) if self.pc() == 8 => self.syscall(pc),
                _ => Some(Stop::InvalidInstruction { pc }),
            };
            if let Some(address) = self.memory.fault {
                stop = Some(Stop::MemoryFault { pc, address });
            }
            if let Some(reason) = stop {
                self.stopped = stop;
                return reason;
            }
        }
        Stop::Budget
    }

    fn syscall(&mut self, pc: u32) -> Option<Stop> {
        self.calls += 1;
        let saved = self.cpu.reg_get(Mode::Supervisor, reg::SPSR);
        let resume = self.cpu.reg_get(Mode::Supervisor, reg::LR);
        let immediate = if saved & 0x20 != 0 {
            self.memory.r16(pc) as u32 & 0xff
        } else {
            self.memory.r32(pc) & 0x00ff_ffff
        };
        self.cpu.reg_set(Mode::User, reg::CPSR, saved);
        self.cpu.reg_set(Mode::User, reg::PC, resume);
        let arg = |n| self.cpu.reg_get(Mode::User, n);
        let number = match immediate {
            0 => arg(7),                          // EABI
            0x90_0000.. => immediate - 0x90_0000, // OABI
            _ => return Some(Stop::InvalidInstruction { pc }),
        };
        let result = match number {
            1 | 248 => return Some(Stop::Exit(arg(0) as i32)),
            20 | 224 | 256 => 100, // initial pid and tid
            64 => 1,
            199..=202 => 0,
            45 => self.memory.brk(arg(0)),
            85 => {
                if b"/proc/self/exe\0"
                    .iter()
                    .enumerate()
                    .all(|(i, byte)| self.memory.r8(arg(0).wrapping_add(i as u32)) == *byte)
                {
                    let size = (arg(2) as usize).min(self.executable_path.len());
                    self.memory
                        .write(arg(1), &self.executable_path.as_bytes()[..size]);
                    size as u32
                } else {
                    (-22_i32) as u32
                }
            }
            // Only the main thread is runnable during early startup. A wake
            // finds no waiters. Never fabricate success for a blocking wait.
            240 if matches!(arg(1) & 0x7f, 1 | 10) => 0,
            240 if matches!(arg(1) & 0x7f, 0 | 9) && self.memory.r32(arg(0)) != arg(2) => {
                (-11_i32) as u32
            }
            122 => {
                let mut utsname = [0; 65 * 6];
                for (field, value) in utsname.as_chunks_mut::<65>().0.iter_mut().zip([
                    "Linux",
                    "spike",
                    "3.10.0",
                    "#1 PREEMPT",
                    "armv5tejl",
                    "(none)",
                ]) {
                    field[..value.len()].copy_from_slice(value.as_bytes());
                }
                self.memory.write(arg(0), &utsname);
                0
            }
            174 if (1..=64).contains(&arg(0)) => {
                let action = &mut self.signal_actions[(arg(0) - 1) as usize];
                let old = *action;
                if arg(1) != 0 {
                    *action =
                        std::array::from_fn(|i| self.memory.r32(arg(1).wrapping_add(4 * i as u32)));
                }
                if arg(2) != 0 {
                    for (i, value) in old.into_iter().enumerate() {
                        self.memory.w32(arg(2).wrapping_add(4 * i as u32), value);
                    }
                }
                0
            }
            174 => (-22_i32) as u32,
            175 => {
                let previous = self.blocked_signals;
                if arg(1) != 0 {
                    let mask = self.memory.r32(arg(1)) as u64
                        | ((self.memory.r32(arg(1).wrapping_add(4)) as u64) << 32);
                    self.blocked_signals = match arg(0) {
                        0 => previous | mask,
                        1 => previous & !mask,
                        2 => mask,
                        _ => previous,
                    };
                }
                if arg(2) != 0 {
                    self.memory.write(arg(2), &previous.to_le_bytes());
                }
                if arg(1) != 0 && arg(0) > 2 {
                    (-22_i32) as u32
                } else {
                    0
                }
            }
            191 => {
                let soft = if arg(0) == 3 { 8u32 << 20 } else { u32::MAX };
                self.memory.w32(arg(1), soft);
                self.memory.w32(arg(1).wrapping_add(4), u32::MAX);
                0
            }
            192 if arg(3) & 0x20 != 0 && arg(3) & 0x10 == 0 => self
                .memory
                .map_anonymous(arg(1))
                .unwrap_or((-12_i32) as u32),
            338 | 0xf0002 => 0, // set_robust_list, cacheflush
            0xf0005 => {
                self.memory.set_tls(arg(0));
                0
            }
            _ => return Some(Stop::UnsupportedCall { pc, number }),
        };
        self.cpu.reg_set(Mode::User, 0, result);
        None
    }
}
