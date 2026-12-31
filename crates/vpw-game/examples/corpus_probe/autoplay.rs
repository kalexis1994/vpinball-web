//! Headless, cold-start game. No synthetic balls, script calls or forced releases.
use super::{
    Game, LibraryDir, Path, PathBuf, PhysicsProfile, Rc, Recorder, Resources, RomDirs, Value, json,
};
use std::time::Instant;
use vpw_game::game_state;

mod audio_activity;
mod dcs;
mod mix_balance;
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
    mut dirs: RomDirs,
    seconds: u32,
    log: &Recorder,
    seed: u64,
    profile: Option<PhysicsProfile>,
) -> Result<Value, String> {
    let start = Instant::now();
    let mut parsed = vpw_table::ParsedTable::from_path(path).map_err(|e| e.to_string())?;
    dirs.embedded = parsed.embedded_rom.take();
    let dirs = Rc::new(dirs);
    let (table, mut scene, original) = parsed.into_scene(profile);
    let mid_y = (table.gamedata.top + table.gamedata.bottom) * 0.5;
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
    let mut progress = game_state::Monitor::new(set.as_deref());
    game.track_games();
    let is_t2 = progress.is_t2;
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
    // PinMAME's spike1_lptest uses four coins, 600 ms apart, and starts
    // four seconds after the first one. The cabinet script delays each pulse.
    let spike1 = set.as_deref().is_some_and(vpw_spike1::is_spike_set);
    let trough_coil_mask = match set.as_deref() {
        Some("primus_103" | "primus_104" | "pabst_101" | "pabst_102" | "wnbjm_155") => 1 << 5,
        Some("gbust_117h") => 1,
        _ => 0,
    };
    let start_delay = if spike1 { 4000 } else { 1800 };
    let mut start_at = coin + start_delay;
    let mut last_coils = 0u32;
    let mut first_pulses = [None::<u32>; 32];
    let mut trough_pulses = Vec::new();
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
    let mut gameplay_audio = audio_activity::Activity::default();
    let mut mixed_full_scale_frames = 0_u64;
    let mut balance = mix_balance::MixBalance::default();
    let mut flipper_audio = audio_activity::Flippers::detect(&game.audio());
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
                start_at = coin + start_delay;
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
        if retry_start(
            t,
            start_at,
            attempts,
            first_motion.is_some() || progress.started(),
            is_t2,
        ) {
            for (code, down, next) in &mut buttons {
                if *down {
                    key(code, false);
                }
                *down = false;
                *next = 0;
            }
            coin = t;
            start_at = coin + start_delay;
            attempts += 1;
        }
        if spike1 && matches!(t.checked_sub(coin), Some(600 | 1200 | 1800)) {
            key("Digit5", true);
        }
        if spike1 && matches!(t.checked_sub(coin), Some(720 | 1320 | 1920)) {
            key("Digit5", false);
        }
        if t == coin && (!is_t2 || !progress.credit) {
            key("Digit5", true);
        }
        if t == coin + 120 {
            key("Digit5", false);
            if is_t2 && !progress.credit {
                coin += 1800;
            }
        }
        if t == start_at && (!is_t2 || progress.credit && !progress.started()) {
            key("Digit1", true);
            progress.press_start();
        }
        if t == start_at + 350 {
            key("Digit1", false);
            if is_t2 && !progress.started() {
                start_at += 1800;
            }
        }
        if (is_t2 && progress.started()) || (!is_t2 && t >= start_at + 1900) {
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
            // Electromechanical tables lack a ROM state to confirm Start.
            // Observe them from the simulated button press without marking a win.
            if progress.started() || (script_only && t >= start_at) {
                gameplay_audio.observe(game.audio().mixer.board_frames(), audio.len() / 2);
                if let Some(flippers) = &mut flipper_audio {
                    flippers.observe(&game.audio());
                }
                game.audio_mut()
                    .mixer
                    .render_observed(&mut audio, |board, table, gain| {
                        balance.observe(board, table, gain);
                    });
                mixed_full_scale_frames += audio
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .filter(|frame| frame.iter().any(|sample| sample.abs() >= 1.0))
                    .count() as u64;
            } else {
                game.render_audio(&mut audio);
            }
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
            if rising & trough_coil_mask != 0 {
                trough_pulses.push(ticks);
            }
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
        let mut playfield_motion = false;
        for b in &engine.balls {
            if !b.pos.is_finite() || !b.vel.is_finite() || !b.orientation.is_finite() {
                return Err(format!("invalid ball at tick {ticks}"));
            }
            if t >= start_at && !b.locked && b.vel.length_squared() > 1.0 {
                moving = true;
                // Separate playfield travel from shuffling balls in a trough.
                if b.pos.y < mid_y {
                    playfield_motion = true;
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
            progress.observe(m, ticks, if spike1 { playfield_motion } else { moving });
            if progress.finished() {
                break;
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
    let peaks = flipper_audio.as_ref().map(audio_activity::Flippers::peaks);
    let audio_error = if !progress.complete() || script_only {
        None
    } else if !gameplay_audio.has_sustained_signal() {
        Some("No sustained ROM audio during gameplay")
    } else if mixed_full_scale_frames != 0 {
        Some("Final mix reached full scale during gameplay")
    } else if flips > 1
        && !game.audio().bank.is_empty()
        && game.audio().table_volume > 0.
        && !balance.has_table_signal()
    {
        Some("No varying table audio during gameplay")
    } else if let Some(error) = set
        .as_deref()
        .and_then(|set| gameplay_audio.level_error(set))
    {
        Some(error)
    } else if flips > 1 && peaks.is_some_and(|levels| levels.iter().any(|&level| level < 0.001)) {
        Some("Missing left or right VPW flipper audio during gameplay")
    } else {
        None
    };
    let bus = game.machine().spike1_bus_stats();
    let status = if audio_error.is_some()
        || bus.as_ref().is_some_and(|stats| stats.rejected != 0)
        || (spike1 && progress.finished() && (!progress.complete() || trough_pulses.is_empty()))
        || !trace.errors.is_empty()
        || (!script_only && (!game.machine().is_running() || changes == 0))
    {
        "failed"
    } else if !is_t2
        && (motion_ticks == 0 || serve.as_ref().is_some_and(|s| s.shooter_ms.is_none()))
    {
        "timeout"
    } else if progress.complete() && first_upper_half.is_some() {
        "completed"
    } else if bus.is_some() && progress.started() {
        "timeout"
    } else if !is_t2 {
        "unverified"
    } else if progress.finished() {
        "failed"
    } else {
        "timeout"
    };
    Ok(
        json!({"serve":serve.map(|s|s.report()),"first_upper_half":first_upper_half,"first_pulses":first_pulses,"status":status,"seed":seed,"loaded_set":set,"rom_requests":*dirs.requests.borrow(),
        "physics_profile":game.engine.borrow().physics_profile().label(),"file_physics_profile":original.label(),
        "ticks":ticks,"wall_seconds":elapsed,"load_seconds":boot,"max_balls":max_balls,"output_changes":changes,"rom_audio":rom_audio,
        "last_movement":last_movement,"recent":recent,"switch_closures_20ms":edges.as_slice(),"flips":flips,"inputs":input_log,"t2":progress.t2_report(),
        "board_activity":audio_activity.report(),
        "spike1_trough_ms":spike1.then_some(trough_pulses),
        "spike1_bus":bus.map(|stats|json!({
            "polls":stats.polls,"frames":stats.received,"rejected":stats.rejected,
            "replies":stats.replies,"busy_ns":stats.busy_ns,"versions":stats.versions,
            "commands":stats.commands,"unmodeled":stats.unknown,
            "motors":stats.motor_status.into_iter().map(|((node,index),status)|json!({
                "node":node,"motor":index,"position":i16::from_le_bytes([status[0],status[1]]),
                "status":u16::from_le_bytes([status[2],status[3]])
            })).collect::<Vec<_>>()
        })),
        "gameplay_board_activity":gameplay_audio.report(),
        "mixed_full_scale_frames":mixed_full_scale_frames,
        "gameplay_mix":balance.report(game.audio().table_volume),
        "flipper_peaks":peaks,"audio_error":audio_error,
        "game_state":progress.report(),
        "personal_games":game.take_games(true).iter().map(|game| game.report()).collect::<Vec<_>>(),
        "display_ms":display_ms,"motion_ticks":motion_ticks,"first_motion":first_motion,"last_motion":last_motion,
        "message_count":message_count,"messages":messages,"handlers":trace.events,"errors":trace.errors,"warnings":trace.warnings}),
    )
}

#[cfg(test)]
mod tests {
    use super::{coin_base, retry_start};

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
}
