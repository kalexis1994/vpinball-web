//! Verify a single-player session from firmware state and live ball motion.
mod fields;
mod history;
pub use history::{GameRecord, PlayHistory};
#[cfg(test)]
mod tests;

use crate::controller::Machine;
use fields::{GameMap, Sample};
use serde_json::{Value, json};

#[derive(Default)]
struct Session {
    saw_idle: bool,
    start_pressed: bool,
    started_ms: Option<u32>,
    pending_over_ms: Option<u32>,
    over_ms: Option<u32>,
    total: u8,
    current: u8,
    extra: Option<u8>,
    score: Option<u64>,
    served: Vec<u8>,
    first_motion_ms: Vec<u32>,
    inconsistent: bool,
    multiple_players: bool,
}

impl Session {
    fn observe(&mut self, sample: Sample, ms: u32, moving: bool, confirm_ms: u32) {
        if self.over_ms.is_some() {
            return;
        }
        if self.started_ms.is_none() {
            if sample.over {
                self.saw_idle = true;
                return;
            }
            let Some(total @ 1..=9) = sample.total else {
                return;
            };
            if !self.saw_idle
                || !self.start_pressed
                || sample.players != Some(1)
                || sample.ball != Some(1)
            {
                return;
            }
            self.total = total;
            self.started_ms = Some(ms);
        }

        if sample.over {
            // Some boards clear the player count and ball number immediately.
            // Read the final score directly, never carry a stale score through.
            let since = *self.pending_over_ms.get_or_insert(ms);
            if ms - since >= confirm_ms {
                self.over_ms = Some(since);
                self.score = sample.score;
                self.extra = sample.extra;
            }
            return;
        }
        self.pending_over_ms = None;
        // Gottlieb briefly increments the player counter before Game Over.
        let multiple = matches!(sample.players, Some(2..=4));
        self.inconsistent |= multiple && self.multiple_players;
        self.multiple_players = multiple;
        if sample.players != Some(1) {
            return;
        }
        let Some(ball) = sample.ball.filter(|b| (1..=self.total).contains(b)) else {
            return;
        };
        self.inconsistent |=
            ball < self.current || ball > self.current + 1 || sample.total != Some(self.total);
        self.current = ball;
        self.extra = sample.extra;
        self.score = sample.score;
        if moving && self.served.last().copied().unwrap_or(0) < ball {
            self.served.push(ball);
            self.first_motion_ms.push(ms);
        }
    }

    fn complete(&self) -> bool {
        self.over_ms.is_some()
            && !self.inconsistent
            && self.score.is_some_and(|v| v > 0)
            && self.served.iter().copied().eq(1..=self.total)
    }

    fn remaining(&self) -> Option<u8> {
        self.started_ms.map(|_| {
            if self.over_ms.is_some() {
                0
            } else {
                self.total - self.current
            }
        })
    }
}

// Terminator 2 exposes its final result on the exact Game Over tick.
fn is_t2(set: Option<&str>) -> bool {
    set.is_some_and(|name| name.eq_ignore_ascii_case("t2_l8"))
}

fn confirmation_delay_ms(is_t2: bool) -> u32 {
    if is_t2 { 0 } else { 200 }
}

pub struct Monitor {
    map: Option<GameMap>,
    session: Session,
    pub is_t2: bool,
    pub credit: bool,
}

impl Monitor {
    pub fn new(set: Option<&str>) -> Self {
        Self {
            map: set.and_then(GameMap::for_set),
            session: Session::default(),
            is_t2: is_t2(set),
            credit: false,
        }
    }

    pub fn press_start(&mut self) {
        self.session.start_pressed = true;
    }

    pub fn observe(&mut self, machine: &Machine, ms: u32, moving: bool) {
        let Some(sample) = self.map.as_ref().and_then(|map| map.sample(machine)) else {
            return;
        };
        // Keep T2 L-8's credit gate and exact end tick for existing replays.
        if self.is_t2 {
            self.credit |= sample.over && matches!(machine.ram_byte(7315), Some(1..=10));
            if !self.credit {
                return;
            }
        }
        self.session
            .observe(sample, ms, moving, confirmation_delay_ms(self.is_t2));
    }

    pub fn started(&self) -> bool {
        self.session.started_ms.is_some()
    }

    pub fn finished(&self) -> bool {
        self.session.over_ms.is_some()
    }

    pub fn complete(&self) -> bool {
        self.session.complete() && (!self.is_t2 || self.credit && self.session.total == 3)
    }

    pub fn report(&self) -> Value {
        let Some(map) = &self.map else {
            return Value::Null;
        };
        let s = &self.session;
        json!({
            "platform":map.platform, "started_ms":s.started_ms, "over_ms":s.over_ms,
            "balls_per_game":self.started().then_some(s.total),
            "current_ball":self.started().then_some(s.current), "remaining":s.remaining(),
            "extra_balls":s.extra, "score":s.score, "served":s.served,
            "first_motion_ms":s.first_motion_ms, "inconsistent":s.inconsistent
        })
    }

    pub fn t2_report(&self) -> Option<Value> {
        self.is_t2.then(|| {
            json!({
                "credit":self.credit, "started":self.started(), "served":self.session.served,
                "over":self.finished(), "score":self.session.score.filter(|_| self.finished())
            })
        })
    }
}
