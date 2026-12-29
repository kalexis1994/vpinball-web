//! Node-local drivers run at 1 kHz and can react without a CPU round trip.
const MS: u64 = 1_000_000;
fn duration(bytes: &[u8], at: usize) -> u64 {
    u64::from(u16::from_le_bytes([bytes[at], bytes[at + 1]])) * MS
}

#[derive(Default, Clone, Copy)]
struct Pulse {
    power: [u8; 2],
    duration: [u64; 2],
}
impl Pulse {
    fn decode(data: &[u8]) -> Self {
        Self {
            power: [data[1], data[4]],
            duration: [duration(data, 2), duration(data, 5)],
        }
    }
}

#[derive(Default)]
struct Reflex {
    triggers: [u8; 3],
    end_of_stroke: u8,
    pulse: Pulse,
    holdoff: u64,
    active: bool,
}

fn active(id: u8, switches: u64) -> bool {
    id & 0x40 != 0 && (switches & (1 << (id & 63)) != 0) != (id & 128 != 0)
}
impl Reflex {
    fn triggered(&self, switches: u64) -> bool {
        self.triggers.iter().any(|&id| active(id, switches))
    }
}

#[derive(Default)]
pub(super) struct Coil {
    reflex: Reflex,
    holdoff_until: u64,
    power: [u8; 2],
    ends: [u64; 2],
    holding: bool,
    diagnostic: bool,
    peak: u8,
}
impl Coil {
    pub fn armed(&self) -> bool {
        self.reflex.pulse.power != [0; 2] && self.reflex.triggers.iter().any(|id| id & 64 != 0)
    }
    fn configure(&mut self, data: &[u8], switches: u64) -> bool {
        let (start, count) = match data.len() {
            23 => (17, 1),
            28 => (17, 2),
            34 => (19, 3),
            43 => (21, 3),
            _ => return false,
        };
        let mut triggers = [0; 3];
        triggers[..count].copy_from_slice(&data[start..start + count]);
        self.reflex = Reflex {
            triggers,
            end_of_stroke: data[start + count],
            pulse: Pulse::decode(data),
            holdoff: duration(data, 11),
            active: false,
        };
        self.reflex.active = self.reflex.triggered(switches);
        if triggers.iter().all(|v| v & 64 == 0) {
            self.holding = false
        }
        true
    }

    fn fire(&mut self, data: &[u8], now: u64, enabled: bool) -> bool {
        let pulse = match data.len() {
            1 if self.reflex.pulse.duration[0] > 0 => self.reflex.pulse,
            9.. => Pulse::decode(data),
            _ => return false,
        };
        let [first, second] = pulse.duration;
        self.ends = [now + first, now + first + second];
        self.power = pulse.power;
        self.holding = false;
        let active_ns: u64 = (0..2)
            .filter(|&i| pulse.power[i] > 0)
            .map(|i| pulse.duration[i])
            .sum();
        self.diagnostic = active_ns < 4 * MS;
        if enabled && !self.diagnostic {
            self.peak =
                self.peak
                    .max(pulse.power[0])
                    .max(if second > 0 { pulse.power[1] } else { 0 });
        }
        true
    }

    pub fn switch_changed(&mut self, switches: u64, now: u64, enabled: bool) {
        let triggered = self.reflex.triggered(switches);
        if triggered && !self.reflex.active && now >= self.holdoff_until {
            self.power = self.reflex.pulse.power;
            self.ends = [now + self.reflex.pulse.duration[0], 0];
            self.holdoff_until = self.ends[0] + self.reflex.holdoff;
            self.holding = self.power[1] != 0;
            self.diagnostic = false;
            if enabled {
                self.peak = self.peak.max(self.power[0]);
            }
        } else if !triggered && self.reflex.active && self.holding {
            self.holding = false;
            self.ends[0] = self.ends[0].min(now);
        }
        if self.holding && active(self.reflex.end_of_stroke, switches) {
            self.ends[0] = self.ends[0].min(now)
        }
        self.reflex.active = triggered;
    }

    pub fn output(&mut self, now: u64, enabled: bool) -> u8 {
        let peak = std::mem::take(&mut self.peak);
        if !enabled || self.diagnostic {
            return peak;
        }
        let level = if now < self.ends[0] {
            self.power[0]
        } else if self.holding || now < self.ends[1] {
            self.power[1]
        } else {
            0
        };
        peak.max(level)
    }
}

impl super::Board {
    pub fn driver(&mut self, cmd: u8, data: &[u8], now: u64) -> bool {
        let Some(&index) = data.first() else {
            return false;
        };
        let Some(coil) = self.coils.get_mut(index as usize) else {
            return false;
        };
        if cmd == 0x40 {
            coil.fire(data, now, self.coil_mask & (1 << index) == 0)
        } else {
            coil.configure(data, self.closed)
        }
    }
    pub fn set_switch(&mut self, position: u8, closed: bool, now: u64) {
        let bit = 1u64 << position;
        if (self.closed & bit != 0) == closed {
            return;
        }
        self.closed ^= bit;
        self.changed |= bit;
        for (i, coil) in self.coils.iter_mut().enumerate() {
            coil.switch_changed(self.closed, now, self.coil_mask & (1 << i) == 0);
        }
    }
}
