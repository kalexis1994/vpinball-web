use super::{
    Monitor, Session,
    fields::{GameMap, Sample},
};

fn playing(ball: u8) -> Sample {
    Sample {
        ball: Some(ball),
        total: Some(3),
        players: Some(1),
        extra: Some(0),
        over: false,
        score: Some(1000),
    }
}

fn idle() -> Sample {
    Sample {
        over: true,
        players: Some(0),
        ball: None,
        ..playing(1)
    }
}

fn started() -> Session {
    let mut game = Session::default();
    game.observe(idle(), 20, false, 200);
    game.start_pressed = true;
    game.observe(playing(1), 40, true, 200);
    game
}

#[test]
fn cold_boot_and_attract_mode_do_not_start_a_session() {
    let mut game = Session::default();
    game.observe(playing(1), 20, true, 200);
    game.observe(idle(), 40, true, 200);
    game.observe(playing(1), 60, true, 200);
    game.start_pressed = true;
    game.observe(playing(2), 80, true, 200);
    assert_eq!(game.remaining(), None);
    assert_eq!(game.score, None);
    assert!(!game.complete());
    assert!(Monitor::new(None).report().is_null());
    assert!(Monitor::new(Some("unknown")).report().is_null());
}

#[test]
fn replaying_the_same_ball_and_a_brief_idle_signal_do_not_end_play() {
    let mut game = started();
    game.observe(
        Sample {
            extra: Some(1),
            ..playing(1)
        },
        60,
        true,
        200,
    );
    assert_eq!((game.remaining(), game.extra), (Some(2), Some(1)));
    game.observe(idle(), 80, false, 200);
    game.observe(playing(1), 100, true, 200);
    game.observe(playing(2), 120, true, 200);
    assert_eq!(game.remaining(), Some(1));
    game.observe(playing(3), 140, true, 200);
    assert_eq!(game.remaining(), Some(0));
    game.observe(
        Sample {
            players: Some(2),
            ..playing(3)
        },
        160,
        false,
        200,
    );
    game.observe(idle(), 180, false, 200);
    assert!(!game.complete());
    game.observe(idle(), 380, false, 200);
    assert!(game.complete());
    assert_eq!(game.over_ms, Some(180));
    assert_eq!(game.served, [1, 2, 3]);
    assert_eq!(game.first_motion_ms, [40, 120, 140]);
}

#[test]
fn reject_missing_motion_restarts_multiplayer_and_bad_final_scores() {
    for scenario in [
        "stationary",
        "restart",
        "multiplayer",
        "zero",
        "blank",
        "skipped",
    ] {
        let mut game = started();
        if scenario != "skipped" {
            game.observe(playing(2), 60, scenario != "stationary", 200);
        }
        if scenario == "restart" {
            game.observe(playing(1), 80, true, 200);
        }
        if scenario == "multiplayer" {
            for ms in [100, 120] {
                game.observe(
                    Sample {
                        players: Some(2),
                        ..playing(2)
                    },
                    ms,
                    true,
                    200,
                );
            }
        }
        game.observe(playing(3), 140, true, 200);
        let score = match scenario {
            "zero" => Some(0),
            "blank" => None,
            _ => Some(1000),
        };
        for ms in [160, 360] {
            game.observe(Sample { score, ..idle() }, ms, false, 200);
        }
        assert!(!game.complete(), "{scenario}");
    }
}

#[test]
fn t2_preserves_credit_and_exact_three_ball_contract() {
    let mut monitor = Monitor::new(Some("T2_L8"));
    monitor.session = started();
    monitor.session.observe(playing(2), 60, true, 0);
    monitor.session.observe(playing(3), 80, true, 0);
    monitor.session.observe(idle(), 100, false, 0);
    assert!(!monitor.complete());
    monitor.credit = true;
    assert!(monitor.complete());
    assert_eq!(monitor.t2_report().unwrap()["score"], 1000);
}

fn decode(set: &str, bytes: &[(usize, u8)]) -> Sample {
    GameMap::for_set(set)
        .unwrap()
        .decode(|address| {
            Some(
                bytes
                    .iter()
                    .find(|(a, _)| *a == address)
                    .map_or(0, |(_, b)| *b),
            )
        })
        .unwrap()
}

#[test]
fn decimal_scores_validate_digits_and_allow_only_gottlieb_leading_blanks() {
    let digits = [(212, 0xff), (211, 0x27), (210, 0x61)];
    assert_eq!(decode("spiderm7", &digits).score, Some(27610));
    assert_eq!(decode("hh", &digits).score, Some(2761));
    assert_eq!(
        decode("circus7", &[(212, 0xff), (211, 0xff), (210, 0xff)]).score,
        None
    );
    assert_eq!(decode("hh", &[(212, 0xf1), (211, 0xff)]).score, None);
    assert_eq!(decode("t2_l8", &[(5936, 0xf0)]).score, None);
    assert_eq!(
        decode(
            "t2_l8",
            &[(5937, 1), (5938, 0x81), (5939, 0x61), (5940, 0x30)]
        )
        .score,
        Some(1_816_130)
    );
    assert!(
        GameMap::for_set("t2_l8")
            .unwrap()
            .decode(|_| None)
            .is_none()
    );
}

#[test]
fn spike_endball_and_match_processing_are_not_a_finished_game() {
    let map = GameMap::for_set("GBUST_117H").unwrap();
    let sample = |flags| {
        map.decode(|address| {
            Some(match address {
                0x52e888 => flags,
                0x310ce9 | 0x524770 => 3,
                0x537db4 => 1,
                0x538418 => 5,
                0x53841c => 1,
                _ => 0,
            })
        })
    };
    assert!(!sample(0x05).unwrap().over);
    assert!(sample(0x98).is_none());
    let end = sample(0x10).unwrap();
    assert!(end.over);
    assert_eq!(end.score, Some(0x1_0000_0005));
    assert_eq!(
        (end.ball, end.total, end.players),
        (Some(3), Some(3), Some(1))
    );
    assert!(map.decode(|_| None).is_none());
}

#[test]
fn sam_uses_a_masked_work_ram_flag_and_a_little_endian_score() {
    let sample = decode(
        "twenty4_150",
        &[(206452, 0x11), (34671076, 0x34), (34671077, 0x12)],
    );
    assert!(sample.over);
    assert_eq!(sample.score, Some(0x1234));
    assert!(!decode("twenty4_150", &[(206452, 1)]).over);
}

#[test]
fn split_data_east_score_and_zero_based_system_11_players() {
    assert_eq!(
        decode("jupk_600", &[(5860, 1), (5844, 0x23), (5847, 0x45)]).score,
        Some(123_000_045)
    );
    let sample = decode("taxi_l4", &[(56, 0xa2), (178, 0)]);
    assert_eq!((sample.ball, sample.players), (Some(2), Some(1)));
}
