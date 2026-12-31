//! Ranked play and headless verification share one clock and one input vocabulary.
use crate::Game;
use serde_json::{Value, json};

const FRAME_MS: u32 = 17;
const MAX_TICKS: u32 = 900_000;
const MAX_INPUTS: usize = 8192;

pub(super) fn cabinet_key(code: &str) -> bool {
    matches!(
        code,
        "Digit1"
            | "Digit5"
            | "KeyZ"
            | "KeyM"
            | "Space"
            | "ArrowLeft"
            | "ArrowRight"
            | "ArrowUp"
            | "ShiftLeft"
            | "ShiftRight"
    )
}

#[derive(Default)]
pub(super) struct Recording {
    tick: u32,
    end_tick: Option<u32>,
    events: Vec<Value>,
    sealed: bool,
}

impl Recording {
    pub fn push(&mut self, code: &str, value: Value) {
        if !self.sealed && self.end_tick.is_none() && self.events.len() <= MAX_INPUTS {
            self.events.push(json!([self.tick, code, value]));
        }
    }
}

impl Game {
    pub fn start_ranked(&mut self, seed: u32) {
        self.engine.borrow_mut().set_scatter_seed(seed);
        self.ranked = Some(Box::default());
        self.track_games();
    }

    pub fn is_ranked(&self) -> bool {
        self.ranked.is_some()
    }

    pub fn release_controls(&mut self) {
        if let Some(log) = &mut self.ranked {
            log.push("reset", Value::Null);
        }
        self.controls.release_all(&mut self.engine.borrow_mut());
    }

    /// Never let display refresh rate determine script timers or ROM sampling.
    pub fn ranked_step(&mut self) {
        self.step();
        let recording = self.ranked.as_mut().expect("ranked game");
        recording.tick += 1;
        // Polling the UI may happen hundreds of ticks after the ROM finishes.
        if recording.end_tick.is_none() && self.history.as_ref().is_some_and(|h| h.has_record()) {
            recording.end_tick = Some(recording.tick);
        }
        if recording.tick.is_multiple_of(FRAME_MS) {
            self.game_sync();
            self.controls.check_tilt(&mut self.engine.borrow_mut());
            let powered = self.machine().flippers_enabled();
            self.controls
                .set_flippers_powered(&mut self.engine.borrow_mut(), powered);
            self.new_frame();
        }
    }

    pub fn seal_replay(&mut self) -> Option<Value> {
        let log = self.ranked.as_mut()?;
        if log.sealed {
            return None;
        }
        log.sealed = true;
        let ticks = log.end_tick?;
        if ticks > MAX_TICKS || log.events.len() > MAX_INPUTS {
            return None;
        }
        Some(json!({"ticks":ticks,"events":std::mem::take(&mut log.events)}))
    }

    /// Only the first completed single-player game from a cold machine is eligible.
    /// The caller supplies neither an initial machine state nor a final score.
    pub fn replay_ranked(&mut self, replay: &Value) -> Option<crate::game_state::GameRecord> {
        let ticks = u32::try_from(replay["ticks"].as_u64()?).ok()?;
        let events = replay["events"].as_array()?;
        if !self.is_ranked()
            || !(1..=MAX_TICKS).contains(&ticks)
            || events.is_empty()
            || events.len() > MAX_INPUTS
        {
            return None;
        }
        let mut next = 0;
        for tick in 0..ticks {
            while let Some(event) = events.get(next) {
                let when = event[0].as_u64()?;
                if when < u64::from(tick) || when > u64::from(ticks) {
                    return None;
                }
                if when != u64::from(tick) {
                    break;
                }
                match event[1].as_str()? {
                    "pull" => {
                        let amount = event[2].as_f64()?;
                        if !(0.0..=1.0).contains(&amount) {
                            return None;
                        }
                        self.hold_plunger(amount as f32);
                    }
                    "release" if event[2].is_null() => self.let_go_of_plunger(),
                    "reset" if event[2].is_null() => self.release_controls(),
                    key if cabinet_key(key) => {
                        self.key(key, event[2].as_bool()?);
                    }
                    _ => return None,
                }
                next += 1;
            }
            self.ranked_step();
            if (tick + 1).is_multiple_of(FRAME_MS) {
                self.take_sounds();
                self.take_messages();
            }
            if (tick + 1).is_multiple_of(20)
                && let Some(game) = self.take_games(false).into_iter().next()
            {
                return game.score.map(|_| game);
            }
        }
        None
    }
}
