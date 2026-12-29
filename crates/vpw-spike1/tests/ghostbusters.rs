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
    // Check actual output and a specific bus transaction. The instruction
    // budget alone cannot distinguish a successful boot from a spin loop.
    let stop = process.run(1_200_000_000);
    let Stop::UnsupportedDevice {
        fd,
        call: 4,
        request: 5,
        ..
    } = stop
    else {
        panic!("unexpected boot stop: {stop:?}")
    };
    assert_eq!(process.device_path(fd), Some("/dev/ttyS4"));
    assert!(process.threads_created() >= 11);
    assert!(process.file_page_reads() > 1000);
    assert!(process.dmd_frames() >= 100);
    assert!(process.dmd().iter().any(|&level| level != 0));
    assert_eq!(process.sample_rate_hz(), 44100);
    assert!(process.drain_audio().count() > 0);
    let snapshot = (
        process.instructions(),
        process.syscalls(),
        process.dmd_frames(),
        *process.dmd(),
    );
    drop(process);
    let mut replay = firmware.start().unwrap();
    for _ in 0..1200 {
        if replay.run(1_000_003) != Stop::Budget {
            break;
        }
    }
    assert_eq!(replay.run(0), stop);
    assert_eq!(
        (
            replay.instructions(),
            replay.syscalls(),
            replay.dmd_frames(),
            *replay.dmd()
        ),
        snapshot
    );
}
