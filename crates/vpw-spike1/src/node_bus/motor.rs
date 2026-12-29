//! Encoder motor loop at the LPC node firmware's 1280 Hz SysTick rate.
use super::Board;
const TICK: u64 = 781_250;

#[derive(Default, PartialEq)]
enum Motion {
    Stop,
    #[default]
    Idle,
    Seek(usize),
    Move,
    Hold,
    Settle(u16),
}

#[derive(Default)]
pub(super) struct Motor {
    pins: [u8; 5],
    sign: [i8; 2],
    speed: u8,
    least: u8,
    ramp: u8,
    settle: u16,
    status: u16,
    position: i16,
    target: i16,
    mid: i32,
    start: i32,
    flags: u8,
    duty: u8,
    acc: u32,
    step: u32,
    phase: u8,
    timeout: u16,
    left: u16,
    x: f64,
    counted: i16,
    limits: [f64; 2],
    last: [bool; 3],
    state: Motion,
    at: u64,
}

fn word(data: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([data[i], data[i + 1]])
}

impl Motor {
    pub fn new(at: u64, limits: [f64; 2]) -> Self {
        Self {
            at,
            limits,
            x: -0.5,
            ..Self::default()
        }
    }
    pub fn status(&self) -> [u8; 4] {
        let [lo, hi] = self.position.to_le_bytes();
        let [a, b] = self.status.to_le_bytes();
        [lo, hi, a, b]
    }
    fn encoder(&self) -> bool {
        self.pins[3] & self.pins[4] & 64 != 0
    }

    fn inputs(&self, board: &Board) -> [bool; 3] {
        let wires = !(board.closed ^ board.active_high);
        std::array::from_fn(|i| {
            let pin = self.pins[i];
            pin & 64 != 0 && (wires & (1 << (pin & 63)) != 0) == (pin & 128 != 0)
        })
    }
    fn switches(&self, board: &mut Board) {
        let mut set = |pin: u8, high: bool| {
            if pin & 64 != 0 {
                let position = pin & 63;
                board.set_switch(
                    position,
                    high == (board.active_high & (1 << position) != 0),
                    self.at,
                )
            }
        };
        let zone_high = (self.sign[0] < 0) == (self.pins[0] & 128 != 0);
        set(self.pins[0], (self.x < 0.0) == zone_high);
        if self.encoder() {
            let n = self.x.floor() as i32;
            set(self.pins[3], n & 2 != 0);
            set(self.pins[4], (n + 1) & 2 != 0);
        }
    }
    fn drive(&mut self, duty: u8, down: bool) {
        self.duty = duty;
        self.status = (self.status & !3) | u16::from(duty != 0) | (u16::from(down) << 1);
    }
    pub fn command(&mut self, board: &mut Board, cmd: u8, data: &[u8]) -> bool {
        match cmd {
            0x51 | 0x57 if data.len() >= 17 => {
                self.pins.copy_from_slice(&data[1..6]);
                self.sign = std::array::from_fn(|i| {
                    board
                        .directions
                        .get(&data[7 + i])
                        .copied()
                        .unwrap_or([-1, 1][i])
                });
                self.ramp = data[9];
                self.least = data[10];
                self.settle = word(data, 13);
                if cmd == 0x51 {
                    self.state = Motion::Stop
                }
                self.status = 0;
                self.counted = self.x.floor() as i16;
                self.switches(board);
                self.last = self.inputs(board);
            }
            0x53 | 0x54 if data.len() >= 5 => {
                let index = (cmd - 0x53) as usize;
                self.speed = data[1];
                self.status &= 0xfe3f;
                if self.inputs(board)[index] {
                    self.status |= 8 << index;
                    if index == 0 {
                        self.position = 0
                    }
                    return true;
                }
                self.state = Motion::Seek(index);
                self.timeout = word(data, 3);
                self.left = self.timeout;
                self.drive(self.speed, index == 0);
            }
            0x55 if data.len() >= 7 => {
                self.status &= 0xfe3f;
                if !self.encoder() {
                    self.status |= 0x100;
                    self.state = Motion::Stop;
                    return true;
                }
                if self.status & 8 == 0 {
                    return true;
                }
                self.target = word(data, 1) as i16;
                if self.position == self.target {
                    self.state = Motion::Stop;
                    return true;
                }
                self.phase = 0;
                self.start = i32::from(self.position);
                self.mid = (self.start + i32::from(self.target)) / 2;
                self.speed = data[3];
                self.flags = data[6];
                self.timeout = word(data, 4);
                self.left = self.timeout;
                self.acc = 0;
                self.step = if self.ramp == 0 {
                    self.acc = u32::from(self.speed) << 8;
                    0
                } else {
                    ((51200 / u32::from(self.ramp)) * u32::from(self.speed)) >> 12
                };
                self.state = Motion::Move;
            }
            0x56 => {
                self.state = Motion::Stop;
                self.status &= 0xfe3f;
            }
            _ => return false,
        }
        true
    }
    fn move_tick(&mut self, inputs: [bool; 3]) {
        self.status &= !4;
        let down = i32::from(self.target) < self.start;
        let limit = self.flags & 2 != 0 && inputs[usize::from(self.status & 2 == 0)];
        if limit || self.position == self.target {
            if limit {
                self.status |= 128
            }
            self.state = if !limit && self.flags & 1 != 0 {
                Motion::Hold
            } else {
                Motion::Stop
            };
            self.drive(0, false);
            return;
        }
        let pos = i32::from(self.position);
        let ahead = if down { pos > self.mid } else { pos < self.mid };
        let top = u32::from(self.speed) << 8;
        let least = u32::from(self.least) << 8;
        match self.phase {
            0 => {
                self.acc += self.step;
                if self.acc > top {
                    self.acc = top;
                    self.phase = 1;
                    self.mid = self.start + i32::from(self.target) - pos
                } else if !ahead {
                    self.phase = 2
                }
            }
            1 if !ahead => self.phase = 2,
            2 => {
                if self.acc > self.step {
                    self.acc -= self.step
                }
                if self.acc < least {
                    self.acc = least;
                    self.phase = 3
                }
            }
            _ => (),
        }
        self.drive((self.acc >> 8) as u8, down);
    }
    pub fn advance(&mut self, board: &mut Board, now: u64) {
        while self.at + TICK <= now {
            let inputs = self.inputs(board);
            if self.state == Motion::Idle && self.duty == 0 && self.left == 0 {
                self.last = inputs;
                self.at += (now - self.at) / TICK * TICK;
                break;
            }
            self.at += TICK;
            let found = std::array::from_fn::<_, 3, _>(|i| inputs[i] && !self.last[i]);
            self.last = inputs;
            if found[2] {
                self.left = self.timeout
            } else if self.left != 0 {
                self.left -= 1;
                if self.left == 0 {
                    self.status |= 64;
                    self.state = Motion::Stop
                }
            }
            if self.encoder() && self.status & 8 != 0 {
                let count = self.x.floor() as i16;
                self.position = self.position.wrapping_add(count.wrapping_sub(self.counted));
                self.counted = count;
            }
            match self.state {
                Motion::Stop => {
                    self.drive(0, false);
                    self.status &= !4;
                    self.left = 0;
                    self.state = Motion::Idle
                }
                Motion::Seek(index) if found[index] => {
                    self.status |= 8 << index;
                    if index == 0 {
                        self.counted = self.x.floor() as i16;
                        self.position = 0
                    }
                    self.state = Motion::Settle(self.settle);
                }
                Motion::Move => self.move_tick(inputs),
                Motion::Hold => self.status |= 4,
                Motion::Settle(0) => self.state = Motion::Stop,
                Motion::Settle(left) => self.state = Motion::Settle(left - 1),
                _ => (),
            }
            if self.duty > 0 {
                let direction = self.sign[usize::from(self.status & 2 == 0)];
                self.x = (self.x
                    + f64::from(direction) * 50.0 * f64::from(self.duty) / 255.0 / 1280.0)
                    .clamp(self.limits[0], self.limits[1]);
                self.switches(board);
            }
        }
    }
}
