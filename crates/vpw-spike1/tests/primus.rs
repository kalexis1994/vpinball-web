//! Exercise the actual opto, credit reel and trough output without a VPX script.
use std::{fs::File, io::BufReader};
use vpw_spike1::{Firmware, Stop, find};

#[test]
#[ignore = "set VPW_PRIMUS_104 to the complete local firmware ZIP"]
fn primus_104_accepts_coins_and_serves_the_trough_ball() {
    let path = std::env::var_os("VPW_PRIMUS_104").expect("VPW_PRIMUS_104");
    let firmware = Firmware::open(
        find("primus_104").unwrap(),
        BufReader::new(File::open(path).unwrap()),
    )
    .unwrap();
    let mut board = firmware.into_process().unwrap();
    assert!(board.switch_closed(17), "the trough opto starts closed");
    let mut credit = false;
    let mut serve = false;
    let mut first_ball_lit = false;
    let mut audible = false;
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
        audible |= board.drain_audio().any(|frame| frame != [0; 2]);
    }
    let stats = board.bus_stats();
    for node in board.node_addresses() {
        assert_eq!(stats.versions.get(node), Some(&[0, 65, 0]));
    }
    assert!(credit, "credit reel did not advance");
    assert!(serve, "no trough pulse after Start");
    assert!(first_ball_lit, "ball one lamp stayed dark");
    assert!(audible, "silent board");
    assert_eq!(stats.rejected, 0);
}
