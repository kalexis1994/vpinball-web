use super::*;
use vpw_table::sound::Sample;

fn stereo_sample(backglass: bool, table_volume: f32) -> Sounds {
    let mut bank = Bank::default();
    bank.push(Sample {
        name: "hit".into(),
        backglass,
        rate: 48000,
        channels: 2,
        pcm: vec![0.25, 0.5, 0.125, 0.25],
        volume: 0.,
        pan: 0.,
        fade: 0.,
    });
    Sounds::with_table_volume(bank, 48000, table_volume)
}

#[test]
fn playfield_folds_stereo_and_applies_the_authored_level_before_clamping() {
    let mut sounds = stereo_sample(false, 0.5);
    sounds.mixer.voice_gain = 0.5;
    sounds.mixer.board_gain = 0.;
    sounds.play(
        "hit",
        Request {
            volume: 2.,
            ..Default::default()
        },
    );
    let mut frame = [0.; 2];
    sounds.mixer.render(&mut frame);
    // (0.25 + 0.5) * 0.5 center pan * sqrt(2 * 0.5 * 0.25)
    assert_eq!(frame, [0.1875; 2]);
    sounds.mixer.voice_gain = 0.;
    sounds.mixer.render(&mut frame);
    assert_eq!(frame, [0.; 2]);
}

#[test]
fn backglass_preserves_stereo_and_tracks_the_machine_control() {
    let mut sounds = stereo_sample(true, 1.);
    sounds.mixer.voice_gain = 0.;
    sounds.mixer.board_gain = 0.5;
    sounds.play(
        "hit",
        Request {
            pan: 0.5_f32.powi(10),
            ..Default::default()
        },
    );
    let mut frame = [0.; 2];
    sounds.mixer.render(&mut frame);
    assert_eq!(frame, [0.0625, 0.25]);
    sounds.mixer.board_gain = 0.;
    sounds.mixer.render(&mut frame);
    assert_eq!(frame, [0.; 2]);
}

#[test]
fn positioned_sound_uses_coordinates_and_the_shifted_volume_argument() {
    let mut sounds = stereo_sample(false, 1.);
    let args = [
        Value::str("hit"),
        Value::Long(25),
        Value::Long(40),
        Value::Long(0),
        Value::Long(1),
        Value::Double(0.25),
    ];
    assert!(sounds.play_script("hit", &args, Some(100.)));
    let mut frame = [0.; 2];
    sounds.mixer.render(&mut frame);
    assert_eq!(frame, [0.28125, 0.09375]);
}

#[test]
fn high_pitch_can_cross_multiple_loop_boundaries_in_one_frame() {
    for (loop_count, remaining) in [(-1, 1), (3, 0)] {
        let mut sounds = stereo_sample(false, 1.);
        sounds.play(
            "hit",
            Request {
                loop_count,
                pitch: 240_000,
                ..Default::default()
            },
        );
        let mut frames = [0.; 8];
        sounds.mixer.render(&mut frames);
        assert_eq!(sounds.mixer.voices(), remaining);
        assert_eq!(frames[0], 0.375);
        assert_eq!(frames[6], if remaining == 1 { 0.375 } else { 0. });
    }
}

#[test]
fn infinite_loop_reuses_one_voice_and_restart_only_seeks_that_voice() {
    let mut sounds = stereo_sample(false, 1.);
    let rolling = Request {
        loop_count: -1,
        restart: false,
        ..Default::default()
    };
    let mut frame = [0.; 2];
    for expected in [0.375, 0.1875, 0.375, 0.1875] {
        sounds.play("hit", rolling);
        assert_eq!(sounds.mixer.voices(), 1);
        sounds.mixer.render(&mut frame);
        assert_eq!(frame, [expected; 2]);
    }
    sounds.mixer.render(&mut frame);
    sounds.play(
        "hit",
        Request {
            restart: true,
            ..rolling
        },
    );
    sounds.mixer.render(&mut frame);
    assert_eq!(frame, [0.375; 2]);
}
