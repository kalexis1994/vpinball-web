//! Node-local stepper commands and home switch feedback.
use super::NodeBus;

pub(super) struct Stepper {
    steps: u16,
    home_pin: Option<u8>,
    from: u16,
    target: u16,
    backward: bool,
    start_ns: u64,
    end_ns: u64,
    step_ns: u64,
}

impl Default for Stepper {
    fn default() -> Self {
        Self {
            steps: 200,
            home_pin: None,
            from: 0,
            target: 0,
            backward: false,
            start_ns: 0,
            end_ns: 0,
            step_ns: 1_000_000,
        }
    }
}

impl Stepper {
    pub(super) fn position(&self, now: u64) -> u16 {
        if now >= self.end_ns {
            return self.target;
        }
        let done = (now.saturating_sub(self.start_ns) / self.step_ns) as u16;
        let offset = if self.backward {
            self.steps - done % self.steps
        } else {
            done
        };
        (self.from + offset) % self.steps
    }

    fn start(&mut self, raw: u16, ms: u8, now: u64) {
        self.from = self.position(now) % self.steps;
        self.backward = raw & 0x8000 != 0;
        let goal = raw & 0x7fff;
        self.target = goal % self.steps;
        let mut distance = if self.backward {
            self.from + self.steps - self.target
        } else {
            self.target + self.steps - self.from
        } % self.steps;
        // A request for the current position one turn ahead is a homing sweep.
        if distance == 0 && goal >= self.steps {
            distance = self.steps;
        }
        self.step_ns = u64::from(ms.max(1)) * 1_000_000;
        self.start_ns = now;
        self.end_ns = now.saturating_add(u64::from(distance) * self.step_ns);
    }
}

impl NodeBus {
    pub(super) fn stepper_command(
        &mut self,
        node: u8,
        cmd: u8,
        data: &[u8],
        reply: u8,
        now: u64,
    ) -> Vec<u8> {
        match (cmd, data) {
            (0x32, &[id, steps, _, _, _, home, ..]) if id < 5 => {
                let motor = self.steppers.entry((node, id)).or_default();
                if steps != 0 {
                    motor.steps = steps.into();
                }
                motor.home_pin = (home < 64).then_some(home);
            }
            (0x31, &[id, lo, hi, ms, ..]) if id < 5 => {
                self.steppers.entry((node, id)).or_default().start(
                    u16::from_le_bytes([lo, hi]),
                    ms,
                    now,
                );
            }
            (0x34, _) => {
                // Early SDKs put the motor index in the reply length byte.
                let id = data.first().copied().unwrap_or(reply) & 7;
                if data.get(1) != Some(&0) {
                    self.steppers
                        .entry((node, id))
                        .or_default()
                        .start(0, 6, now);
                    return vec![0; reply.saturating_sub(2) as usize];
                }
            }
            (0x38..=0x3c, _) if reply == 7 => {
                let mut status = vec![0; 5];
                if let Some(motor) = self.steppers.get(&(node, cmd - 0x38)) {
                    status[..2].copy_from_slice(&motor.position(now).to_le_bytes());
                    status[2..4].copy_from_slice(&motor.target.to_le_bytes());
                    status[4] = if now < motor.end_ns { 2 } else { 4 };
                }
                return status;
            }
            _ => self.stats.rejected += 1,
        }
        vec![]
    }

    pub(super) fn update_stepper_inputs(&mut self, now: u64) {
        for (&(node, _), motor) in &self.steppers {
            if let Some(pin) = motor.home_pin {
                let step = motor.position(now);
                let home = step < 2 || step + 2 > motor.steps;
                self.boards
                    .entry(node)
                    .or_default()
                    .set_switch(pin, home, now);
            }
        }
    }
}
