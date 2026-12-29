//! Local VPW checks that exercise the actual script and embedded firmware.
use std::{path::Path, rc::Rc};
use vpw_game::{Game, LibraryDir, Resources, controller::RomSource};
use vpw_vbscript::value::Value;

struct Firmware(vpw_table::EmbeddedRom);

impl RomSource for Firmware {
    fn read(&self, set: &str) -> Option<Vec<u8>> {
        self.0.read(set)
    }
}

fn load_package(variable: &str, expected_set: &str) -> (Game, f32) {
    let path = std::env::var_os(variable).expect("provide the local VPW package");
    let mut package = vpw_table::ParsedTable::from_path(Path::new(&path)).unwrap();
    let firmware = Firmware(package.embedded_rom.take().expect("embedded firmware"));
    assert_eq!(firmware.0.set, expected_set);
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/src/scripts");
    let resources = Resources::new(Rc::new(LibraryDir(scripts))).with_roms(Rc::new(firmware));
    let (table, mut scene, _) = package.into_scene(None);
    let mid = (table.gamedata.top + table.gamedata.bottom) * 0.5;
    let mut game = Game::load(&table, &mut scene, resources).unwrap();
    game.start().unwrap();
    assert!(game.machine().is_running());
    (game, mid)
}

#[test]
#[ignore = "requires VPW_F14_MOD_TABLE"]
fn both_vpw_mod_flippers_produce_mechanical_audio_in_isolation() {
    let (mut game, _) = load_package("VPW_F14_MOD_TABLE", "f14_l1");
    game.set_machine_volume(0.);
    for (handler, prefix) in [("SolLFlipper", "Flipper_L0"), ("SolRFlipper", "Flipper_R0")] {
        game.audio_mut().mixer.stop_all();
        game.take_sounds();
        game.script_mut()
            .call(handler, &[Value::Bool(true)])
            .unwrap();
        let requests = game.take_sounds();
        assert!(
            requests.iter().any(|name| name.starts_with(prefix)),
            "{requests:?}"
        );
        let mut output = vec![0.; vpw_game::AUDIO_RATE as usize / 5];
        game.render_audio(&mut output);
        let active = output.iter().filter(|sample| sample.abs() > 0.001).count();
        assert!(
            active > 500,
            "{handler} only produced {active} active samples"
        );
        game.script_mut()
            .call(handler, &[Value::Bool(false)])
            .unwrap();
    }
}

#[test]
#[ignore = "requires VPW_APOLLO13_TABLE"]
fn apollo_touch_launch_reaches_the_playfield() {
    let (mut game, mid) = load_package("VPW_APOLLO13_TABLE", "apollo13");
    let mut shooter = false;
    let mut release = false;
    let mut launch = false;
    let mut upper = false;
    for ms in 0..17_000 {
        match ms {
            10_000 => {
                game.key("Digit5", true);
            }
            10_060 => {
                game.key("Digit5", false);
            }
            11_800 => {
                game.key("Digit1", true);
            }
            11_900 => {
                game.key("Digit1", false);
            }
            13_700 => game.hold_plunger(0.),
            13_900 => game.let_go_of_plunger(),
            13_901 => {
                let before = game.engine.borrow().balls.len();
                assert!(before > 1);
                game.request_new_ball();
                assert_eq!(game.engine.borrow().balls.len(), before);
            }
            _ => {}
        }
        game.step();
        if ms % 17 == 0 {
            game.game_sync();
            game.new_frame();
        }
        if ms >= 11_800 {
            let coils = game.machine().solenoids_active();
            release |= coils & 1 != 0;
            shooter |= game.machine().switch_closed(16);
            launch |= coils & 2 != 0;
            if launch {
                upper |= game
                    .engine
                    .borrow()
                    .balls
                    .iter()
                    .any(|b| b.pos.y < mid && b.vel.y < -1.);
            }
        }
    }
    assert!(
        release && shooter && launch && upper,
        "release {release}, shooter {shooter}, launch {launch}, upper {upper}"
    );
}
