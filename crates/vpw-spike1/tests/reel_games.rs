//! Exercise the actual opto, credit reel and trough output without a VPX script.
use std::{fs::File, io::BufReader};
use vpw_spike1::{Firmware, Stop, find};

#[test]
#[ignore = "set VPW_PRIMUS_104 to the complete local firmware ZIP"]
fn primus_104_accepts_coins_and_serves_the_trough_ball() {
    check_single_ball_game("primus_104", "VPW_PRIMUS_104", 7, [0, 65, 0], 44100);
}

#[test]
#[ignore = "set VPW_PABST_102 to the complete local firmware ZIP"]
fn pabst_102_accepts_coins_and_serves_the_trough_ball() {
    check_single_ball_game("pabst_102", "VPW_PABST_102", 7, [0, 65, 0], 44100);
}

#[test]
#[ignore = "set VPW_WNBJM_155 to the complete local firmware ZIP"]
fn whoa_nellie_155_accepts_coins_and_serves_the_trough_ball() {
    check_single_ball_game("wnbjm_155", "VPW_WNBJM_155", 5, [0, 28, 0], 24000);
}

fn check_single_ball_game(
    set: &str,
    variable: &str,
    node_count: usize,
    node_version: [u8; 3],
    sample_rate_hz: u32,
) {
    let path = std::env::var_os(variable).expect(variable);
    let firmware = Firmware::open(
        find(set).unwrap(),
        BufReader::new(File::open(path).unwrap()),
    )
    .unwrap();
    let mut board = firmware.into_process().unwrap();
    assert!(board.switch_closed(17), "the trough opto starts closed");
    let mut credit = false;
    let mut serve = false;
    let mut first_ball_lit = false;
    let mut audible_after_serve = false;
    for ms in (0..20000).step_by(10) {
        match ms {
            10000 | 10600 | 11200 | 11800 => assert!(board.set_switch(53, true)),
            10120 | 10720 | 11320 | 11920 => assert!(board.set_switch(53, false)),
            14000 => assert!(board.set_switch(52, true)),
            14350 => assert!(board.set_switch(52, false)),
            _ => (),
        }
        assert_eq!(board.run(4_000_000), Stop::Budget);
        if (10000..14000).contains(&ms) && board.motor_position(4) >= 10 {
            credit = true;
        }
        if board.take_solenoids()[6] != 0 && ms >= 14000 && !serve {
            serve = true;
            assert!(board.set_switch(17, false));
        }
        first_ball_lit |= serve && board.lamp_level(54) > 0;
        for frame in board.drain_audio() {
            audible_after_serve |= serve && frame != [0; 2];
        }
    }
    let stats = board.bus_stats();
    assert_eq!(board.sample_rate_hz(), sample_rate_hz);
    assert_eq!(board.node_addresses().len(), node_count);
    for node in board.node_addresses() {
        assert_eq!(stats.versions.get(node), Some(&node_version));
    }
    assert!(credit, "credit reel did not advance");
    assert!(serve, "no trough pulse after Start");
    assert!(first_ball_lit, "ball one lamp stayed dark");
    assert!(audible_after_serve, "silent board after trough eject");
    assert_eq!(stats.rejected, 0);
}
