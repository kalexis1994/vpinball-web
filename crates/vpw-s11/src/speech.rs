use vpw_audio::{Cvsd, Hc55536};

/// Standalone probes retain the floating-point decoder. The Williams XS
/// configuration uses HC55536 chips on both the MPU and the CS board.
pub enum SpeechDecoder {
    Analog(Cvsd),
    Hc55536(Hc55536),
}

impl SpeechDecoder {
    pub(crate) fn for_cabinet(xs: bool) -> Self {
        if xs {
            Self::Hc55536(Hc55536::default())
        } else {
            Self::Analog(Cvsd::new())
        }
    }

    pub fn clock(&mut self, bit: bool) -> f32 {
        match self {
            Self::Analog(chip) => chip.clock(bit),
            Self::Hc55536(chip) => chip.clock(bit),
        }
    }

    pub fn sample(&self) -> f32 {
        match self {
            Self::Analog(chip) => chip.sample(),
            Self::Hc55536(chip) => chip.sample(),
        }
    }

    pub fn reset(&mut self) {
        match self {
            Self::Analog(chip) => chip.reset(),
            Self::Hc55536(chip) => *chip = Hc55536::default(),
        }
    }
}
