//! Williams Sound Overlay Board. PinMAME s11.c routes the Widget CB2
//! strobe to either the CS board or five active-low auxiliary outputs.
use crate::bulb::{Drive, Filament};

/// Script numbering from core_getSol. Physical PWM slots start at 40.
pub const SOUND_OVERLAY_OUTPUTS: std::ops::RangeInclusive<u8> = 37..=41;

#[derive(Debug, Clone)]
pub(crate) struct SoundOverlay {
    previous_cb2: Option<bool>,
    held: u8,
    accumulated: u8,
    published: u8,
    flashers: [Filament; 3],
}

impl Default for SoundOverlay {
    fn default() -> Self {
        Self {
            previous_cb2: None,
            held: 0,
            accumulated: 0,
            published: 0,
            flashers: std::array::from_fn(|_| Filament::new(Drive::FLASHER)),
        }
    }
}

impl SoundOverlay {
    /// The latch always reaches the CS PIA. Only sound strobes reach CB1.
    pub fn route_strobe(
        &mut self,
        command: u8,
        high: bool,
        pulse: bool,
        driven: bool,
        cycle: u64,
    ) -> bool {
        let previous = self.previous_cb2;
        self.previous_cb2 = driven.then_some(high);
        if !driven || (!pulse && previous == Some(high)) {
            return false;
        }
        if command >= 0x20 {
            return true;
        }
        let next = !command & 0x1f;
        if (pulse || !high) && next != self.held {
            self.held = next;
            self.accumulated |= self.held;
            self.integrate(cycle as f32 / crate::CPU_CLOCK_HZ as f32);
        }
        false
    }

    pub fn refresh(&mut self) {
        self.published = self.accumulated;
        self.accumulated = self.held;
    }

    pub fn did_fire(&self, number: u8) -> bool {
        self.published & (1 << (number - SOUND_OVERLAY_OUTPUTS.start())) != 0
    }

    pub fn integrate(&mut self, now: f32) {
        for (bulb, bit) in self.flashers.iter_mut().zip([0, 2, 3]) {
            bulb.integrate(now, self.held & (1 << bit) != 0);
        }
    }

    pub fn level(&self, number: u8) -> Option<f32> {
        let index = match number {
            37 => 0,
            39 => 1,
            40 => 2,
            _ => return None, // Blower and wheel motors are digital.
        };
        Some(self.flashers[index].brightness())
    }
}

#[test]
fn only_driven_falling_edges_latch_the_active_low_outputs() {
    let mut overlay = SoundOverlay::default();
    assert!(!overlay.route_strobe(0, false, false, false, 0));
    assert!(!overlay.route_strobe(0, true, false, true, 1));
    overlay.refresh();
    for number in SOUND_OVERLAY_OUTPUTS {
        assert!(!overlay.did_fire(number));
    }

    assert!(!overlay.route_strobe(0x12, false, false, true, 2));
    assert!(!overlay.route_strobe(0x1f, false, false, true, 3));
    assert!(!overlay.route_strobe(0x1f, true, false, true, 4));
    overlay.integrate(0.05);
    for _ in 0..2 {
        overlay.refresh();
        for number in [37, 39, 40] {
            assert!(overlay.did_fire(number));
            assert!(overlay.level(number).unwrap() > 0.);
        }
        for number in [38, 41] {
            assert!(!overlay.did_fire(number));
            assert_eq!(overlay.level(number), None);
        }
    }
    assert!(overlay.route_strobe(0x20, false, false, true, 50001));
    assert!(overlay.route_strobe(0x20, true, false, true, 50002));
}
