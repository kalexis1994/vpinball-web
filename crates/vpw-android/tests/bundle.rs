use std::path::{Path, PathBuf};
use vpw_android::session::Session;

#[test]
#[ignore = "Set VPW_ANDROID_TABLE to a local bundle with firmware"]
fn boot_rom_and_drive_cabinet() {
    let path = PathBuf::from(std::env::var_os("VPW_ANDROID_TABLE").unwrap());
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/src/scripts");
    let (mut session, scene) = Session::load(&path, &scripts).unwrap();
    drop(scene);
    let mut audio = [0.; 16 * 96];
    let mut peak = 0.0f32;
    for frame in 0..1250 {
        let game = &mut session.game;
        match frame {
            690 | 720 => session.touch.coin(game),
            790 => session.touch.start(game, true),
            798 => session.touch.start(game, false),
            920 => session.touch.pull(game, 1.),
            990 => session.touch.release(game),
            1020 | 1100 | 1170 => {
                game.key("KeyZ", true);
            }
            1030 | 1110 | 1180 => {
                game.key("KeyZ", false);
            }
            _ => {}
        }
        session.advance(16, &mut audio);
        for sample in audio {
            assert!(sample.is_finite());
            peak = peak.max(sample.abs());
        }
    }
    let game = &session.game;
    println!(
        "20 s: ROM running={}, balls={}, audio peak={peak}",
        game.machine().is_running(),
        game.engine.borrow().balls.len()
    );
    assert!(game.machine().is_running());
    assert!(peak > 0.);
}
