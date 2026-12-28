//! Headless, cold-start game. No synthetic balls, script calls or forced releases.
use super::{
    Game, LibraryDir, Path, PathBuf, PhysicsProfile, Rc, Recorder, Resources, RomDirs, Value, json,
};
use std::time::Instant;

mod audio_activity;
mod dcs;
mod serve;
use serve::Serve;

struct Inputs(u64);
impl Inputs {
    fn next(&mut self, bound: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 32) as u32 % bound
    }
}

// Same T2 L-8 memory map as web/tests/rom-game.spec.ts. Never infer game
// over from the absence of balls: a lock or a bonus count can look identical.
#[derive(Default)]
struct T2 {
    credit: bool,
    started: bool,
    served: Vec<u8>,
    score: Option<u64>,
    over: bool,
}
impl T2 {
    fn sample(&mut self, ram: &[u8], in_scene: bool) -> Result<(), String> {
        if ram.len() != 8192 {
            return Err("unexpected T2 CMOS length".into());
        }
        let over = ram[135] != 0;
        let ball = ram[1040];
        self.credit |= over && (1..=10).contains(&ram[7315]);
        self.started |= self.credit && !over && ball == 1 && ram[6036] == 1;
        if self.started && !over && in_scene && !self.served.contains(&ball) {
            self.served.push(ball);
        }
        if self.started && over {
            self.over = true;
            let mut score = 0u64;
            for b in &ram[5936..5941] {
                if b >> 4 > 9 || b & 15 > 9 {
                    return Err("invalid T2 BCD score".into());
                }
                score = score * 100 + u64::from(b >> 4) * 10 + u64::from(b & 15);
            }
            self.score = Some(score);
        }
        Ok(())
    }

    fn complete(&self) -> bool {
        self.over && self.served == [1, 2, 3] && self.score.is_some_and(|v| v > 0)
    }
}

// A running CPU is not necessarily accepting switches. There is no shared
// credit address across ROM families. Allow the power-on diagnostics to end,
// plus a settling period after the first display activity. A dark/missing
// display must not block the controls forever.
fn coin_base(display_ms: Option<u32>) -> u32 {
    display_ms.map_or(15_000, |t| t.saturating_add(2_000).clamp(10_000, 15_000))
}

// Leave time for both the ROM's start sequence and an EM's score reel reset.
// T2 already has explicit credit and game-state checks. Elsewhere stop on
// motion, not ball count: troughs and captive balls can be full at power-on.
fn retry_start(t: u32, start_at: u32, attempts: u8, has_motion: bool, is_t2: bool) -> bool {
    !is_t2 && !has_motion && attempts < 3 && t == start_at + 8_000
}

pub(super) fn play(
    path: &Path,
    scripts: PathBuf,
    dirs: Rc<RomDirs>,
    seconds: u32,
    log: &Recorder,
    seed: u64,
    profile: Option<PhysicsProfile>,
) -> Result<Value, String> {
    let start = Instant::now();
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (table, mut scene) = vpw_table::read_for_play(&bytes).map_err(|e| e.to_string())?;
    drop(bytes);
    let original = scene.physics.profile;
    let mid_y = (table.gamedata.top + table.gamedata.bottom) * 0.5;
    scene.physics.profile = profile.unwrap_or(original);
    let resources = Resources::new(Rc::new(LibraryDir(scripts))).with_roms(dirs.clone());
    let mut game = Game::load(&table, &mut scene, resources).map_err(|e| e.to_string())?;
    drop(scene);
    let no_firmware = matches!(
        vpw_table::rom::detect(&table.gamedata.code.string),
        vpw_table::rom::RomRequirement::NotNeeded
    );
    drop(table);
    let init = game.start();
    let set = game.machine().game_name();
    let script_only = no_firmware && set.is_none() && dirs.requests.borrow().is_empty();
    let firmware_live = game.machine().is_running()
        && set.as_ref().is_some_and(|name| {
            dirs.requests
                .borrow()
                .get(name)
                .is_some_and(Option::is_some)
        });
    if init.is_err() || !(script_only || firmware_live) {
        let trace = log.0.lock().unwrap();
        return Ok(json!({
            "status":"failed","stage":"init","seed":seed,
            "error":init.err().map_or_else(|| "no running firmware".to_string(), |e| e.to_string()),
            "loaded_set":set, "rom_requests":*dirs.requests.borrow(),
            "messages":game.take_messages(),"errors":trace.errors,"warnings":trace.warnings
        }));
    }
    let is_t2 = set.as_deref() == Some("t2_l8");
    let mut state = T2::default();
    let mut rng = Inputs(seed);
    let mut buttons = [
        ("KeyZ", false, 0u32),
        ("KeyM", false, 0u32),
        ("Space", false, 0u32),
    ];
    let jitter = rng.next(250);
    // T2 can validate credit and retry. Script-only games need no board boot.
    let wait_for_display = !is_t2 && !script_only;
    let mut display_ms = None;
    let mut coin = if wait_for_display {
        coin_base(None)
    } else {
        2000
    } + jitter;
    let mut start_at = coin + 1800;
    let mut last_coils = 0u32;
    let mut first_pulses = [None::<u32>; 32];
    let mut first_upper_half = None;
    let mut serve = set.as_deref().and_then(Serve::for_rom);
    let mut attempts = 1;
    let mut motion_ticks = 0u32;
    let mut first_motion = None;
    let mut last_motion = None;
    let mut message_count = 0;
    let mut messages = std::collections::BTreeSet::new();
    let mut ticks = 0;
    let mut dcs = dcs::Monitor::default();
    let mut sam_at_start = None;
    let mut audio_activity = audio_activity::Activity::default();
    let mut audio = vec![0.0; (super::AUDIO_RATE / 100 * 2) as usize];
    let mut max_balls = 0;
    let mut recent = std::collections::VecDeque::with_capacity(12);
    let mut last_movement = 0;
    let mut previous_balls = Vec::new();
    let mut changes = 0;
    let mut edges = [0u32; 64];
    let mut last_switches = 0u64;
    let mut previous = None;
    let mut flips = 0;
    let mut input_log = Vec::new();
    let limit = seconds
        .checked_mul(1000)
        .ok_or("simulation duration overflow")?;
    let boot = start.elapsed().as_secs_f64();
    for t in 0..limit {
        if wait_for_display && display_ms.is_none() && t < coin && t % 100 == 0 {
            let board = game.machine();
            if board.segments().iter().any(|&s| s != 0) || board.dmd().0.iter().any(|&v| v != 0) {
                display_ms = Some(t);
                coin = coin_base(display_ms) + jitter;
                start_at = coin + 1800;
            }
        }
        if t == start_at {
            dcs.start(game.machine().dcs_audio_stats());
            sam_at_start = sam_at_start.or_else(|| game.machine().sam_audio_stats());
        }
        let mut key = |code: &str, down: bool| {
            game.key(code, down);
            input_log.push(json!([t, code, down]));
        };
        // Some games take multiple coins per credit. An EM can also be
        // powering up during the first coin. Only try again if no ball was
        // served, and release held controls before the next coin/start pair.
        if retry_start(t, start_at, attempts, first_motion.is_some(), is_t2) {
            for (code, down, next) in &mut buttons {
                if *down {
                    key(code, false);
                }
                *down = false;
                *next = 0;
            }
            coin = t;
            start_at = coin + 1800;
            attempts += 1;
        }
        if t == coin && (!is_t2 || !state.credit) {
            key("Digit5", true);
        }
        if t == coin + 120 {
            key("Digit5", false);
            if is_t2 && !state.credit {
                coin += 1800;
            }
        }
        if t == start_at && (!is_t2 || state.credit && !state.started) {
            key("Digit1", true);
        }
        if t == start_at + 350 {
            key("Digit1", false);
            if is_t2 && !state.started {
                start_at += 1800;
            }
        }
        if state.started || (!is_t2 && t >= start_at + 1900) {
            for (code, down, next) in &mut buttons {
                if t < *next {
                    continue;
                }
                *down = !*down;
                key(code, *down);
                if *code == "Space" {
                    *next = t + if *down {
                        if is_t2 {
                            100 + rng.next(100)
                        } else {
                            780 + rng.next(320)
                        }
                    } else {
                        800 + rng.next(500)
                    };
                } else {
                    flips += u32::from(*down);
                    *next = t + if *down {
                        50 + rng.next(160)
                    } else {
                        220 + rng.next(750)
                    };
                }
            }
        }
        game.step();
        ticks = t + 1;
        if let Some(stats) = game.machine().dcs_audio_stats() {
            dcs.observe(ticks, stats);
        }
        if ticks % 17 == 0 {
            game.game_sync();
            game.new_frame();
            game.take_sounds();
            for message in game.take_messages() {
                message_count += 1;
                if messages.len() < 16 {
                    messages.insert(message);
                }
            }
        }
        if ticks % 10 == 0 {
            audio_activity.observe(game.audio().mixer.board_frames(), audio.len() / 2);
            game.render_audio(&mut audio);
            if audio.iter().any(|s| !s.is_finite()) {
                return Err(format!("invalid audio at tick {ticks}"));
            }
        }
        let engine = game.engine.borrow();
        // Sample the actual driver edges at 1 kHz. The slower diagnostic
        // snapshots can miss short pulses. Index zero is solenoid 1.
        let coils = game.machine().solenoids_active();
        if t >= start_at {
            let mut rising = coils & !last_coils;
            if let Some(serve) = &mut serve {
                serve.observe(
                    ticks,
                    rising,
                    game.machine().switch_closed(serve.shooter_switch),
                );
            }
            while rising != 0 {
                first_pulses[rising.trailing_zeros() as usize].get_or_insert(ticks);
                rising &= rising - 1;
            }
        }
        last_coils = coils;
        let mut moving = false;
        for b in &engine.balls {
            if !b.pos.is_finite() || !b.vel.is_finite() || !b.orientation.is_finite() {
                return Err(format!("invalid ball at tick {ticks}"));
            }
            if t >= start_at && !b.locked && b.vel.length_squared() > 1.0 {
                moving = true;
                // Separate playfield travel from shuffling balls in a trough.
                if b.pos.y < mid_y {
                    first_upper_half.get_or_insert(ticks);
                    if let Some(serve) = &mut serve {
                        serve.observe_travel(ticks);
                    }
                }
            }
        }
        if moving {
            motion_ticks += 1;
            first_motion.get_or_insert(ticks);
            last_motion = Some(ticks);
        }
        max_balls = max_balls.max(engine.balls.len());
        // Keep a bounded trajectory even if the game never reaches Game Over.
        // "last_movement" is a diagnostic only: a legitimate lock can last.
        if ticks % 1000 == 0 {
            let balls: Vec<_> = engine.balls.iter().map(|b| (b.id, b.pos)).collect();
            if balls.len() != previous_balls.len()
                || balls
                    .iter()
                    .zip(&previous_balls)
                    .any(|((id, p), (old, q))| id != old || p.distance(*q) > 1.0)
            {
                last_movement = ticks;
                previous_balls = balls;
            }
            if recent.len() == 12 {
                recent.pop_front();
            }
            let sample:Vec<_>=engine.balls.iter().map(|b|json!({"id":b.id,"pos":b.pos.to_array(),"vel":b.vel.to_array(),"locked":b.locked})).collect();
            recent.push_back(json!({"tick":ticks,"balls":sample,"switches":format!("{:016x}",game.machine().switch_matrix())}));
        }
        if ticks % 20 == 0 {
            let m = game.machine();
            let out = (m.lamp_columns(), m.solenoids_active(), m.sound_latch());
            let switches = m.switch_matrix();
            let mut closed = switches & !last_switches;
            while closed != 0 {
                edges[closed.trailing_zeros() as usize] += 1;
                closed &= closed - 1;
            }
            last_switches = switches;
            changes += u32::from(previous.replace(out).is_some_and(|p| p != out));
            if is_t2 {
                state.sample(&m.cmos(), !engine.balls.is_empty())?;
                if state.over {
                    break;
                }
            }
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let rom_audio = game
        .machine()
        .dcs_audio_stats()
        .map(|stats| dcs.report(stats))
        .or_else(|| {
            game.machine().sam_audio_stats().map(|stats| {
                json!({
                    "board":"SAM",
                    "frames":stats.played,
                    "written":stats.written,
                    "dropped":stats.dropped,
                    "volume":stats.volume,
                    "control_words":stats.control_words,
                    "peak":stats.peak,
                    "nonzero":stats.nonzero,
                    "distinct":stats.distinct,
                    "nonzero_after_start":sam_at_start.map(|initial| [
                        stats.nonzero[0]-initial.nonzero[0],
                        stats.nonzero[1]-initial.nonzero[1]
                    ])
                })
            })
        });
    let trace = log.0.lock().unwrap();
    let status = if !trace.errors.is_empty()
        || (!script_only && (!game.machine().is_running() || changes == 0))
    {
        "failed"
    } else if !is_t2
        && (motion_ticks == 0 || serve.as_ref().is_some_and(|s| s.shooter_ms.is_none()))
    {
        "timeout"
    } else if !is_t2 {
        "unverified"
    } else if state.complete() {
        "completed"
    } else if state.over {
        "failed"
    } else {
        "timeout"
    };
    Ok(
        json!({"serve":serve.map(|s|s.report()),"first_upper_half":first_upper_half,"first_pulses":first_pulses,"status":status,"seed":seed,"loaded_set":set,"rom_requests":*dirs.requests.borrow(),
        "physics_profile":game.engine.borrow().physics_profile().label(),"file_physics_profile":original.label(),
        "ticks":ticks,"wall_seconds":elapsed,"load_seconds":boot,"max_balls":max_balls,"output_changes":changes,"rom_audio":rom_audio,
        "last_movement":last_movement,"recent":recent,"switch_closures_20ms":edges.as_slice(),"flips":flips,"inputs":input_log,"t2":is_t2.then(||json!({"credit":state.credit,"started":state.started,"served":state.served,"over":state.over,"score":state.score})),
        "board_activity":audio_activity.report(),
        "display_ms":display_ms,"motion_ticks":motion_ticks,"first_motion":first_motion,"last_motion":last_motion,
        "message_count":message_count,"messages":messages,"handlers":trace.events,"errors":trace.errors,"warnings":trace.warnings}),
    )
}

#[cfg(test)]
mod tests {
    use super::{T2, coin_base, retry_start};

    #[test]
    fn retry_is_bounded_and_never_adds_a_player_after_motion() {
        assert!(!retry_start(19_799, 11_800, 1, false, false));
        assert!(retry_start(19_800, 11_800, 1, false, false));
        assert!(retry_start(29_600, 21_600, 2, false, false));
        assert!(!retry_start(39_400, 31_400, 3, false, false));
        assert!(!retry_start(19_800, 11_800, 1, true, false));
        assert!(!retry_start(19_800, 11_800, 1, false, true));
    }

    #[test]
    fn cold_boot_waits_for_diagnostics_but_has_a_dark_display_fallback() {
        assert_eq!(coin_base(Some(0)), 10_000);
        assert_eq!(coin_base(Some(9_500)), 11_500);
        assert_eq!(coin_base(Some(14_900)), 15_000);
        assert_eq!(coin_base(None), 15_000);
    }

    #[test]
    fn completion_requires_credit_start_and_three_live_balls() {
        let mut ram = [0_u8; 8192];
        let mut game = T2::default();
        ram[135] = 1;
        ram[7315] = 1;
        game.sample(&ram, false).unwrap();
        assert!(!game.over);
        ram[135] = 0;
        ram[6036] = 1;
        for n in 1..=3 {
            ram[1040] = n;
            game.sample(&ram, false).unwrap();
            assert_eq!(game.served.len(), usize::from(n - 1));
            game.sample(&ram, true).unwrap();
            game.sample(&ram, true).unwrap();
        }
        ram[5936..5941].copy_from_slice(&[0, 0x01, 0x81, 0x61, 0x30]);
        assert!(!game.complete());
        ram[135] = 1;
        game.sample(&ram, false).unwrap();
        assert!(game.complete());
        assert_eq!(game.score, Some(1_816_130));
    }

    #[test]
    fn missed_ball_or_bad_memory_never_counts_as_completed() {
        let mut game = T2 {
            started: true,
            served: vec![1, 3],
            ..Default::default()
        };
        let mut ram = [0_u8; 8192];
        ram[135] = 1;
        ram[5940] = 0x10;
        game.sample(&ram, false).unwrap();
        assert!(!game.complete());
        ram[5940] = 0xfa;
        assert!(game.sample(&ram, false).is_err());
        assert!(game.sample(&ram[..1024], false).is_err());
    }
}
