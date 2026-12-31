//! Personal records use the simulator's firmware decoder and single-player checks.
//! Only simulation ticks advance this clock. Loading, menus and pauses add no time.
use super::{GameMap, Sample, Session};
use crate::{Engine, controller::Machine};
use std::cell::RefCell;

#[derive(Debug, PartialEq)]
pub struct GameRecord {
    pub duration_ms: u32,
    pub score: Option<u64>,
    pub outcome: &'static str,
}

impl GameRecord {
    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({
            "durationMs": self.duration_ms,
            "score": self.score,
            "outcome": self.outcome
        })
    }
}

pub struct PlayHistory {
    map: Option<GameMap>,
    confirm_ms: u32,
    session: Session,
    elapsed_ms: u32,
    pending_start: Option<u32>,
    records: Vec<GameRecord>,
}

impl PlayHistory {
    pub fn new(set: Option<&str>) -> Self {
        Self {
            map: set.and_then(GameMap::for_set),
            confirm_ms: super::confirmation_delay_ms(super::is_t2(set)),
            session: Session::default(),
            elapsed_ms: 0,
            pending_start: None,
            records: vec![],
        }
    }

    pub(crate) fn press_start(&mut self) {
        self.session.start_pressed = true;
        self.pending_start = Some(self.elapsed_ms);
    }

    pub(crate) fn tick(&mut self, machine: &Machine, engine: &RefCell<Engine>, mid_y: f32) {
        self.elapsed_ms += 1;
        if !self.elapsed_ms.is_multiple_of(20) {
            return;
        }
        let upper_half = self.map.is_none() || machine.uses_spike1();
        let moving =
            engine.borrow().balls.iter().any(|b| {
                !b.locked && b.vel.length_squared() > 1. && (!upper_half || b.pos.y < mid_y)
            });
        match &self.map {
            Some(map) => {
                if let Some(sample) = map.sample(machine) {
                    self.observe(sample, moving);
                }
            }
            None => self.observe_unmapped(moving),
        }
    }

    fn observe_unmapped(&mut self, moving: bool) {
        // Without a map we cannot distinguish successive games or read a score.
        if moving && self.session.started_ms.is_none() {
            self.session.started_ms = self.pending_start.filter(|t| self.elapsed_ms - t < 120_000);
        }
    }

    fn observe(&mut self, sample: Sample, moving: bool) {
        self.session
            .observe(sample, self.elapsed_ms, moving, self.confirm_ms);
        if self.session.over_ms.is_some() {
            self.finish();
            self.session.saw_idle = true;
        }
    }

    fn finish(&mut self) {
        let session = std::mem::take(&mut self.session);
        self.pending_start = None;
        let Some(start) = session.started_ms else {
            return;
        };
        if self.map.is_some() && session.served.is_empty() {
            return;
        }
        let end = session.over_ms.unwrap_or(self.elapsed_ms);
        let outcome = if self.map.is_none() {
            "session"
        } else if session.over_ms.is_none() {
            "quit"
        } else {
            "finished"
        };
        self.records.push(GameRecord {
            duration_ms: end.saturating_sub(start).max(1),
            score: session.score.filter(|_| session.complete()),
            outcome,
        });
    }

    pub(crate) fn has_record(&self) -> bool {
        !self.records.is_empty()
    }

    pub(crate) fn take(&mut self, exiting: bool) -> Vec<GameRecord> {
        if exiting {
            self.finish();
        }
        std::mem::take(&mut self.records)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(ball: u8, score: u64) -> Sample {
        Sample {
            ball: Some(ball),
            total: Some(3),
            players: Some(1),
            extra: Some(0),
            score: Some(score),
            over: ball == 0,
        }
    }

    #[test]
    fn consecutive_games_use_their_own_scores_and_exclude_idle_ticks() {
        let mut history = PlayHistory::new(Some("T2_L8"));
        history.observe(sample(0, 999), false);
        for points in [50, 75] {
            history.elapsed_ms += 20_000;
            history.press_start();
            for ball in 1..=3 {
                history.observe(sample(ball, 10), true);
                history.elapsed_ms += 500;
            }
            history.observe(sample(0, points), false);
            assert_eq!(
                history.take(false),
                vec![GameRecord {
                    duration_ms: 1500,
                    score: Some(points),
                    outcome: "finished",
                }]
            );
            assert!(history.take(false).is_empty());
        }
        assert!(history.take(true).is_empty());
    }

    #[test]
    fn quit_and_unmapped_sessions_require_motion_and_never_award_points() {
        let mut history = PlayHistory::new(Some("f14_l1"));
        history.observe(sample(0, 900), false);
        history.press_start();
        history.observe(sample(1, 234), true);
        history.elapsed_ms = 2000;
        assert_eq!(
            history.take(true),
            vec![GameRecord {
                duration_ms: 2000,
                score: None,
                outcome: "quit",
            }]
        );
        let mut unknown = PlayHistory::new(None);
        unknown.observe_unmapped(true);
        assert!(unknown.take(true).is_empty());
        unknown.press_start();
        unknown.observe_unmapped(false);
        assert!(unknown.take(true).is_empty());
        unknown.press_start();
        unknown.elapsed_ms = 3000;
        unknown.observe_unmapped(true);
        assert_eq!(
            unknown.take(true),
            vec![GameRecord {
                duration_ms: 3000,
                score: None,
                outcome: "session",
            }]
        );
    }
}
