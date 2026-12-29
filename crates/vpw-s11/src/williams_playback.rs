//! Cabinet wiring from PinMAME's wmssnd_s11cs and wmssnd_s11xs.
use crate::{CsSoundBoard, SoundBoard, games, levels};
use vpw_audio::{CabinetPlayback, DcBlocker, OutputFilter};

#[derive(Clone, Copy)]
enum SoundLayout {
    XsAndCs,
    CsOnly,
}

pub(super) struct WilliamsPlayback {
    layout: SoundLayout,
    dac_coupling: DcBlocker,
    cabinet: CabinetPlayback,
    bit_counts: [u64; 2],
    quiet_frames: [u32; 2],
    gap_frames: u32,
}

impl WilliamsPlayback {
    pub(super) fn for_game(game: &games::Game, rate: u32) -> Option<Self> {
        let layout = match (game.family, game.set) {
            ("S11C", _) => SoundLayout::CsOnly,
            (_, "esha_la3" | "taxi_l4" | "f14_l1" | "whirl_l3" | "pb_l5") => SoundLayout::XsAndCs,
            _ => return None,
        };
        Some(Self::new(layout, rate))
    }

    pub(super) fn reset(&mut self, rate: u32) {
        *self = Self::new(self.layout, rate);
    }

    fn new(layout: SoundLayout, rate: u32) -> Self {
        let mut cabinet = CabinetPlayback::default();
        cabinet.set_rate(f64::from(rate.max(1)));
        Self {
            layout,
            dac_coupling: DcBlocker::with_cutoff(rate, 10.0),
            cabinet,
            bit_counts: [0; 2],
            quiet_frames: [0; 2],
            gap_frames: rate.div_ceil(2000),
        }
    }

    // PinMAME ends a speech run after a half-millisecond clock gap.
    // Feed silence through the reconstruction filter so its tail decays.
    fn voice(&mut self, channel: usize, count: u64, sample: f32) -> f32 {
        if self.bit_counts[channel] != count {
            self.bit_counts[channel] = count;
            self.quiet_frames[channel] = 0;
        } else if self.quiet_frames[channel] < self.gap_frames {
            self.quiet_frames[channel] += 1;
        }
        if self.quiet_frames[channel] < self.gap_frames {
            sample
        } else {
            0.
        }
    }

    pub(super) fn sample(
        &mut self,
        xs: Option<&SoundBoard>,
        cs: Option<&CsSoundBoard>,
        speech: &mut [OutputFilter; 2],
    ) -> f32 {
        let mut dac = 0.;
        let mut voice = 0.;
        let mut fm = 0.;
        if let (SoundLayout::XsAndCs, Some(xs)) = (self.layout, xs) {
            dac += dac_level(xs.bus.dac.level());
            voice += speech[0].step(self.voice(0, xs.bus.cvsd_bits(), xs.bus.cvsd.sample()));
        }
        if let Some(cs) = cs {
            dac += dac_level(cs.bus.dac.level());
            voice += speech[1].step(self.voice(1, cs.bus.cvsd_bits(), cs.bus.cvsd.sample()));
            // PinMAME sends both YM3012 outputs to center at 10% each.
            fm = 2.0 * cs.fm_mono();
        }
        // Identical linear high-pass filters commute with the DAC sum.
        // Leave FM and speech off that path and limit only the final mix.
        let effects = self.dac_coupling.process(dac);
        let dac_percent = match self.layout {
            SoundLayout::XsAndCs => levels::DAC,
            SoundLayout::CsOnly => levels::CS_ONLY_DAC,
        };
        let mixed = (effects * dac_percent + voice * levels::CVSD + fm * levels::YM2151) / 100.;
        self.cabinet.process_mono(mixed)
    }
}

/// wmssnd_dac0_w and wmssnd_dac1_w expand unsigned bytes before the
/// coupling capacitor. The integer division is part of the conversion.
fn dac_level(code: u8) -> f32 {
    f32::from(u16::from(code) * 0x101 / 2) / 32768.
}

#[test]
fn speech_clocks_expire_independently_after_half_a_millisecond() {
    for (rate, gap) in [(48000, 24), (44100, 23)] {
        let mut mix = WilliamsPlayback::new(SoundLayout::XsAndCs, rate);
        assert_eq!(mix.voice(0, 1, 0.25), 0.25);
        for counter in 1..gap {
            assert_eq!(mix.voice(0, 1, 0.25), 0.25);
            assert_eq!(mix.voice(1, counter, -0.5), -0.5);
        }
        assert_eq!(mix.voice(0, 1, 0.25), 0.);
        assert_eq!(mix.voice(1, gap - 1, -0.5), -0.5);
        assert_eq!(mix.voice(0, 2, 0.5), 0.5);
    }
}
