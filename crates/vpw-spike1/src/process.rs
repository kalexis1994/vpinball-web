//! Deterministic user-mode ARM execution. No guest syscall reaches the host OS.
mod arm;
mod syscalls;
mod threads;
use crate::{Game, executable, memory::AddressSpace};
use arm32_cpu::{Cpu, Mode, reg};
use threads::{QUANTUM, Thread};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Budget,
    Deadlock,
    UnsupportedDevice {
        pc: u32,
        fd: u32,
        call: u32,
        request: u32,
    },
    Exit(i32),
    UnsupportedCall {
        pc: u32,
        number: u32,
    },
    InvalidInstruction {
        pc: u32,
    },
    MemoryFault {
        pc: u32,
        address: u32,
    },
}

pub struct Process<'a> {
    pub(crate) clock: crate::clock::Clock,
    umask: u32,
    pub(crate) descriptors: crate::descriptors::Descriptors,
    pub trace: bool,
    use_fast_arm: bool,
    current: Thread,
    queue: std::collections::VecDeque<Thread>,
    next_tid: u32,
    remaining: u32,
    pub(crate) memory: AddressSpace<'a>,
    instructions: u64,
    calls: u64,
    stopped: Option<Stop>,
    signal_actions: [[u32; 5]; 64],
}

impl Process<'_> {
    pub fn load(game: Game, program: &[u8]) -> Result<Self, String> {
        let mut executable = executable::load(program, game.folder)?;
        let mut descriptors = crate::descriptors::Descriptors::new(game);
        descriptors
            .nodes
            .discover(game, program, &mut executable.memory);
        let (closed, polarity) = descriptors.nodes.cpu_inputs();
        descriptors.inputs.set(closed, polarity);
        let mut cpu = Cpu::new();
        let thumb = (executable.entry & 1) << 5;
        cpu.reg_set(Mode::User, reg::CPSR, 0x10 | thumb);
        cpu.reg_set(Mode::User, reg::PC, executable.entry & !1);
        cpu.reg_set(Mode::User, reg::SP, executable.stack);
        Ok(Self {
            clock: crate::clock::Clock::new(),
            umask: 0o22,
            descriptors,
            trace: false,
            use_fast_arm: true,
            current: Thread::main(cpu),
            queue: Default::default(),
            next_tid: 101,
            remaining: QUANTUM,
            memory: executable.memory,
            instructions: 0,
            calls: 0,
            stopped: None,
            signal_actions: [[0; 5]; 64],
        })
    }

    pub fn instructions(&self) -> u64 {
        self.instructions
    }
    /// Select the single-instruction reference path for differential tests.
    pub fn set_fast_arm(&mut self, enabled: bool) {
        self.use_fast_arm = enabled;
    }
    pub fn ram_byte(&self, address: u32) -> Option<u8> {
        self.memory.peek(address)
    }
    pub fn bus_stats(&self) -> &crate::BusStats {
        &self.descriptors.nodes.stats
    }
    pub fn set_node_switch(&mut self, node: u8, position: u8, closed: bool) {
        self.descriptors
            .nodes
            .set_switch(node, position, closed, self.clock.now())
    }
    pub fn take_node_coil(&mut self, node: u8, position: u8) -> u8 {
        self.descriptors
            .nodes
            .coil(node, position, self.clock.now())
    }
    pub fn node_light(&self, node: u8, position: u8) -> u8 {
        self.descriptors
            .nodes
            .light(node, position, self.clock.now())
    }
    pub fn node_addresses(&self) -> &[u8] {
        &self.descriptors.nodes.order
    }
    pub(crate) fn set_lcd_id(&mut self, id: u32) {
        self.descriptors.nodes.lcd_id = id
    }
    pub fn file_page_reads(&self) -> u64 {
        self.memory.files.reads
    }
    /// Set physical CPU-board input bits in SPI wire order, before polarity conversion.
    pub fn set_cpu_inputs(&mut self, closed: u64, active_high: u64) {
        self.descriptors.inputs.set(closed, active_high);
    }
    pub fn device_path(&self, fd: u32) -> Option<&str> {
        self.descriptors.device(fd)
    }
    pub fn dmd_frames(&self) -> u64 {
        self.descriptors.display.frames
    }
    pub fn sample_rate_hz(&self) -> u32 {
        self.descriptors.audio.rate()
    }
    pub fn drain_audio(&mut self) -> impl Iterator<Item = [i16; 2]> {
        self.descriptors.audio.drain()
    }
    /// Row-major 128x32 brightness levels from 0 to 15.
    pub fn dmd(&self) -> &[u8; 4096] {
        &self.descriptors.display.pixels
    }
    pub fn syscalls(&self) -> u64 {
        self.calls
    }
    pub fn pc(&self) -> u32 {
        self.current.cpu.reg_get(Mode::User, reg::PC)
    }

    /// A budget counts 400 MHz virtual cycles, including idle time. A budget
    /// expiration is resumable. Faults and exit are latched.
    pub fn run(&mut self, budget: u32) -> Stop {
        if let Some(stop) = self.stopped {
            return stop;
        }
        let end = self.clock.cycles + u64::from(budget);
        while self.clock.cycles < end {
            if self.remaining == 0 {
                if let Err(reason) = self.schedule(end) {
                    self.stopped = Some(reason);
                    return reason;
                }
                if self.clock.cycles == end {
                    break;
                }
            }
            if !self.current.cpu.thumb_mode()
                && (self.use_fast_arm
                    || self
                        .memory
                        .resident_word(self.pc())
                        .is_some_and(arm::is_signed_multiply))
            {
                let budget = if self.use_fast_arm {
                    u64::from(self.remaining).min(end - self.clock.cycles) as u32
                } else {
                    1
                };
                let burst = arm::run(&mut self.current.cpu, &mut self.memory, budget);
                self.remaining -= burst.executed;
                self.instructions += u64::from(burst.executed);
                self.clock.cycles += u64::from(burst.executed);
                if let Some(address) = self.memory.fault {
                    let reason = Stop::MemoryFault {
                        pc: burst.last_pc,
                        address,
                    };
                    self.stopped = Some(reason);
                    return reason;
                }
                if burst.executed == budget {
                    continue;
                }
            }
            self.remaining -= 1;
            let pc = self.pc();
            self.instructions += 1;
            self.clock.cycles += 1;
            let decoded = self.current.cpu.step(&mut self.memory);
            let mut stop = match (decoded, self.current.cpu.mode()) {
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
}
