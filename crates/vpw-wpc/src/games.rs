//! Per-board wiring from PinMAME's sims/wpc/full game definitions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Board {
    Dmd,
    Fliptronics,
    Security,
    Wpc95,
}

pub struct Game {
    pub set: &'static str,
    pub image: &'static str,
    pub board: Board,
    pub inverted_columns: &'static [(u8, u8)],
    pub(crate) serial: Option<&'static [u8; 20]>,
}

pub fn find(set: &str) -> Option<Game> {
    use Board::*;
    let games = [
        Game {
            set: "t2_l8",
            image: "t2_l8.rom",
            board: Dmd,
            inverted_columns: &[(3, 2)],
            serial: None,
        },
        Game {
            set: "taf_l7",
            image: "addam_l7.rom",
            board: Fliptronics,
            inverted_columns: &[(5, 0x7c), (8, 0x18)],
            serial: None,
        },
        Game {
            set: "tz_94h",
            image: "tz_94h.rom",
            board: Fliptronics,
            inverted_columns: &[(7, 0x3f), (8, 0x7f)],
            serial: None,
        },
        theatre_of_magic("tom_13", "tom1_3x.rom"),
        theatre_of_magic("tom_14hb", "1_40hb.u6"),
        Game {
            set: "afm_113b",
            image: "afm_113b.bin",
            board: Wpc95,
            inverted_columns: &[(3, 0x7f)],
            serial: Some(b"541 123456 12345 123"),
        },
        Game {
            set: "mm_109b",
            image: "mm_109b.bin",
            board: Wpc95,
            inverted_columns: &[(3, 0x7f), (4, 1)],
            serial: Some(b"559 123456 12345 123"),
        },
    ];
    games
        .into_iter()
        .find(|game| set.eq_ignore_ascii_case(game.set))
}

fn theatre_of_magic(set: &'static str, image: &'static str) -> Game {
    Game {
        set,
        image,
        board: Board::Security,
        inverted_columns: &[(3, 0x3f), (5, 0xf0)],
        serial: Some(b"539 123456 12345 124"),
    }
}

impl Game {
    /// Only compensate revisions measured at factory volume.
    fn dcs_playback_gain(&self) -> Option<f32> {
        match self.set {
            "afm_113b" | "tom_13" => Some(8.0),
            "mm_109b" => Some(7.0),
            _ => None,
        }
    }

    // PinMAME's init_afm and init_mm expose the ROM's flipper enable
    // flag as virtual solenoid 31. Other sets retain the GI relay mapping.
    fn fast_flip_address(&self) -> Option<usize> {
        match self.set {
            "afm_113b" => Some(0x80),
            "mm_109b" => Some(0x81),
            _ => None,
        }
    }

    pub fn boot(&self, image: &[u8], saved: Option<&[u8]>) -> Result<Box<crate::Wpc>, String> {
        self.boot_with_sound(image, saved, None)
    }

    pub fn boot_with_sound(
        &self,
        image: &[u8],
        saved: Option<&[u8]>,
        sound: Option<Box<crate::dcs::Dcs>>,
    ) -> Result<Box<crate::Wpc>, String> {
        self.boot_machine(image, saved, sound, None)
    }

    pub fn boot_with_images(
        &self,
        image: &[u8],
        saved: Option<&[u8]>,
        images: Vec<(String, Vec<u8>)>,
        rate: u32,
    ) -> Result<Box<crate::Wpc>, String> {
        match self.board {
            Board::Dmd | Board::Fliptronics => {
                let sound = crate::wpcs::Wpcs::from_images(self.set, &images, rate)?;
                self.boot_machine(image, saved, None, sound)
            }
            Board::Security | Board::Wpc95 => {
                let mut sound = crate::dcs::Dcs::from_images(self.set, images)?;
                if let (Some(board), Some(gain)) = (&mut sound, self.dcs_playback_gain()) {
                    board.set_playback_gain(gain);
                }
                self.boot_with_sound(image, saved, sound)
            }
        }
    }

    fn boot_machine(
        &self,
        image: &[u8],
        saved: Option<&[u8]>,
        sound: Option<Box<crate::dcs::Dcs>>,
        wpcs: Option<Box<crate::wpcs::Wpcs>>,
    ) -> Result<Box<crate::Wpc>, String> {
        let size = if self.board == Board::Wpc95 {
            0x100000
        } else {
            0x80000
        };
        if image.len() != size {
            return Err(format!("invalid size for {}", self.image));
        }
        let mut machine = Box::new(crate::Wpc::new());
        machine.load_rom(image).map_err(|e| e.to_string())?;
        machine.bus.asic.configure(self);
        machine.bus.asic.dcs = sound;
        machine.bus.asic.wpcs = wpcs;
        machine.bus.fast_flip_address = self.fast_flip_address();
        if let Some(saved) = saved {
            if saved.len() != machine.bus.nvram().len() {
                return Err(format!("invalid {} NVRAM size", self.set));
            }
            machine.bus.nvram_mut().copy_from_slice(saved);
        } else {
            // The firmware writes factory settings on its first power cycle.
            machine.bus.nvram_mut().fill(0xff);
            machine.reset();
            machine.run_seconds(if self.serial.is_some() { 12.0 } else { 5.0 });
        }
        machine.reset();
        for &(column, mask) in self.inverted_columns {
            for bit in 0..8 {
                if mask & (1 << bit) != 0 {
                    machine.bus.asic.set_normally_closed(column * 10 + bit + 1);
                }
            }
        }
        if self.board == Board::Dmd {
            machine.bus.asic.set_flipper_matrix(12, 11);
        }
        Ok(machine)
    }
}

#[test]
fn dcs_playback_gain_only_applies_to_measured_revisions() {
    assert_eq!(find("MM_109B").unwrap().dcs_playback_gain(), Some(7.0));
    assert_eq!(find("afm_113b").unwrap().dcs_playback_gain(), Some(8.0));
    assert_eq!(find("tom_13").unwrap().dcs_playback_gain(), Some(8.0));
    assert_eq!(find("tom_14hb").unwrap().dcs_playback_gain(), None);
}
