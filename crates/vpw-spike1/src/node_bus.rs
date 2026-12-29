//! SPIKE 1 node bus. The two UART paths lead to the same half-duplex line.
mod coils;
mod devices;
mod discovery;
mod insert;
mod lights;
mod motor;
mod stepper;
#[cfg(test)]
mod tests;
mod wiring;
use crate::memory::AddressSpace;
use std::collections::{BTreeMap, VecDeque};
use wiring::Wiring;

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct BusStats {
    pub polls: u64,
    pub received: u64,
    pub rejected: u64,
    pub replies: u64,
    pub commands: BTreeMap<u8, u64>,
    pub unknown: BTreeMap<u8, u64>,
    pub versions: BTreeMap<u8, [u8; 3]>,
    pub checksums: BTreeMap<u8, u16>,
    pub busy_ns: u64,
    pub motor_status: BTreeMap<(u8, u8), [u8; 4]>,
}

#[derive(Default)]
struct Board {
    directions: BTreeMap<u8, i8>,
    coils: [coils::Coil; 16],
    coil_mask: u16,
    lights: lights::Lights,
    part: u32,
    count: u32,
    closed: u64,
    active_high: u64,
    sampled: u64,
    changed: u64,
}
impl Board {
    fn wire(&mut self) -> [u8; 8] {
        self.sampled ^= (self.sampled ^ self.closed) | self.changed;
        self.changed = 0;
        (!(self.sampled ^ self.active_high)).to_le_bytes()
    }
}

#[derive(Default)]
pub(crate) struct NodeBus {
    insert: insert::Insert,
    wiring: Wiring,
    limits: BTreeMap<(u8, u8), [f64; 2]>,
    motors: BTreeMap<(u8, u8), motor::Motor>,
    steppers: BTreeMap<(u8, u8), stepper::Stepper>,
    pub stats: BusStats,
    pub order: Vec<u8>,
    boards: BTreeMap<u8, Board>,
    cursor: usize,
    images: discovery::Images,
    bridge_version: [u8; 3],
    pub lcd_id: u32,
    packed_leds: bool,
    arrivals: VecDeque<(u64, VecDeque<u8>)>,
    pub sent_ns: u64,
    free_ns: u64,
}

fn checksum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |sum, &b| sum.wrapping_sub(b))
}

impl NodeBus {
    fn board(&mut self, node: u8) -> &mut Board {
        self.boards.entry(node).or_default()
    }
    pub fn cpu_inputs(&mut self) -> (u64, u64) {
        let board = self.board(0);
        (board.closed, board.active_high)
    }
    pub fn arrival(&self) -> Option<u64> {
        self.arrivals.front().map(|packet| packet.0)
    }
    pub fn flush(&mut self, now: u64) {
        while self.arrival().is_some_and(|t| t <= now) {
            self.arrivals.pop_front();
        }
    }
    pub fn available(&self, now: u64) -> usize {
        self.arrivals
            .iter()
            .take_while(|p| p.0 <= now)
            .map(|p| p.1.len())
            .sum()
    }
    pub fn read(&mut self, now: u64, mem: &mut AddressSpace, addr: u32, count: u32) -> i32 {
        let length = (count as usize).min(self.available(now));
        if !mem.accessible(addr, length as u32) {
            return -14;
        }
        let mut done = 0;
        while done < length {
            let packet = &mut self.arrivals.front_mut().unwrap().1;
            let take = (length - done).min(packet.len());
            mem.write(addr + done as u32, &packet.make_contiguous()[..take]);
            packet.drain(..take);
            done += take;
            if packet.is_empty() {
                self.arrivals.pop_front();
            }
        }
        length as i32
    }
    pub fn write(
        &mut self,
        mem: &mut AddressSpace,
        packet: &[u8],
        now: u64,
        character_ns: u64,
    ) -> i32 {
        if self.arrivals.len() >= 256 {
            return -11;
        }
        let reply = match packet {
            [0] => {
                self.stats.polls += 1;
                let node = self.order.get(self.cursor).copied().unwrap_or(0);
                self.cursor = if node == 0 { 0 } else { self.cursor + 1 };
                vec![node]
            }
            [cmd, size, data @ ..] if cmd & 128 == 0 && *size as usize == data.len() => match cmd {
                3 => self.bridge_version.to_vec(),
                5 => vec![0; 4],
                6 => vec![],
                10 => vec![1, 0],
                _ => {
                    self.stats.rejected += 1;
                    vec![]
                }
            },
            [address, size, cmd, data @ .., _, reply]
                if address & 128 != 0
                    && *size as usize == data.len() + 2
                    && checksum(&packet[..packet.len() - 1]) == 0 =>
            {
                let node = address & 127;
                self.stats.received += 1;
                *self.stats.commands.entry(*cmd).or_default() += 1;
                let board = self.board(node);
                board.count = board.count.wrapping_add(1);
                let mut response = self.command(mem, node, *cmd, data, *reply, now);
                if !response.is_empty() {
                    response.push(checksum(&response));
                    response.push(0);
                }
                response
            }
            _ => {
                self.stats.rejected += 1;
                vec![]
            }
        };
        self.sent_ns = self.free_ns.max(now) + packet.len() as u64 * character_ns;
        self.free_ns = self.sent_ns + reply.len() as u64 * character_ns;
        self.stats.busy_ns += (packet.len() + reply.len()) as u64 * character_ns;
        if !reply.is_empty() {
            self.stats.replies += 1;
            self.arrivals.push_back((self.free_ns, reply.into()));
        }
        packet.len() as i32
    }

    pub fn set_switch(&mut self, node: u8, pin: u8, closed: bool, now: u64) {
        if node < 128 && pin < 64 {
            self.board(node).set_switch(pin, closed, now)
        }
    }
    pub fn coil(&mut self, node: u8, pin: u8, now: u64) -> u8 {
        let Some(board) = self.boards.get_mut(&node) else {
            return 0;
        };
        if pin >= 16 {
            return 0;
        }
        board.coils[pin as usize].output(now, board.coil_mask & (1 << pin) == 0)
    }
    pub fn light(&self, node: u8, pin: u8, now: u64) -> u8 {
        self.boards
            .get(&node)
            .map_or(0, |board| board.lights.level(pin, now))
    }
    fn command(
        &mut self,
        mem: &mut AddressSpace,
        node: u8,
        cmd: u8,
        data: &[u8],
        reply: u8,
        now: u64,
    ) -> Vec<u8> {
        for (&(address, _), motor) in &mut self.motors {
            if let Some(board) = self.boards.get_mut(&address) {
                motor.advance(board, now)
            }
        }
        let length = reply.saturating_sub(2) as usize;
        let mut result = vec![0; length];
        match cmd {
            0x31 | 0x32 | 0x34 | 0x38..=0x3c => {
                return self.stepper_command(node, cmd, data, reply, now);
            }
            0x40 | 0x41 => {
                if !self.board(node).driver(cmd, data, now) {
                    self.stats.rejected += 1
                }
                return vec![];
            }
            0x46 if data.len() >= 2 => {
                self.board(node).coil_mask = u16::from_le_bytes([data[0], data[1]]);
                return vec![];
            }
            0x72 => {
                self.board(node).lights.mask(data);
                return vec![];
            }
            0x80..=0xc0 => {
                // SDK 0.65 mixes packed updates with extended runs (0xc0).
                let packed = self.packed_leds && cmd != 0xc0;
                let lights = &mut self.board(node).lights;
                let ok = if packed {
                    lights.packed(cmd, data, now)
                } else {
                    lights.run(cmd, data, now)
                };
                if ok.is_none() {
                    self.stats.rejected += 1
                }
                return vec![];
            }
            0x51..=0x57 if !data.is_empty() => {
                let key = (node, data[0]);
                if cmd == 0x52 && length == 4 {
                    if let Some(m) = self.motors.get(&key) {
                        result.copy_from_slice(&m.status());
                        self.stats.motor_status.insert(key, m.status());
                    }
                } else {
                    if matches!(cmd, 0x51 | 0x57) && data.len() >= 17 && self.motors.len() < 32 {
                        let limits = self
                            .limits
                            .get(&key)
                            .copied()
                            .unwrap_or([-30000.0, 30000.0]);
                        self.motors
                            .entry(key)
                            .or_insert_with(|| motor::Motor::new(now, limits));
                    }
                    let board = self.boards.entry(node).or_default();
                    if !self
                        .motors
                        .get_mut(&key)
                        .is_some_and(|m| m.command(board, cmd, data))
                    {
                        self.stats.rejected += 1
                    }
                    return vec![];
                }
            }
            0xff if length == 8 => {
                result[..4].copy_from_slice(&self.board(node).count.to_le_bytes())
            }
            0xf8 if length == 4 => (),
            0xf9 if length == 16 => {
                let half = data.first().copied().unwrap_or_default() & 1;
                for (i, byte) in result.iter_mut().enumerate() {
                    *byte = (64 + node as usize * 4 + half as usize * 16 + i) as u8
                }
                let part = self.board(node).part;
                if half == 0 && part != 0 {
                    result[..4].copy_from_slice(&part.to_le_bytes())
                }
            }
            0xfe if length == 10 => {
                let image = self.images.lookup(mem, node).unwrap_or_default();
                self.stats.versions.insert(node, image.version);
                result[0] = node;
                result[1..4].copy_from_slice(&image.version);
                result[4..8].copy_from_slice(&image.part.to_le_bytes());
                result[8..].copy_from_slice(&1000u16.to_le_bytes());
            }
            0xf5 if length == 2 => {
                let crc = self.images.lookup(mem, node).unwrap_or_default().checksum;
                self.stats.checksums.insert(node, crc);
                result.copy_from_slice(&crc.to_le_bytes())
            }
            0x11 if matches!(length, 8 | 10) => {
                self.update_stepper_inputs(now);
                result[..8].copy_from_slice(&self.board(node).wire())
            }
            0xf2 if data.first() == Some(&0x30) && length == 12 => {
                result[7..11].copy_from_slice(&self.lcd_id.to_le_bytes())
            }
            0xf2 if self.insert.command(data, now) => (),
            0x14 | 0x44 | 0x48 | 0x70 | 0x71 => return vec![],
            _ => {
                *self.stats.unknown.entry(cmd).or_default() += 1;
            }
        }
        result
    }
}
