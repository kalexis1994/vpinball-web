//! Cold start with both processors and no VPX. Check activity at the same
//! frame size and mixer rate as the native PinMAME reference callback.
use super::{Dcs, local_images};
use crate::{Wpc, games};

#[test]
fn wpc_cold_boot_drives_the_dac() {
    // PinMAME a979b50, 720 audio callbacks at 60 Hz. Allow for mixer
    // buffering and the different scheduling of the host and DSP.
    for (set, reference_first, reference_active) in [
        ("afm_113b", 571, 32u32),
        ("mm_109b", 595, 33),
        ("tom_14hb", 521, 43),
    ] {
        let Some(mut images) = local_images(set) else {
            continue;
        };
        let game = games::find(set).unwrap();
        let index = images
            .iter()
            .position(|(name, _)| name == game.image)
            .unwrap();
        let (_, image) = images.swap_remove(index);
        let mut machine = Wpc::new();
        machine.load_rom(&image).unwrap();
        machine.bus.asic.configure(&game);
        machine.bus.asic.dcs = Dcs::from_images(set, images).unwrap();
        machine.bus.nvram_mut().fill(255);
        machine.reset();
        let mut first = None;
        let mut active = 0u32;
        let mut peak = 0;
        for frame in 0..720u64 {
            let target = (frame + 1) * 2_000_000 / 60;
            machine.run_cycles(target - machine.cycle());
            let board = machine.bus.asic.dcs.as_mut().unwrap();
            let level = board
                .take_audio_at(44_100)
                .into_iter()
                .map(|v| (v.abs() * 32768.) as u16)
                .max()
                .unwrap_or(0);
            peak = peak.max(level);
            if level > 10 {
                first.get_or_insert(frame);
                active += 1;
            }
        }
        println!("{set} cold boot first={first:?} active={active} peak={peak}");
        let first = first.expect("silent cold boot");
        assert!(first.abs_diff(reference_first) <= 3, "{set} startup timing");
        assert!(
            active.abs_diff(reference_active) <= 2,
            "{set} sound duration"
        );
    }
}
