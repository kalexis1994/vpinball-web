//! HC55536 integer decoder, following PinMAME hc55516.c process_bit_HC555XX.
//! One clock yields the decayed estimate before charging for the next bit.

#[derive(Clone, Debug)]
pub struct Hc55536 {
    history: u8,
    syllabic: u16,
    estimate: i16,
    output: i16,
}

impl Default for Hc55536 {
    fn default() -> Self {
        Self {
            history: 0,
            syllabic: 0x3f,
            estimate: 0,
            output: 0,
        }
    }
}

impl Hc55536 {
    pub fn clock(&mut self, bit: bool) -> f32 {
        self.history = (self.history << 1 | u8::from(bit)) & 7;
        // The 12-bit register wraps. Non-coincident bits subtract 63.
        self.syllabic += (!self.syllabic & 0xfc0) >> 6;
        if !matches!(self.history, 0 | 7) {
            self.syllabic += 0xfc1;
        }
        self.syllabic &= 0xfff;

        // Arithmetic shift rounds negative estimates down, as on the chip.
        self.estimate -= self.estimate >> 4;
        self.output = (self.estimate << 6) | ((self.estimate + 512) >> 4);
        let step = (self.syllabic >> 6).max(2) as i16;
        let delta = if bit { -step } else { step };
        self.estimate = (self.estimate + delta).clamp(-512, 511);
        self.sample()
    }

    pub fn sample(&self) -> f32 {
        f32::from(self.output) / 32768.
    }
}

#[cfg(test)]
mod tests {
    use super::Hc55536;

    #[test]
    fn matches_pinmame_integer_samples_before_each_charge() {
        // Coincidence, alternating digits and a change of sign.
        let bits = b"0000000000000000111101010101010111111111";
        let expected = [
            32, 160, 288, 480, 736, 992, 1313, 1697, 2082, 2530, 2978, 3427, 3875, 4388, 4900,
            5477, 5989, 4836, 3747, 2658, 1569, 2402, 1377, 2210, 1185, 1953, 992, 1825, 928, 1697,
            864, 1633, 800, 32, -737, -1506, -2275, -3043, -3812, -4581,
        ];
        let mut chip = Hc55536::default();
        assert_eq!(bits.len(), expected.len());
        for (&digit, sample) in bits.iter().zip(expected) {
            assert_eq!(chip.clock(digit == b'1') * 32768., sample as f32);
        }
    }

    #[test]
    fn long_runs_clamp_the_signed_ten_bit_integrator() {
        let mut chip = Hc55536::default();
        for (bit, limit) in [(true, -512), (false, 511)] {
            for _ in 0..512 {
                chip.clock(bit);
            }
            assert_eq!(chip.estimate, limit);
        }
    }
}
