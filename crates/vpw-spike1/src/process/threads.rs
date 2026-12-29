//! Cooperative ARM thread contexts with PinMAME's 200,000 cycle quantum.
use super::{Cpu, Mode, Process, Stop, reg};
use arm32_cpu::Memory;
pub(super) const QUANTUM: u32 = 200_000;

#[derive(Clone, Copy)]
pub(super) enum State {
    Ready,
    Sleep(u64),
    Futex {
        address: u32,
        mask: u32,
        deadline: Option<u64>,
    },
    Exited,
}
#[derive(Clone, Copy)]
pub(super) struct Thread {
    pub cpu: Cpu,
    pub tid: u32,
    pub tls: u32,
    pub clear_tid: u32,
    pub blocked_signals: u64,
    pub name: [u8; 16],
    pub state: State,
    pub poll_deadline: Option<u64>,
}
impl Thread {
    pub fn main(cpu: Cpu) -> Self {
        Self {
            cpu,
            tid: 100,
            tls: 0,
            clear_tid: 0,
            blocked_signals: 0,
            name: [0; 16],
            state: State::Ready,
            poll_deadline: None,
        }
    }
    fn deadline(&self) -> Option<u64> {
        match self.state {
            State::Sleep(ns) => Some(ns),
            State::Futex { deadline, .. } => deadline,
            _ => None,
        }
    }
}
impl Process<'_> {
    pub fn threads_created(&self) -> u32 {
        self.next_tid - 100
    }

    pub(super) fn schedule(&mut self, end: u64) -> Result<(), Stop> {
        let pc = self.pc();
        // Replay a preempted kuser_cmpxchg before its conditional store.
        if (0xffff0fc0..0xffff0fcc).contains(&pc) {
            self.current.cpu.reg_set(Mode::User, reg::PC, 0xffff0fc0);
        }
        if !matches!(self.current.state, State::Exited) {
            self.queue.push_back(self.current);
        }
        loop {
            let now = self.clock.now();
            for thread in &mut self.queue {
                if thread.deadline().is_some_and(|d| d <= now) {
                    if matches!(thread.state, State::Futex { .. }) {
                        thread.cpu.reg_set(Mode::User, 0, (-110_i32) as u32);
                    }
                    thread.state = State::Ready;
                }
            }
            if let Some(index) = self
                .queue
                .iter()
                .position(|t| matches!(t.state, State::Ready))
            {
                self.current = self.queue.remove(index).unwrap();
                self.memory.set_tls(self.current.tls);
                self.remaining = QUANTUM;
                return Ok(());
            }
            let deadline = self
                .queue
                .iter()
                .filter_map(Thread::deadline)
                .min()
                .ok_or(Stop::Deadlock)?;
            let idle = self.clock.until(deadline).min(end - self.clock.cycles);
            self.clock.cycles += idle;
            if self.clock.cycles == end {
                // Restore the paused context so another budget can resume it.
                self.current = self.queue.pop_back().unwrap();
                return Ok(());
            }
        }
    }

    pub(super) fn clone_thread(
        &mut self,
        [flags, stack, parent, tls, child, ..]: [u32; 6],
    ) -> Result<u32, i32> {
        if flags & 0x10100 != 0x10100 {
            return Err(-38);
        }
        if stack == 0 {
            return Err(-22);
        }
        if self.queue.len() >= 127 || self.next_tid == u32::MAX {
            return Err(-11);
        }
        if (flags & 0x100000 != 0 && !self.memory.accessible(parent, 4))
            || (flags & 0x1000000 != 0 && !self.memory.accessible(child, 4))
        {
            return Err(-14);
        }
        let mut thread = self.current;
        thread.tid = self.next_tid;
        self.next_tid += 1;
        thread.cpu.reg_set(Mode::User, 0, 0);
        thread.cpu.reg_set(Mode::User, reg::SP, stack);
        if flags & 0x80000 != 0 {
            thread.tls = tls
        }
        thread.clear_tid = if flags & 0x200000 != 0 { child } else { 0 };
        if flags & 0x100000 != 0 {
            self.memory.w32(parent, thread.tid)
        }
        if flags & 0x1000000 != 0 {
            self.memory.w32(child, thread.tid)
        }
        self.queue.push_back(thread);
        Ok(thread.tid)
    }

    pub(super) fn exit_thread(&mut self, code: i32) -> Option<Stop> {
        let address = self.current.clear_tid;
        if address != 0 && self.memory.accessible(address, 4) {
            self.memory.w32(address, 0);
            self.wake(address, 1, u32::MAX);
        }
        self.current.state = State::Exited;
        self.remaining = 0;
        self.queue.is_empty().then_some(Stop::Exit(code))
    }

    pub(super) fn sleep(&mut self, nr: u32, [clock, flags, req, ..]: [u32; 6]) -> Result<u32, i32> {
        let pointer = if nr == 162 { clock } else { req };
        let absolute = (nr == 265 && flags & 1 != 0).then_some(clock);
        let deadline = self.clock.deadline(&mut self.memory, pointer, absolute)?;
        if deadline > self.clock.now() {
            self.current.state = State::Sleep(deadline);
            self.remaining = 0;
        }
        Ok(0)
    }

    fn wake(&mut self, address: u32, count: u32, mask: u32) -> u32 {
        let mut woken = 0;
        for thread in &mut self.queue {
            if woken == count {
                break;
            }
            if let State::Futex {
                address: target,
                mask: bits,
                ..
            } = thread.state
                && target == address
                && bits & mask != 0
            {
                thread.state = State::Ready;
                woken += 1;
            }
        }
        woken
    }

    pub(super) fn futex(
        &mut self,
        [address, op, value, timeout, target, bits]: [u32; 6],
    ) -> Result<u32, i32> {
        let cmd = op & 0x7f;
        let mask = if matches!(cmd, 9 | 10) {
            bits
        } else {
            u32::MAX
        };
        if address % 4 != 0 || mask == 0 {
            return Err(-22);
        }
        if !self.memory.accessible(address, 4) {
            return Err(-14);
        }
        match cmd {
            0 | 9 => {
                if self.memory.r32(address) != value {
                    return Err(-11);
                }
                let deadline = if timeout != 0 {
                    let absolute = (cmd == 9).then_some(u32::from(op & 256 == 0));
                    let ns = self.clock.deadline(&mut self.memory, timeout, absolute)?;
                    if ns <= self.clock.now() {
                        return Err(-110);
                    }
                    Some(ns)
                } else {
                    None
                };
                self.current.state = State::Futex {
                    address,
                    mask,
                    deadline,
                };
                self.remaining = 0;
                Ok(0)
            }
            1 | 10 => Ok(self.wake(address, value, mask)),
            3 | 4 => {
                if cmd == 4 && self.memory.r32(address) != bits {
                    return Err(-11);
                }
                let woken = self.wake(address, value, mask);
                let mut moved = 0;
                for thread in &mut self.queue {
                    if moved == timeout {
                        break;
                    }
                    if let State::Futex {
                        address: ref mut addr,
                        ..
                    } = thread.state
                        && *addr == address
                    {
                        *addr = target;
                        moved += 1;
                    }
                }
                Ok(woken + moved)
            }
            _ => Err(-38),
        }
    }
}
