//! Bridge between the table clock and the user-mode SPIKE 1 board.
use std::io::Cursor;
use vpw_spike1::{Firmware, Game, Process, Stop};

pub(super) struct Board {
    pub game: Game,
    pub process: Process<'static>,
    pub stopped: Option<Stop>,
    pub samples: u64,
    fractional_cycles: f64,
    levels: [u8; 73],
    hold_until: [u64; 73],
    cycles: u64,
    audio_phase: u64,
    previous: [f32; 2],
}

impl Board {
    pub fn open(game: Game, archive: Vec<u8>) -> Result<Self, String> {
        let process = Firmware::open(game, Cursor::new(archive))?.into_process()?;
        if process.node_addresses().is_empty() {
            return Err("Missing SPIKE 1 board table".into());
        }
        Ok(Self {
            game,
            process,
            stopped: None,
            samples: 0,
            fractional_cycles: 0.0,
            levels: [0; 73],
            hold_until: [0; 73],
            cycles: 0,
            audio_phase: 0,
            previous: [0.; 2],
        })
    }
    pub fn advance(&mut self, seconds: f64) {
        if self.stopped.is_some() || !seconds.is_finite() || seconds <= 0.0 {
            return;
        }
        let cycles = self.fractional_cycles + seconds * 400_000_000.0;
        self.fractional_cycles = cycles.fract();
        let mut left = cycles as u64;
        while left > 0 {
            let budget = left.min(400_000) as u32;
            let reason = self.process.run(budget);
            if reason != Stop::Budget {
                self.stopped = Some(reason);
                log::error!(
                    "SPIKE 1 {} stopped at {:?} after {} instructions",
                    self.game.set,
                    reason,
                    self.process.instructions()
                );
                self.levels.fill(0);
                return;
            }
            left -= u64::from(budget);
            self.cycles += u64::from(budget);
            // Keep a short pulse visible through the table's next solenoid poll.
            for (i, level) in self.process.take_solenoids().into_iter().enumerate() {
                if level != 0 && self.levels[i] == 0 {
                    self.hold_until[i] = self.cycles + 400_000_000 / 60
                }
                if level != 0 || self.cycles > self.hold_until[i] {
                    self.levels[i] = level
                }
            }
        }
    }
    pub fn level(&self, n: u8) -> u8 {
        self.levels.get(n as usize).copied().unwrap_or(0)
    }
    pub fn switch(&self, n: i32) -> bool {
        u16::try_from(n).is_ok_and(|id| self.process.switch_closed(id))
    }
    pub fn set(&mut self, n: i32, closed: bool) -> bool {
        u16::try_from(n).is_ok_and(|id| self.process.set_switch(id, closed))
    }
    pub fn lamp(&self, n: u8) -> u8 {
        self.process.lamp_level(n.into())
    }
    pub fn stereo(&mut self, rate: u32) -> Vec<[f32; 2]> {
        let source = u64::from(self.process.sample_rate_hz());
        let mut frames = Vec::new();
        for input in self.process.drain_audio() {
            self.samples += 1;
            let next = input.map(|sample| f32::from(sample) / 32768.0);
            self.audio_phase += u64::from(rate);
            while self.audio_phase >= source {
                self.audio_phase -= source;
                let t = 1.0 - self.audio_phase as f32 / rate as f32;
                frames.push(std::array::from_fn(|ch| {
                    self.previous[ch] + (next[ch] - self.previous[ch]) * t
                }));
            }
            self.previous = next;
        }
        frames
    }
}
