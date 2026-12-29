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
    drop(process);
    let mut replay = firmware.into_process().unwrap();
    assert_eq!(boot(&mut replay, 1_000_003), snapshot);

    // Use the cabinet inputs from spike1.vbs. Never synthesize a driver pulse.
    let mut serve = None;
    let mut sound = false;
    for ms in (9000..16000).step_by(10) {
        match ms {
            10000 | 10600 | 11200 | 11800 => assert!(replay.set_switch(81, true)),
            10120 | 10720 | 11320 | 11920 => assert!(replay.set_switch(81, false)),
            14000 => assert!(replay.set_switch(78, true)),
            14350 => assert!(replay.set_switch(78, false)),
            _ => (),
        }
        assert_eq!(replay.run(4_000_000), Stop::Budget);
        if replay.take_solenoids()[1] != 0 {
            serve.get_or_insert(ms);
        }
        sound |= replay.drain_audio().any(|frame| frame != [0; 2]);
    }
    assert!(
        matches!(serve, Some(14000..=15500)),
        "trough pulse: {serve:?}"
    );
    assert!(sound);
    assert_eq!(replay.bus_stats().rejected, 0);
}
