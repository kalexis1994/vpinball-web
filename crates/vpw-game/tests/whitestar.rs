//! A Whitestar machine, through the bridge the table's script sees.
//!
//! The board tests in `vpw-ws` say the silicon works. This says the game gets
//! it: that a set name a table asks for finds three processors' worth of
//! images in one zip, that the game board runs, and — the part that is easy to
//! declare finished and hard to be sure about — that the sound board's output
//! comes back out of the machine at the rate the mixer wants.
//!
//! Needs the ROM, which is copyrighted firmware and is not in the repository.
//! Put `lotr.zip` in `web/debug-assets/roms/` (already ignored by git) or point
//! `VPW_ROMS` at wherever you keep yours; without it these skip themselves.

use std::path::PathBuf;

use vpw_game::AUDIO_RATE;
use vpw_game::controller::Machine;

/// The Lord of the Rings, as its script spells it.
const SET: &str = "lotr";

/// The six trough switches, found by closing candidates until the display
/// stopped saying `LOOKING FOR PINBALLS`.
const TROUGH: [u8; 6] = [9, 10, 11, 12, 13, 14];

fn booted() -> Option<Machine> {
    let dir = match std::env::var("VPW_ROMS") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from("../../web/debug-assets/roms"),
    };
    let zip = dir.join(format!("{SET}.zip"));
    if !zip.is_file() {
        eprintln!("skipped: no {SET}.zip in {}", dir.display());
        return None;
    }
    let image = std::fs::read(&zip).expect("the ROM will not open");
    let machine = Machine::new();
    machine
        .load(SET, &image, None)
        .unwrap_or_else(|e| panic!("the ROM did not load: {e}"));
    // Six balls in the trough. Without them the game never gets past looking
    // for them: it says so on the display, keeps every lamp dark, and pulses
    // the coils hunting for a ball that is not there.
    for number in TROUGH {
        machine.set_switch(number, true);
    }
    Some(machine)
}

#[test]
fn the_zip_holds_three_boards_and_all_of_them_load() {
    let Some(machine) = booted() else { return };
    assert!(machine.is_running());
    assert_eq!(machine.game_name().as_deref(), Some(SET));
}

#[test]
fn the_game_board_drives_the_playfield() {
    let Some(machine) = booted() else { return };
    for _ in 0..5000 {
        machine.advance(0.001);
    }
    assert!(
        !machine.changed_lamps().is_empty(),
        "after five seconds the game should have driven a lamp"
    );
    // And it should know about its balls, which is what got it this far.
    assert!(TROUGH.iter().all(|&n| machine.switch_closed(n)));
}

/// The one that matters: the sound board is a processor running its own
/// firmware at twenty times the game's clock, and its audio has to arrive
/// here resampled to the rate the mixer runs at.
///
/// The board spends its first seconds flashing its LED — eight times, a second
/// each — and then plays a startup tone, so the test has to wait for it. That
/// wait is the board's, not this emulator's: the original patches those delays
/// out precisely because they are there.
#[test]
fn the_sound_board_produces_audio_at_the_mixers_rate() {
    let Some(machine) = booted() else { return };

    let mut heard = 0usize;
    let mut peak = 0.0f32;
    for _ in 0..7000 {
        machine.advance(0.001);
        for sample in machine.take_audio() {
            heard += 1;
            peak = peak.max(sample.abs());
            assert!(
                sample.abs() <= 1.0,
                "a sample outside the range a mixer takes: {sample}"
            );
        }
    }

    // Seven seconds of machine time, at the mixer's rate, allowing for the
    // board's own clock not dividing into it evenly and for the last few
    // samples still being in flight.
    let want = AUDIO_RATE as usize * 7;
    assert!(
        heard > want * 9 / 10,
        "expected about {want} samples and got {heard}"
    );
    assert!(
        peak > 0.0,
        "the board ran for seven seconds without a sound"
    );
}

/// A rising ball used to be trapped under the first seam of the wireform.
/// Supply the Bigus MOD 3.0 VPX via VPW_SOUTH_PARK_TABLE and its sprk_103.zip
/// via VPW_ROM_DIR. The script feeds the lock, then the ROM must release it.
#[test]
fn south_park_super_vuk_reaches_the_wireform_and_returns_to_the_playfield() {
    use std::rc::Rc;
    use vpw_game::{Game, LibraryDir, Resources, controller::RomDir};
    use vpw_physics::PhysicsProfile::{V10_8, V10_9};
    let Some(path) = std::env::var_os("VPW_SOUTH_PARK_TABLE") else {
        eprintln!("skipped: set VPW_SOUTH_PARK_TABLE to the Bigus MOD 3.0 VPX");
        return;
    };
    let roms = std::env::var_os("VPW_ROM_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| "../../web/debug-assets/roms".into());
    let bytes = std::fs::read(path).unwrap();
    let vpx = vpin::vpx::from_bytes(&bytes).unwrap();
    drop(bytes);
    for profile in [V10_8, V10_9] {
        let mut scene = vpw_table::geometry::extract(&vpx);
        scene.physics.profile = profile;
        let resources = Resources::new(Rc::new(LibraryDir("../../web/src/scripts".into())))
            .with_roms(Rc::new(RomDir(roms.clone())));
        let mut game = Game::load(&vpx, &mut scene, resources).unwrap();
        game.start().unwrap();
        let mut initial = Vec::new();
        let mut lifted = None;
        let mut pulsed = false;
        let mut peak = 0.0f32;
        let mut travelled = false;
        let mut returned = false;
        for t in 0..10000 {
            match t {
                2000 | 2060 => {
                    game.key("Digit5", t == 2000);
                }
                4000 | 4060 => {
                    game.key("Digit1", t == 4000);
                }
                8200 => {
                    assert_eq!(game.machine().game_name().as_deref(), Some("sprk_103"));
                    assert!(game.machine().is_running());
                    initial.extend(game.engine.borrow().balls.iter().map(|b| b.id));
                    game.script_mut().call("SuperVUKAddBall", &[]).unwrap();
                }
                _ => {}
            }
            game.step();
            if t % 17 == 16 {
                game.game_sync();
                game.new_frame();
            }
            game.render_audio(&mut [0.0; 96]);
            if t < 8200 {
                continue;
            }
            // Whitestar exposes the live coil state, so sample every tick.
            pulsed |= game.machine().solenoid_fired(3);
            let engine = game.engine.borrow();
            for b in &engine.balls {
                if initial.contains(&b.id) || b.locked {
                    continue;
                }
                let p = b.pos;
                if p.z > 150.0 && p.y < 1300.0 {
                    lifted.get_or_insert(b.id);
                }
                if lifted != Some(b.id) {
                    continue;
                }
                peak = peak.max(p.z);
                travelled |= p.y > 1350.0 && p.z > 90.0;
                returned |= travelled && p.y > 1500.0 && p.z < 35.0;
            }
        }
        eprintln!(
            "{profile:?}: SuperVUK peak {peak:.1}, wireform {travelled}, playfield {returned}"
        );
        assert!(pulsed, "ROM did not pulse the SuperVUK");
        assert!(
            returned,
            "{profile:?}: failed to traverse the wireform and return"
        );
    }
}
