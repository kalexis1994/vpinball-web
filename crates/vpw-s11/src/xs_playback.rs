//! Williams XS and CS cabinet wiring from PinMAME's wmssnd_s11xs.
use crate::{CsSoundBoard, SoundBoard, levels};
use vpw_audio::{CabinetPlayback, DcBlocker, OutputFilter};

pub(super) struct XsPlayback {
    dac_coupling: DcBlocker,
    cabinet: CabinetPlayback,
}

impl XsPlayback {
    pub(super) fn new(rate: u32) -> Self {
        let mut cabinet = CabinetPlayback::default();
        cabinet.set_rate(f64::from(rate.max(1)));
        Self {
            dac_coupling: DcBlocker::with_cutoff(rate, 10.0),
            cabinet,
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
        if let Some(xs) = xs {
            dac += dac_level(xs.bus.dac.level());
            voice += speech[0].step(xs.bus.cvsd.sample());
        }
        if let Some(cs) = cs {
            dac += dac_level(cs.bus.dac.level());
            voice += speech[1].step(cs.bus.cvsd.sample());
            // PinMAME sends both YM3012 outputs to center at 10% each.
            fm = 2.0 * cs.fm_mono();
        }
        // Identical linear high-pass filters commute with the DAC sum.
        // Leave FM and speech off that path and limit only the final mix.
        let effects = self.dac_coupling.process(dac);
        let mixed = (effects * levels::DAC + voice * levels::CVSD + fm * levels::YM2151) / 100.;
        self.cabinet.process_mono(mixed)
    }
}

/// wmssnd_dac0_w and wmssnd_dac1_w expand unsigned bytes before the
/// coupling capacitor. The integer division is part of the conversion.
fn dac_level(code: u8) -> f32 {
    f32::from(u16::from(code) * 0x101 / 2) / 32768.
}
