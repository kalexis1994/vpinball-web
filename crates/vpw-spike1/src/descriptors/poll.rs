//! ARM pollfd and fd_set layouts. A retried syscall keeps its original deadline.
use super::{Descriptors, File, LIMIT, Wait, paths::Node};
use crate::memory::AddressSpace;
use arm32_cpu::Memory;

pub(super) const RECHECK_NS: u64 = 1_000_000;

impl Descriptors {
    fn events(&self, fd: u32, requested: u16, now: u64) -> u16 {
        let Some(Some(slot)) = self.slots.get(fd as usize) else {
            return 0x20;
        };
        let readable = match &slot.open.file {
            File::Reader(queue) => {
                !queue.borrow().is_empty() || std::rc::Rc::strong_count(queue) == 1
            }
            File::Console | File::Writer(_) => false,
            File::Node(Node::Device(path)) => match path.as_str() {
                "/dev/adc" => self.adc.ready(now),
                "/dev/ttyS3" | "/dev/ttyS4" => self.nodes.arrival().is_some_and(|t| t <= now),
                _ => false,
            },
            _ => true,
        };
        requested & (4 | u16::from(readable))
    }

    pub fn poll(
        &self,
        nr: u32,
        [a, b, c, d, e, _]: [u32; 6],
        mem: &mut AddressSpace,
        now: u64,
        deadline: &mut Option<u64>,
    ) -> Result<u32, Wait> {
        let done = |error: i32| Ok(error as u32);
        let mut count = 0;
        let mut sets = [[0u32; 32]; 3];
        let mut words = 0;
        let timeout = if nr == 168 {
            if b > LIMIT as u32 {
                return done(-22);
            }
            if !mem.accessible(a, 8 * b) {
                return done(-14);
            }
            for i in 0..b {
                let addr = a + 8 * i;
                let fd = mem.r32(addr);
                let events = if (fd as i32) < 0 {
                    0
                } else {
                    self.events(fd, mem.r16(addr + 4), now)
                };
                mem.w16(addr + 6, events);
                count += u32::from(events != 0);
            }
            if (c as i32) < 0 {
                u64::MAX
            } else {
                u64::from(c) * 1_000_000
            }
        } else {
            if (a as i32) < 0 {
                return done(-22);
            }
            let nfds = a.min(LIMIT as u32);
            words = nfds.div_ceil(32);
            for (index, address) in [b, c, d].into_iter().enumerate() {
                if address == 0 {
                    continue;
                }
                if !mem.accessible(address, words * 4) {
                    return done(-14);
                }
                for i in 0..words {
                    let mut bits = mem.r32(address + 4 * i);
                    while bits != 0 {
                        let bit = bits.trailing_zeros();
                        bits &= bits - 1;
                        let fd = i * 32 + bit;
                        if fd >= nfds {
                            break;
                        }
                        let events = self.events(fd, [1, 4, 0][index], now);
                        if events == 0x20 {
                            return done(-9);
                        }
                        if events != 0 {
                            sets[index][i as usize] |= 1 << bit;
                            count += 1
                        }
                    }
                }
            }
            if e == 0 {
                u64::MAX
            } else {
                if !mem.accessible(e, 8) {
                    return done(-14);
                }
                let seconds = mem.r32(e);
                let micros = mem.r32(e + 4);
                if (seconds as i32) < 0 || micros >= 1_000_000 {
                    return done(-22);
                }
                u64::from(seconds) * 1_000_000_000 + u64::from(micros) * 1000
            }
        };
        let end = deadline.unwrap_or_else(|| now.saturating_add(timeout));
        if count == 0 && end > now {
            *deadline = Some(end);
            let next = self
                .nodes
                .arrival()
                .filter(|&at| at > now)
                .unwrap_or(u64::MAX);
            return Err(Wait(end.min(now + RECHECK_NS).min(next)));
        }
        for (set, address) in sets.iter().zip([b, c, d]) {
            if address != 0 {
                for i in 0..words {
                    mem.w32(address + 4 * i, set[i as usize])
                }
            }
        }
        Ok(count)
    }
}
