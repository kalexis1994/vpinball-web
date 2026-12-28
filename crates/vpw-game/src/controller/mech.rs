//! Script-defined linear, reversing, one-solenoid mechanisms. PinMAME
//! vpintf.c vp_setMechData and mech.c mech_update. Normal rate is 60 Hz.
use super::Hardware;

#[derive(Default)]
pub(super) struct Mechanisms {
    pending: Vec<i32>,
    active: [Option<Motor>; 5],
    phase: f64,
}

struct Motor {
    nonlinear: bool,
    coil: u8,
    length: i64,
    steps: i64,
    phase: i64,
    position: i32,
    speed: i32,
    switches: Vec<(i32, i32, i32)>,
}

impl Motor {
    fn configured(data: &[i32]) -> Option<Self> {
        let field = |i: usize| data.get(i).copied().unwrap_or(0);
        // MECH_ONESOL | MECH_REVERSE (linear or nonlinear) with default
        // acceleration and return time. Ignore other types as a unit.
        if !(1..=32).contains(&field(1))
            || field(2) != 0
            || field(3) <= 0
            || field(4) <= 0
            || !matches!(field(5), 4 | 5)
            || !(0..=1).contains(&field(6))
            || !(0..=1).contains(&field(7))
            || field(8) != 0
        {
            return None;
        }
        let mut switches = Vec::new();
        for i in (10..=200).step_by(10) {
            if field(i) == 0 {
                break;
            }
            if !(1..=128).contains(&field(i)) || field(i + 1) < 0 || field(i + 3) != 0 {
                return None;
            }
            switches.push((field(i), field(i + 1), field(i + 2)));
        }
        Some(Self {
            nonlinear: field(5) == 5,
            coil: field(1) as u8,
            length: field(3).into(),
            steps: field(4).into(),
            phase: 0,
            position: -1,
            speed: 0,
            switches,
        })
    }

    fn tick(&mut self, powered: bool, mut set: impl FnMut(i32, bool)) {
        self.speed = i32::from(powered);
        if !powered && self.position >= 0 {
            return;
        }
        // At full speed the shaft advances one unit per frame. The arm
        // reverses at the far end while the shaft keeps turning forward.
        self.phase = (self.phase + i64::from(self.speed)) % (self.length * 2);
        // PinMAME mech.c quantizes the linkage to MECH_STEP before
        // converting to the position used by its limit switches.
        self.position = if self.nonlinear {
            let angle = self.phase as f64 * std::f64::consts::PI / self.length as f64;
            let travel = (self.length as f64 * 60.0 * (1.0 - angle.cos()) / 2.0) as i64;
            (i128::from(travel) * i128::from(self.steps) / i128::from(self.length) / 60) as i32
        } else {
            let travel = self.phase.min(self.length * 2 - self.phase);
            (travel * self.steps / self.length) as i32
        };
        for &(number, _, _) in &self.switches {
            set(number, false);
        }
        for &(number, lo, hi) in &self.switches {
            if (lo..=hi).contains(&self.position) {
                set(number, true);
            }
        }
    }
}

impl Mechanisms {
    pub(super) fn write(&mut self, index: i32, value: i32) {
        if index == 0 {
            let data = std::mem::take(&mut self.pending);
            if (1..=5).contains(&value) {
                self.active[value as usize - 1] = Motor::configured(&data);
            }
        } else if (1..=203).contains(&index) {
            if self.pending.is_empty() {
                self.pending.resize(204, 0);
            }
            self.pending[index as usize] = value;
        }
    }

    pub(super) fn read(&self, number: i32) -> i32 {
        let Some(i) = number.unsigned_abs().checked_sub(1) else {
            return 0;
        };
        let Some(Some(m)) = self.active.get(i as usize) else {
            return 0;
        };
        if number < 0 { m.speed } else { m.position }
    }

    pub(super) fn advance(&mut self, board: &mut Hardware, seconds: f64) {
        // Preserve the board's original 1 ms slices. Splitting an individual
        // slice at a fractional motor frame loses CPU cycles to truncation.
        if self.active.iter().all(Option::is_none) {
            board.run_seconds(seconds);
            return;
        }
        let mut remaining = seconds;
        while remaining > 0.0 {
            let slice = remaining.min(0.001);
            board.run_seconds(slice);
            remaining -= slice;
            self.phase += slice * 60.0;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
                for m in self.active.iter_mut().flatten() {
                    m.tick(board.solenoid_fired(m.coil), |n, on| {
                        board.set_switch(n, on);
                    });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Mechanisms;

    #[test]
    fn one_coil_reverses_and_reports_both_passes_over_the_mark() {
        let mut mechs = Mechanisms::default();
        for (field, value) in [
            (1, 11),
            (3, 170),
            (4, 42),
            (5, 4),
            (10, 32),
            (11, 26),
            (12, 26),
            (20, 33),
            (0, 1),
        ] {
            mechs.write(field, value);
        }
        let mut sw = [false; 34];
        let mut marks = 0;
        for frame in 0..=340 {
            let prior = sw[32];
            mechs.active[0]
                .as_mut()
                .unwrap()
                .tick(frame != 0, |n, v| sw[n as usize] = v);
            let pos = frame.min(340 - frame) * 42 / 170;
            assert_eq!(mechs.read(1), pos);
            assert_eq!(mechs.read(-1), i32::from(frame != 0));
            assert_eq!(sw[32], pos == 26);
            assert_eq!(sw[33], pos == 0);
            marks += i32::from(sw[32] && !prior);
        }
        assert_eq!(marks, 2);
        mechs.active[0]
            .as_mut()
            .unwrap()
            .tick(false, |_, _| panic!("stationary"));
        assert_eq!(mechs.read(-1), 0);
    }

    #[test]
    fn nonlinear_linkage_operates_both_thing_limit_switches() {
        let mut mechs = Mechanisms::default();
        for (n, v) in [
            (1, 25),
            (3, 175),
            (4, 60),
            (5, 5),
            (10, 85),
            (11, 59),
            (12, 60),
            (20, 84),
            (21, 0),
            (22, 1),
            (0, 1),
        ] {
            mechs.write(n, v);
        }
        let mut sw = [false; 86];
        for frame in 0..=350 {
            mechs.active[0]
                .as_mut()
                .unwrap()
                .tick(frame != 0, |n, v| sw[n as usize] = v);
            if matches!(frame, 0 | 10 | 350) {
                assert!(sw[84] && !sw[85]);
            }
            if frame == 175 {
                assert!(sw[85] && !sw[84]);
            }
            if frame == 90 {
                assert!(!sw[85] && !sw[84]);
            }
        }
    }

    #[test]
    fn incomplete_and_unsupported_configs_do_not_drive_switches() {
        let mut mechs = Mechanisms::default();
        for (field, value) in [
            (1, 11),
            (3, 170),
            (4, 42),
            (5, 1),
            (0, 1),
            (5, 4),
            (0, 2),
            (0, -1),
            (i32::MAX, 1),
        ] {
            mechs.write(field, value);
        }
        assert!(mechs.active.iter().all(Option::is_none));
        assert_eq!(mechs.read(i32::MIN), 0);
    }
}
