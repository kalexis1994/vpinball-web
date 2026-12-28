//! Integration coverage with locally supplied VPINMAME sets. No VPX or
//! display needed. Run with VPW_ROMS set and VPW_PINMAME_DLL unset.
use std::path::PathBuf;
use vpw_game::controller::Machine;

#[test]
fn sam_firmware_turns_silent_dac_writes_into_audio_after_coin_and_start() {
    let Some(root) = std::env::var_os("VPW_ROMS").map(PathBuf::from) else {
        return;
    };
    let path = root.join("twenty4_150.zip");
    if !path.is_file() || std::env::var_os("VPW_PINMAME_DLL").is_some() {
        return;
    }
    let board = Machine::new();
    board
        .load("twenty4_150", &std::fs::read(path).unwrap(), None)
        .unwrap();
    let mut peak = 0f32;
    for ms in 0..15000 {
        // sam.vbs delays the coin switch by 750 ms after the keyboard input.
        match ms {
            10798 => board.set_switch(65, true),
            10848 => board.set_switch(65, false),
            11848 => board.set_switch(16, true),
            12198 => board.set_switch(16, false),
            _ => {}
        }
        board.advance(0.001);
        if ms == 10000 {
            let stats = board.sam_audio_stats().unwrap();
            assert!(stats.written > 0);
            assert_eq!(stats.nonzero, [0; 2]);
        }
        if ms % 10 == 9 {
            let audio = board.take_audio();
            if ms >= 11850 {
                for sample in audio {
                    assert!(sample.is_finite() && sample.abs() <= 1.);
                    peak = peak.max(sample.abs());
                }
            }
        }
    }
    let stats = board.sam_audio_stats().unwrap();
    assert_eq!(stats.dropped, 0);
    assert!(stats.nonzero.iter().all(|&count| count > 1000), "{stats:?}");
    assert!(peak > 0.001, "silent mixer input: {stats:?}");
}

#[test]
fn cold_boot_and_persistent_memory() {
    let Some(root) = std::env::var_os("VPW_ROMS").map(PathBuf::from) else {
        return;
    };
    if std::env::var_os("VPW_PINMAME_DLL").is_some() {
        return;
    }
    for (set, seconds, ram_size) in [
        ("afm_113b", 12, 0x3000),
        ("mm_109b", 12, 0x3000),
        ("tom_13", 15, 0x3000),
        ("tom_14hb", 15, 0x3000),
        ("twenty4_150", 2, 0x20000),
    ] {
        let path = root.join(format!("{set}.zip"));
        if !path.is_file() {
            continue;
        }
        let zip = std::fs::read(path).unwrap();
        let board = Machine::new();
        board.load(set, &zip, None).unwrap();
        assert!(board.is_running());
        // Real DSP startup changes the phase of the attract animation.
        // Observe the sequence, including blank frames between messages.
        let mut visible_frames = 0;
        let mut audible = false;
        for _ in 0..seconds * 10 {
            for _ in 0..100 {
                board.advance(0.001);
            }
            let (pixels, width, height) = board.dmd();
            assert_eq!((width, height, pixels.len()), (128, 32, 4096));
            if pixels.contains(&0) && pixels.iter().any(|v| *v > 0) {
                visible_frames += 1;
            }
            for sample in board.take_audio() {
                assert!(sample.is_finite() && sample.abs() <= 1.0);
                audible |= sample.abs() > 0.001;
            }
        }
        println!("{set} visible frames {visible_frames}, audible {audible}");
        assert!(visible_frames >= 2, "{set} display did not show content");
        if set == "twenty4_150" {
            let audio = board.sam_audio_stats().unwrap();
            assert!(board.sound_stats().0 && audio.written > 24000);
            assert_eq!(audio.volume, [208; 2]);
            assert_eq!(audio.dropped, 0);
        } else {
            assert!(board.sound_stats().0 && audible, "{set} DCS was silent");
        }
        if set == "tom_14hb" {
            let (pixels, width, _) = board.dmd();
            for line in pixels.chunks(width) {
                println!(
                    "{}",
                    line.iter()
                        .map(|&v| if v == 0 { ' ' } else { '#' })
                        .collect::<String>()
                );
            }
        }
        let saved = board.cmos();
        assert_eq!(saved.len(), ram_size);
        assert!(saved.iter().any(|v| *v != 0xff));
        board.load(set, &zip, Some(&saved)).unwrap();
        assert_eq!(board.cmos(), saved);
        assert!(board.load(set, &zip, Some(&saved[..10])).is_err());
        println!("Verified {set}");
    }
}
