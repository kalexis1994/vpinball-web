//! Comparable 60 Hz windows for the Rust mixer input and PinMAME's
//! audio callback. Retain only aggregate levels and long gaps.
use serde_json::json;
use vpw_game::{AUDIO_RATE, sound::Sounds};

/// Tables using the VPW mechanical sound library have independent banks for
/// the two bats. A ball rolling or the other bat playing must not mask a mute.
pub(super) struct Flippers {
    banks: Vec<Option<usize>>,
    peaks: [f32; 2],
}

impl Flippers {
    pub fn detect(sounds: &Sounds) -> Option<Self> {
        let prefixes = ["flipper_l0", "flipper_r0"];
        let banks: Vec<_> = sounds
            .bank
            .iter()
            .map(|sample| {
                let name = sample.name.to_ascii_lowercase();
                prefixes.iter().position(|prefix| name.starts_with(prefix))
            })
            .collect();
        (banks.contains(&Some(0)) && banks.contains(&Some(1))).then_some(Self {
            banks,
            peaks: [0.; 2],
        })
    }

    pub fn observe(&mut self, sounds: &Sounds) {
        for (key, level) in sounds.mixer.voice_levels() {
            if let Some(&Some(side)) = self.banks.get(key as usize) {
                self.peaks[side] = self.peaks[side].max(level);
            }
        }
    }

    pub fn peaks(&self) -> [f32; 2] {
        self.peaks
    }
}

#[derive(Default)]
pub(super) struct Activity {
    phase: u32,
    blocks: u32,
    active: u32,
    varying: u32,
    previous: [f32; 2],
    variation: f32,
    full_scale_frames: u64,
    sample_frames: u64,
    sum: [f64; 2],
    sum_squares: [f64; 2],
    first: Option<u32>,
    peak: [u16; 2],
    window: [u16; 2],
    quiet: u32,
    gaps: Vec<[u32; 2]>,
}

impl Activity {
    pub fn observe(&mut self, queue: &[[f32; 2]], count: usize) {
        for i in 0..count {
            let frame = queue.get(i).copied().unwrap_or_default();
            self.sample_frames += 1;
            for (channel, value) in frame.iter().enumerate() {
                let sample = f64::from(*value);
                self.sum[channel] += sample;
                self.sum_squares[channel] += sample * sample;
            }
            if frame.iter().any(|sample| sample.abs() >= 32767.0 / 32768.0) {
                self.full_scale_frames += 1;
            }
            for (previous, current) in self.previous.iter_mut().zip(frame) {
                self.variation = self.variation.max((current - *previous).abs());
                *previous = current;
            }
            for (maximum, value) in self.window.iter_mut().zip(frame) {
                *maximum = (*maximum).max((value.abs() * 32768.) as u16);
            }
            self.phase += 60;
            if self.phase >= AUDIO_RATE {
                self.phase -= AUDIO_RATE;
                self.finish_block();
            }
        }
    }

    fn finish_block(&mut self) {
        for (maximum, level) in self.peak.iter_mut().zip(self.window) {
            *maximum = (*maximum).max(level);
        }
        if self.window.iter().any(|&level| level > 10) {
            if self.first.is_some() && self.quiet >= 7 {
                self.gaps.push([self.blocks - self.quiet, self.quiet]);
            }
            self.first.get_or_insert(self.blocks);
            self.active += 1;
            if self.variation > 1.0 / 32768.0 {
                self.varying += 1;
            }
            self.quiet = 0;
        } else {
            self.quiet += 1;
        }
        self.window = [0; 2];
        self.variation = 0.0;
        self.blocks += 1;
    }

    /// Require at least one second of signal across a full game. A DC
    /// transient or a single click is insufficient evidence of playback.
    pub fn has_sustained_signal(&self) -> bool {
        self.varying >= 60
    }

    /// AC RMS in signed 16-bit units. A held output must not inflate the level.
    fn rms_pcm16(&self) -> [f64; 2] {
        let frames = self.sample_frames.max(1) as f64;
        std::array::from_fn(|channel| {
            let mean = self.sum[channel] / frames;
            let variance = self.sum_squares[channel] / frames - mean * mean;
            variance.max(0.).sqrt() * 32768.
        })
    }

    pub fn level_error(&self, set: &str) -> Option<&'static str> {
        // Only apply calibrated bounds to sets measured with factory settings.
        let minimum_rms = match set.to_ascii_lowercase().as_str() {
            "f14_l1" | "diner_l4" => 3000.,
            "whirl_l3" | "pb_l5" => 1600.,
            "esha_la3" | "taxi_l4" | "simpprty" => 1024.,
            "monopoly" | "afm_113b" | "tom_13" | "mm_109b" | "lotr" | "sprk_103" => 768.,
            "apollo13" | "jupk_600" => 256.,
            _ => return None,
        };
        if self.full_scale_frames != 0 {
            return Some("Sound board reached full scale during gameplay");
        }
        if self.rms_pcm16().iter().all(|level| *level < minimum_rms) {
            return Some("Gameplay audio below the calibrated RMS threshold");
        }
        None
    }

    pub fn report(&self) -> serde_json::Value {
        json!({
            "frames":self.blocks, "active":self.active, "first":self.first,
            "varying":self.varying, "full_scale_frames":self.full_scale_frames,
            "sample_frames":self.sample_frames,
            "ac_rms_pcm16":self.rms_pcm16(),
            "peak":self.peak, "quiet_runs":self.gaps, "trailing_quiet":self.quiet
        })
    }
}

#[test]
fn williams_gameplay_levels_reject_the_previous_mix_and_full_scale_peaks() {
    for (set, previous, expected) in [
        ("F14_L1", 2400., 6000.),
        ("DINER_L4", 2037., 4800.),
        ("whirl_l3", 1100., 4000.),
        ("pb_l5", 1400., 3000.),
    ] {
        let mut monitor = Activity::default();
        for level in [previous, expected] {
            let sample = level / 32768.;
            let frames = [[sample; 2], [-sample; 2]].repeat(AUDIO_RATE as usize / 2);
            monitor.observe(&frames, frames.len());
            assert_eq!(
                monitor.level_error(set).is_none(),
                level == expected,
                "{set}"
            );
        }
        monitor.observe(&[[1., 0.]], 1);
        assert!(monitor.level_error(set).is_some());
    }
}

#[test]
fn system_11_and_simpsons_require_more_than_their_previous_gameplay_levels() {
    let mut monitor = Activity::default();
    let quiet = 832. / 32768.;
    let frames = [[quiet; 2], [-quiet; 2]].repeat(AUDIO_RATE as usize / 2);
    monitor.observe(&frames, frames.len());
    assert!(monitor.level_error("lotr").is_none());
    let sets = ["esha_la3", "TAXI_L4", "simpprty"];
    for set in sets {
        assert!(monitor.level_error(set).is_some());
    }
    let audible = [[0.0625; 2], [-0.0625; 2]].repeat(AUDIO_RATE as usize / 2);
    monitor.observe(&audible, audible.len());
    for set in sets {
        assert!(monitor.level_error(set).is_none());
    }
}

#[test]
fn quiet_sustained_playback_fails_the_calibrated_gameplay_floor() {
    let mut monitor = Activity::default();
    let quiet = [[0.01953125; 2], [-0.01953125; 2]].repeat(AUDIO_RATE as usize / 2);
    monitor.observe(&quiet, quiet.len());
    assert!(monitor.has_sustained_signal());
    assert_eq!(monitor.rms_pcm16(), [640.; 2]);
    let sets = [
        "MONOPOLY", "afm_113b", "tom_13", "mm_109b", "LOTR", "sprk_103",
    ];
    for set in sets {
        assert!(monitor.level_error(set).is_some());
    }
    assert!(monitor.level_error("apollo13").is_none());
    assert!(monitor.level_error("tom_14hb").is_none());
    let audible = [[0.0625; 2], [-0.0625; 2]].repeat(AUDIO_RATE as usize / 2);
    monitor.observe(&audible, audible.len());
    for set in sets {
        assert!(monitor.level_error(set).is_none());
    }
}

#[test]
fn calibrated_sets_reject_quiet_ac_hidden_by_dc_and_isolated_rail_hits() {
    let mut monitor = Activity::default();
    let quiet = [[0.501, -0.501], [0.499, -0.499]].repeat(AUDIO_RATE as usize);
    monitor.observe(&quiet, quiet.len());
    assert!(monitor.has_sustained_signal());
    assert!(monitor.level_error("APOLLO13").is_some());
    assert!(monitor.level_error("unmeasured").is_none());
    let audible = [[0.25, -0.25], [-0.25, 0.25]].repeat(AUDIO_RATE as usize);
    monitor.observe(&audible, audible.len());
    assert!(monitor.level_error("apollo13").is_none());
    monitor.observe(&[[0., -1.]], 1);
    assert!(monitor.level_error("jupk_600").is_some());
}

#[test]
fn boot_noise_or_a_click_does_not_pass_the_gameplay_audio_check() {
    let mut gameplay = Activity::default();
    gameplay.observe(&[[0.5, 0.]], AUDIO_RATE as usize * 2);
    assert!(!gameplay.has_sustained_signal());
    let held = vec![[1., 0.]; AUDIO_RATE as usize * 2];
    gameplay.observe(&held, held.len());
    assert!(!gameplay.has_sustained_signal());
    assert_eq!(gameplay.full_scale_frames, held.len() as u64);
    let signal = [[0., 0.25], [0., -0.25]].repeat(AUDIO_RATE as usize / 2);
    gameplay.observe(&signal, signal.len());
    assert!(gameplay.has_sustained_signal());
}

#[test]
fn activity_excludes_initial_silence_and_survives_split_buffers() {
    let mut monitor = Activity::default();
    let block = (AUDIO_RATE / 60) as usize;
    monitor.observe(&[], block * 2);
    monitor.observe(&[[0., 0.25]], 1);
    monitor.observe(&[], block * 8 - 1);
    monitor.observe(&[[0.5, 0.]], block);
    assert_eq!(monitor.first, Some(2));
    assert_eq!(monitor.active, 2);
    assert_eq!(monitor.gaps, [[3, 7]]);
    assert_eq!(monitor.peak, [16384, 8192]);
}
