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
    // The first pipe2 call is beyond glibc startup. This is not a gameplay test.
    assert_eq!(process.run(350_000), Stop::Budget);
    assert!(process.syscalls() >= 13);
    let reason = process.run(50_000);
    assert!(
        matches!(
            reason,
            Stop::UnsupportedCall { number: 359, .. } | Stop::Budget
        ),
        "{reason:?}"
    );
}
