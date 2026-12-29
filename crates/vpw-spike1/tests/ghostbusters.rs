//! Opt-in checks for local firmware. No user content is part of the test suite.
use std::{fs::File, io::BufReader};
use vpw_spike1::{Firmware, Stop, find};

#[test]
#[ignore = "set VPW_GBUST_117H to the complete local firmware ZIP"]
fn ghostbusters_le_runs_through_linux_initialization() {
    let path = std::env::var_os("VPW_GBUST_117H").expect("VPW_GBUST_117H");
    let mut firmware = Firmware::open(
        find("gbust_117h").unwrap(),
        BufReader::new(File::open(path).unwrap()),
    )
    .unwrap();
    firmware.verify_all().unwrap();
    let mut process = firmware.start().unwrap();
    assert_eq!(process.pc(), 0xabec);
    // A budget stop on its own cannot distinguish a healthy scheduler from a spin loop.
    let boot = |process: &mut vpw_spike1::Process<'_>, slice: u32| {
        let mut remaining = 3_600_000_000u32;
        while remaining > 0 {
            let cycles = slice.min(remaining);
            assert_eq!(process.run(cycles), Stop::Budget);
            remaining -= cycles;
        }
        let stats = process.bus_stats();
        assert_eq!(process.node_addresses(), [4, 1, 8, 9, 10, 12, 24]);
        assert_eq!(stats.versions.len(), 7);
        assert!(stats.versions.values().all(|&v| v == [0, 52, 0]));
        assert_eq!(stats.checksums.len(), 7);
        assert_eq!(stats.rejected, 0);
        assert!(stats.commands[&0x11] > 100);
        assert!(stats.commands[&0x40] > 0);
        assert_eq!(stats.motor_status[&(8, 0)][2] & 0x48, 8);
        assert!(process.threads_created() >= 11);
        assert!(process.file_page_reads() > 1000);
        assert!(process.dmd_frames() > 500);
        assert!(process.dmd().iter().any(|&level| level != 0));
        (
            process.instructions(),
            process.syscalls(),
            stats.clone(),
            *process.dmd(),
        )
    };
    process.set_fast_arm(false);
    let snapshot = boot(&mut process, 400_000_000);
    let reference = start_game(&mut process);
    drop(process);
    let mut replay = firmware.into_process().unwrap();
    assert_eq!(boot(&mut replay, 1_000_003), snapshot);
    let optimized = start_game(&mut replay);
    assert_eq!(optimized.0, reference.0, "first trough pulse");
    assert_eq!(optimized.1.len(), reference.1.len());
    assert_eq!(
        optimized
            .1
            .iter()
            .zip(&reference.1)
            .position(|(a, b)| a != b),
        None,
        "first different stereo frame"
    );
}

fn start_game(process: &mut vpw_spike1::Process<'_>) -> (u32, Vec<[i16; 2]>) {
    // Use the cabinet inputs from spike1.vbs. Never synthesize a driver pulse.
    let mut serve = None;
    let mut audio = Vec::new();
    for ms in (9000..16000).step_by(10) {
        match ms {
            10000 | 10600 | 11200 | 11800 => assert!(process.set_switch(81, true)),
            10120 | 10720 | 11320 | 11920 => assert!(process.set_switch(81, false)),
            14000 => assert!(process.set_switch(78, true)),
            14350 => assert!(process.set_switch(78, false)),
            _ => (),
        }
        assert_eq!(process.run(4_000_000), Stop::Budget);
        if process.take_solenoids()[1] != 0 {
            serve.get_or_insert(ms);
        }
        audio.extend(process.drain_audio());
    }
    assert!(
        matches!(serve, Some(14000..=15500)),
        "trough pulse: {serve:?}"
    );
    assert!(audio.iter().any(|&frame| frame != [0; 2]));
    assert_eq!(process.bus_stats().rejected, 0);
    (serve.unwrap(), audio)
}
