//! Require the ROM's release coil followed by a new shooter-lane contact.
//! A captive ball or a ball moving inside the trough can also trigger motion.
use serde_json::{Value, json};

pub(super) struct Serve {
    release_coil: u8,
    pub(super) shooter_switch: u8,
    previous_contact: bool,
    release_ms: Option<u32>,
    pub(super) shooter_ms: Option<u32>,
    travel_ms: Option<u32>,
}

impl Serve {
    pub(super) fn for_rom(set: &str) -> Option<Self> {
        // PinMAME sims/wpc/full and the corresponding VPX switch handlers.
        let (release_coil, shooter_switch) = match set.to_ascii_lowercase().as_str() {
            "taf_l7" => (4, 27),
            "tz_94h" => (9, 27),
            "mm_109b" | "afm_113b" => (2, 18),
            "tom_13" | "tom_14hb" => (1, 15),
            "twenty4_150" => (1, 23),
            _ => return None,
        };
        Some(Self {
            release_coil,
            shooter_switch,
            previous_contact: false,
            release_ms: None,
            shooter_ms: None,
            travel_ms: None,
        })
    }

    pub(super) fn observe(&mut self, tick: u32, rising: u32, contact: bool) {
        if rising & (1 << (self.release_coil - 1)) != 0 {
            self.release_ms.get_or_insert(tick);
        }
        if contact && !self.previous_contact && self.release_ms.is_some() {
            self.shooter_ms.get_or_insert(tick);
        }
        self.previous_contact = contact;
    }

    pub(super) fn observe_travel(&mut self, tick: u32) {
        if self.shooter_ms.is_some() {
            self.travel_ms.get_or_insert(tick);
        }
    }

    pub(super) fn report(self) -> Value {
        json!({"coil": self.release_coil,"switch":self.shooter_switch,
            "release_ms":self.release_ms,"shooter_ms":self.shooter_ms,"upper_ms":self.travel_ms})
    }
}

#[test]
fn a_preloaded_switch_and_an_unrelated_coil_are_not_a_serve() {
    let mut serve = Serve::for_rom("TAF_L7").unwrap();
    serve.observe(1, 1, true);
    serve.observe(2, 8, true);
    serve.observe_travel(3);
    assert_eq!(serve.shooter_ms, None);
    serve.observe(4, 0, false);
    serve.observe(5, 0, true);
    assert_eq!(serve.shooter_ms, Some(5));
    assert_eq!(serve.travel_ms, None);
    serve.observe_travel(6);
    assert_eq!(serve.travel_ms, Some(6));
}
