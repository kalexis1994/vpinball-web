//! ARM Linux syscall entry and PinMAME-compatible dispatch.
use super::{Process, Stop, threads};
use arm32_cpu::{Memory, Mode, reg};

impl Process<'_> {
    fn signal_settings(&mut self, nr: u32, [how, new, old, ..]: [u32; 6]) -> Result<u32, i32> {
        let size = if nr == 174 { 20 } else { 8 };
        if (new != 0 && !self.memory.accessible(new, size))
            || (old != 0 && !self.memory.accessible(old, size))
        {
            return Err(-14);
        }
        if nr == 174 {
            if !(1..=64).contains(&how) {
                return Err(-22);
            }
            let action = &mut self.signal_actions[(how - 1) as usize];
            let previous = *action;
            if new != 0 {
                *action = std::array::from_fn(|i| self.memory.r32(new + 4 * i as u32));
            }
            if old != 0 {
                for (i, value) in previous.into_iter().enumerate() {
                    self.memory.w32(old + 4 * i as u32, value);
                }
            }
        } else {
            let previous = self.current.blocked_signals;
            if new != 0 {
                let mask =
                    u64::from(self.memory.r32(new)) | (u64::from(self.memory.r32(new + 4)) << 32);
                self.current.blocked_signals = match how {
                    0 => previous | mask,
                    1 => previous & !mask,
                    2 => mask,
                    _ => return Err(-22),
                };
            }
            if old != 0 {
                self.memory.write(old, &previous.to_le_bytes());
            }
        }
        Ok(0)
    }

    pub(super) fn syscall(&mut self, pc: u32) -> Option<Stop> {
        self.calls += 1;
        let saved = self.current.cpu.reg_get(Mode::Supervisor, reg::SPSR);
        let resume = self.current.cpu.reg_get(Mode::Supervisor, reg::LR);
        let immediate = if saved & 0x20 != 0 {
            self.memory.r16(pc) as u32 & 0xff
        } else {
            self.memory.r32(pc) & 0x00ff_ffff
        };
        self.current.cpu.reg_set(Mode::User, reg::CPSR, saved);
        self.current.cpu.reg_set(Mode::User, reg::PC, resume);
        let args: [u32; 6] = std::array::from_fn(|i| self.current.cpu.reg_get(Mode::User, i as u8));
        let number = match immediate {
            0 => self.current.cpu.reg_get(Mode::User, 7), // EABI
            0x90_0000.. => immediate - 0x90_0000,         // OABI
            _ => return Some(Stop::InvalidInstruction { pc }),
        };
        let tracing = self.trace && number != 158;
        if tracing {
            eprint!("{} {pc:08x} #{number} {args:x?} ", self.current.tid);
            let path = match number {
                5 | 12 | 33 | 39 | 85 | 106 | 195 | 196 => Some(args[0]),
                322 | 327 | 334 => Some(args[1]),
                _ => None,
            };
            if let Some(ptr) = path {
                eprint!("{:?} ", self.memory.path(ptr));
            }
        }
        if number == 54
            && matches!(
                self.descriptors.device(args[0]),
                Some("/dev/ttyS3" | "/dev/ttyS4")
            )
        {
            let now = self.clock.now();
            let nodes = &mut self.descriptors.nodes;
            if (matches!(args[1], 0x5403 | 0x5404) || (args[1] == 0x5409 && args[2] != 0))
                && nodes.sent_ns > now
            {
                self.current.state = threads::State::Sleep(nodes.sent_ns);
                self.remaining = 0;
                self.current.cpu.reg_set(Mode::User, reg::PC, pc);
                return None;
            }
            if args[1] == 0x5404 || (args[1] == 0x540b && matches!(args[2], 0 | 2)) {
                nodes.flush(now)
            }
        }
        let result = match number {
            3 | 4 | 142 | 145 | 146 | 168 => match if matches!(number, 142 | 168) {
                Some(self.descriptors.poll(
                    number,
                    args,
                    &mut self.memory,
                    self.clock.now(),
                    &mut self.current.poll_deadline,
                ))
            } else if matches!(number, 145 | 146) {
                self.descriptors
                    .transfer_vectors(number, args, &mut self.memory, &self.clock)
            } else {
                self.descriptors
                    .transfer(number, args, &mut self.memory, &self.clock)
            } {
                Some(Ok(value)) => {
                    self.current.poll_deadline = None;
                    value
                }
                Some(Err(crate::descriptors::Wait(deadline))) => {
                    self.current.state = threads::State::Sleep(deadline);
                    self.remaining = 0;
                    self.current.cpu.reg_set(Mode::User, reg::PC, pc);
                    if self.trace {
                        eprintln!("waiting for device");
                    }
                    return None;
                }
                None => {
                    return Some(Stop::UnsupportedDevice {
                        pc,
                        fd: args[0],
                        call: number,
                        request: args[2],
                    });
                }
            },
            54 => match self
                .descriptors
                .ioctl(args[0], args[1], args[2], &mut self.memory)
            {
                Some(result) => result as u32,
                None => {
                    return Some(Stop::UnsupportedDevice {
                        pc,
                        fd: args[0],
                        call: number,
                        request: args[1],
                    });
                }
            },
            13 | 43 | 78 | 79 | 116 | 263 | 264 => self
                .clock
                .call(number, args, &mut self.memory)
                .unwrap_or_else(|e| e as u32),
            6 | 19 | 41 | 42 | 55 | 63 | 118 | 140 | 148 | 180 | 181 | 221 | 359 => {
                self.descriptors
                    .call(number, args, &mut self.memory)
                    .unwrap_or_else(|error| error) as u32
            }
            1 => return self.exit_thread(args[0] as i32),
            248 => return Some(Stop::Exit(args[0] as i32)),
            120 => self.clone_thread(args).unwrap_or_else(|e| e as u32),
            158 => {
                self.remaining = 0;
                0
            }
            162 | 265 => self.sleep(number, args).unwrap_or_else(|e| e as u32),
            172 if args[0] == 15 => {
                if !self.memory.accessible(args[1], 16) {
                    (-14_i32) as u32
                } else {
                    self.current.name = std::array::from_fn(|i| self.memory.r8(args[1] + i as u32));
                    self.current.name[15] = 0;
                    0
                }
            }
            172 if args[0] == 16 => self
                .memory
                .copy_out(args[1], &self.current.name)
                .unwrap_or_else(|e| e) as u32,
            190 => (-38_i32) as u32,
            // PinMAME accepts scheduler and memory advice without changing
            // host scheduling, locking pages or enforcing guest protections.
            154 | 156 | 97 | 241 | 157 | 96 | 125 | 220 | 144 | 150 | 152 => 0,
            155 => self
                .memory
                .copy_out(args[1], &0u32.to_le_bytes())
                .unwrap_or_else(|e| e) as u32,
            159 => 99,
            160 => 1,
            242 => self
                .memory
                .copy_out(args[2], &1u32.to_le_bytes())
                .map(|_| 4)
                .unwrap_or_else(|e| e) as u32,
            281 => (-97_i32) as u32,
            20 => 100,
            224 => self.current.tid,
            256 => {
                self.current.clear_tid = args[0];
                self.current.tid
            }
            64 => 1,
            // In-memory mounts have no host permissions or disk to flush.
            15 | 36 | 373 | 143 => 0,
            21 => (-6_i32) as u32,
            52 => (-22_i32) as u32,
            60 => std::mem::replace(&mut self.umask, args[0] & 0o777),
            199..=202 => 0,
            45 => self.memory.brk(args[0]),
            91 => self
                .memory
                .unmap(args[0], args[1])
                .unwrap_or_else(|e| e as u32),
            5
            | 10
            | 12
            | 33
            | 38
            | 39
            | 85
            | 106
            | 108
            | 183
            | 195..=197
            | 217
            | 322
            | 327
            | 334 => self
                .descriptors
                .path_call(number, args, &mut self.memory)
                .unwrap_or_else(|error| error) as u32,
            240 => self.futex(args).unwrap_or_else(|e| e as u32),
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
                self.memory
                    .copy_out(args[0], &utsname)
                    .unwrap_or_else(|e| e) as u32
            }
            174 | 175 => self
                .signal_settings(number, args)
                .unwrap_or_else(|e| e as u32),
            191 => {
                let soft = if args[0] == 3 { 8u32 << 20 } else { u32::MAX };
                let limit = (u64::from(soft) | 0xffff_ffff_0000_0000).to_le_bytes();
                self.memory.copy_out(args[1], &limit).unwrap_or_else(|e| e) as u32
            }
            192 if args[3] & 0x20 != 0 && args[3] & 0x10 == 0 => self
                .memory
                .map_anonymous(args[1])
                .unwrap_or((-12_i32) as u32),
            192 if args[3] & 0x30 == 0 && args[2] & 2 == 0 => self
                .descriptors
                .map_file(args, &mut self.memory)
                .unwrap_or_else(|error| error as u32),
            338 | 0xf0002 => 0, // set_robust_list, cacheflush
            0xf0005 => {
                self.current.tls = args[0];
                self.memory.set_tls(args[0]);
                0
            }
            _ => return Some(Stop::UnsupportedCall { pc, number }),
        };
        if tracing {
            eprintln!("=> {}", result as i32);
        }
        self.current.cpu.reg_set(Mode::User, 0, result);
        None
    }
}
