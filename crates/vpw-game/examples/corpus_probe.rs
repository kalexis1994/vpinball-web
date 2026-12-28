//! One isolated table run for tools/table_corpus.py. Stdout is the JSON result.
#[path = "corpus_probe/autoplay.rs"]
mod autoplay;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

use serde_json::{Value, json};
use vpw_game::controller::RomSource;
use vpw_game::{AUDIO_RATE, Game, LibraryDir, Resources};
use vpw_math::Vec3;
use vpw_physics::PhysicsProfile;
use vpw_physics::ball::Ball;
use vpw_table::geometry::Mesh;
use vpw_table::rom::RomRequirement;
use vpw_vbscript::ast::StmtKind;

#[derive(Default)]
struct Trace {
    events: BTreeSet<String>,
    errors: BTreeSet<String>,
    warnings: BTreeSet<String>,
}

struct Recorder(Mutex<Trace>);
impl log::Log for Recorder {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.target() == "vpw_game::part_event" || metadata.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            let mut trace = self.0.lock().unwrap();
            let message = record.args().to_string();
            if record.target() == "vpw_game::part_event" {
                trace.events.insert(message.to_ascii_lowercase());
            } else if record.level() == log::Level::Error || message.contains("_Init: ") {
                trace.errors.insert(message);
            } else {
                trace.warnings.insert(message);
            }
        }
    }
    fn flush(&self) {}
}

#[derive(Default)]
struct RomDirs {
    files: BTreeMap<String, PathBuf>,
    embedded: Option<vpw_table::EmbeddedRom>,
    requests: RefCell<BTreeMap<String, Option<Value>>>,
}
impl RomDirs {
    fn index(&mut self, dir: &Path) -> std::io::Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
                && path.is_file()
                && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            {
                self.files.entry(stem.to_ascii_lowercase()).or_insert(path);
            }
        }
        Ok(())
    }
}
impl RomSource for RomDirs {
    fn read(&self, set: &str) -> Option<Vec<u8>> {
        if let Some(rom) = &self.embedded {
            let zip = rom.read(set);
            self.requests.borrow_mut().insert(
                set.to_string(),
                zip.as_ref().map(|_| json!({"embedded_sha256":rom.sha256})),
            );
            return zip;
        }
        let path = self.files.get(&set.to_ascii_lowercase());
        self.requests
            .borrow_mut()
            .insert(set.to_string(), path.map(|p| json!(p)));
        path.map(|p| std::fs::read(p).expect("reading indexed ROM"))
    }
}

fn check_mesh(m: &Mesh) -> Result<(), String> {
    if !m.transform.is_finite()
        || !m.indices.len().is_multiple_of(3)
        || m.indices.iter().any(|&i| i as usize >= m.vertices.len())
        || m.vertices.iter().any(|v| {
            v.pos
                .iter()
                .chain(&v.normal)
                .chain(&v.uv)
                .any(|n| !n.is_finite())
        })
    {
        return Err(format!("invalid triangle mesh {:?}", m.name));
    }
    Ok(())
}

// Probe each physical item through the engine. A shot at an item is only an
// attempt. The event ledger records what the script actually received.
fn targets(game: &Game, table: &vpin::vpx::VPX) -> Vec<(usize, Vec3, Vec3)> {
    let engine = game.engine.borrow();
    game.items()
        .iter()
        .filter_map(|item| {
            if !item.shapes.is_empty()
                && let vpin::vpx::gameitem::GameItemEnum::HitTarget(t) =
                    &table.gameitems[item.index]
            {
                let angle = t.rot_z.to_radians();
                let front = Vec3::new(-angle.sin(), angle.cos(), 0.0);
                let point = Vec3::new(t.position.x, t.position.y, t.position.z + 25.0);
                return Some((item.index, point + front * 55.0, front * -40.0));
            }
            let bounds = item
                .trigger
                .map(|i| engine.triggers()[i].bbox())
                .or_else(|| item.shapes.iter().find_map(|&i| engine.shapes()[i].bbox()))?;
            let mut entry = (bounds.min + bounds.max) * 0.5;
            entry.x = bounds.min.x - 35.0;
            Some((item.index, entry, Vec3::X * 18.0))
        })
        .collect()
}

#[derive(Default)]
struct Observation {
    shot_preroll_ms: u32,
    probe_releases: Vec<usize>,
    audio_peak: f32,
    switch_bits: u64,
    coil_bits: u32,
    lamps: BTreeSet<u8>,
    display_lit: bool,
    max_balls: usize,
    samples: Vec<f32>,
    sound_requests: BTreeSet<String>,
    moving_parts: BTreeSet<usize>,
    last_outputs: Option<([u8; 8], u32, u8)>,
    output_changes: u32,
}

impl Observation {
    fn tick(&mut self, game: &mut Game, tick: u32, rest: &[vpw_math::Mat4]) -> Result<(), String> {
        game.step();
        {
            let engine = game.engine.borrow();
            self.max_balls = self.max_balls.max(engine.balls.len());
            for ball in &engine.balls {
                if !(ball.pos.is_finite() && ball.vel.is_finite() && ball.orientation.is_finite()) {
                    return Err(format!("non-finite ball {} at tick {tick}", ball.id));
                }
            }
        }
        if tick % 10 == 9 {
            self.samples.resize((AUDIO_RATE / 100 * 2) as usize, 0.0);
            game.render_audio(&mut self.samples);
            for sample in &self.samples {
                if !sample.is_finite() {
                    return Err(format!("non-finite audio at tick {tick}"));
                }
                self.audio_peak = self.audio_peak.max(sample.abs());
            }
        }
        let board = game.machine();
        let outputs = (
            board.lamp_columns(),
            board.solenoids_active(),
            board.sound_latch(),
        );
        if self
            .last_outputs
            .replace(outputs)
            .is_some_and(|last| last != outputs)
        {
            self.output_changes += 1;
        }
        self.switch_bits |= board.switch_matrix();
        self.coil_bits |= board.solenoids_active();
        if tick % 17 == 16 {
            game.game_sync();
            game.new_frame();
            self.sound_requests.extend(game.take_sounds());
            for (i, initial) in rest.iter().enumerate() {
                let transform = game.part_transform(i);
                if !transform.is_finite() {
                    return Err(format!(
                        "non-finite transform: {}",
                        game.parts()[i].mesh.name
                    ));
                }
                if transform != *initial {
                    self.moving_parts.insert(i);
                }
            }
            let board = game.machine();
            self.lamps.extend((1..=128).filter(|n| board.lamp_lit(*n)));
            let (dots, width, height) = board.dmd();
            if dots.len() != width * height {
                return Err(format!("invalid DMD buffer at tick {tick}"));
            }
            self.display_lit |=
                dots.iter().any(|&v| v != 0) || board.segments().iter().any(|&v| v != 0);
        }
        Ok(())
    }
}

// Balls for both the sweep and the scripted approach enter from the same
// position and travel through the normal physics and event dispatch.
fn shoot(
    game: &mut Game,
    shot: (usize, Vec3, Vec3),
    obs: &mut Observation,
    tick: &mut u32,
    rest: &[vpw_math::Mat4],
) -> Result<u64, String> {
    shoot_until_clear(game, shot, obs, tick, rest, None)
}

fn shoot_until_clear(
    game: &mut Game,
    shot: (usize, Vec3, Vec3),
    obs: &mut Observation,
    tick: &mut u32,
    rest: &[vpw_math::Mat4],
    trigger: Option<usize>,
) -> Result<u64, String> {
    let (_, entry, velocity) = shot;
    let mut ball = Ball::new(entry, 25.0);
    ball.vel = velocity;
    // Let the table's velocity tracker see the new ID before a point-blank
    // shot. Hold only this probe outside the cabinet for one timer interval.
    if obs.shot_preroll_ms > 0 {
        ball.locked = true;
        ball.pos = Vec3::new(-1000.0, -1000.0, 25.0);
    }
    let id = {
        let mut engine = game.engine.borrow_mut();
        let slot = engine.add_ball(ball);
        engine.balls[slot].id
    };
    if obs.shot_preroll_ms > 0 {
        for _ in 0..obs.shot_preroll_ms {
            obs.tick(game, *tick, rest)?;
            *tick += 1;
        }
        let mut engine = game.engine.borrow_mut();
        let ball = engine
            .balls
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or("lost probe during pre-roll")?;
        ball.pos = entry;
        ball.vel = velocity;
        ball.locked = false;
    }
    let mut switches = 0;
    for elapsed in 0..240 {
        // Preserve the 40 ms sweep. On a retry, allow a longer crossing.
        // A lock may hold a test ball indefinitely. Exercise its physical
        // ejection with that same ball, recording the assisted shot separately.
        // Never release an unrelated ball served by the firmware.
        if elapsed >= 40 {
            let Some(index) = trigger else { break };
            let mut engine = game.engine.borrow_mut();
            let Some(slot) = engine.balls.iter().position(|b| b.id == id) else {
                break;
            };
            if !engine.triggers()[index].has_ball(slot) {
                break;
            }
            if elapsed == 120 && engine.balls[slot].locked
                && let Some(kicker) = engine.shapes().iter().position(|s|
                    matches!(s, vpw_physics::engine::Shape::Kicker(k) if k.captured == Some(slot)))
            {
                engine.release_from_kicker(kicker, velocity);
                obs.probe_releases.push(shot.0);
            }
        }
        obs.tick(game, *tick, rest)?;
        *tick += 1;
        switches |= game.machine().switch_matrix();
    }
    let mut engine = game.engine.borrow_mut();
    if let Some(i) = engine.balls.iter().position(|b| b.id == id) {
        engine.remove_ball(i);
    }
    Ok(switches)
}

// In upstream VPX, the first scoring lane fires coil 2. Until its timer
// settles, Circus leaves CurrRotoPos Empty and a left hit indexes rotoP(-1).
fn circus_rotor(
    game: &mut Game,
    shots: &[(usize, Vec3, Vec3)],
    obs: &mut Observation,
    tick: &mut u32,
    rest: &[vpw_math::Mat4],
) -> Result<Value, String> {
    let shot_at = |name: &str| {
        let index = game
            .items()
            .iter()
            .find(|item| item.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| format!("missing {name}"))?
            .index;
        shots
            .iter()
            .find(|shot| shot.0 == index)
            .copied()
            .ok_or_else(|| format!("no shot for {name}"))
    };
    let lane = shot_at("Sw01")?;
    let left = shot_at("TrotoLeft")?;
    if !game.machine().solenoid_fired(10) {
        return Err("Circus did not start a game after coin and start".into());
    }
    shoot(game, lane, obs, tick, rest)?;
    let pos = |g: &Game| {
        g.script()
            .get_global("CurrRotoPos")
            .and_then(|v| v.to_int().ok())
            .unwrap_or(0)
    };
    for _ in 0..3000 {
        if (1..=15).contains(&pos(game)) {
            break;
        }
        obs.tick(game, *tick, rest)?;
        *tick += 1;
    }
    let position = pos(game);
    if !(1..=15).contains(&position) || obs.coil_bits & 2 == 0 {
        return Err(format!(
            "Circus rotor did not settle after Sw01 (position {position}, coils {})",
            obs.coil_bits
        ));
    }
    let expected = 46 - (position - 1) % 5;
    let mask = 0b11111_u64 << 41; // VP switch numbers 42..46
    if game.machine().switch_matrix() & mask != 0 {
        return Err("Circus left rotor switch already closed before impact".into());
    }
    let mut switches = shoot(game, left, obs, tick, rest)?;
    for _ in 0..120 {
        obs.tick(game, *tick, rest)?;
        *tick += 1;
        switches |= game.machine().switch_matrix();
    }
    if switches & mask != 1 << (expected - 1) || game.machine().switch_matrix() & mask != 0 {
        return Err(format!(
            "Circus rotor at {position} expected a pulse on switch {expected}, saw mask {:#x}",
            switches & mask
        ));
    }
    Ok(json!({"position":position, "pulsed_switch":expected}))
}

// Aim at the working face of the part. The first shape in a wall is
// often a passive edge. A saucer's effective radius can be smaller than
// its artwork, and a ramp trigger sits above the playfield.
fn approaches(game: &Game, name: &str) -> Result<Vec<(usize, Vec3, Vec3)>, String> {
    use vpw_physics::engine::Shape;
    let item = game
        .items()
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| format!("missing part {name}"))?;
    let engine = game.engine.borrow();
    let mut shots = Vec::new();
    let mut cross = |center: Vec3, extent: Vec3| {
        for axis in [Vec3::Y, -Vec3::Y, Vec3::X, -Vec3::X] {
            let distance = axis.dot(extent).abs() + 4.0;
            shots.push((item.index, center - axis * distance, axis * 24.0));
        }
    };
    if let Some(i) = item.trigger {
        let b = engine.triggers()[i].bbox();
        let mut center = b.center();
        center.z = b.min.z + 25.0;
        cross(center, (b.max - b.min) * 0.5);
    } else {
        for &i in &item.shapes {
            match &engine.shapes()[i] {
                Shape::Kicker(k) => cross(
                    k.circle.center.extend(k.circle.z_low + 25.0),
                    Vec3::splat(k.circle.radius),
                ),
                Shape::Slingshot(s) => {
                    let midpoint = (s.seg.v1 + s.seg.v2) * 0.5;
                    let entry = midpoint + s.seg.normal * 35.0;
                    return Ok(vec![(
                        item.index,
                        entry.extend(s.seg.z_low + 25.0),
                        (-s.seg.normal * (s.threshold + 24.0)).extend(0.0),
                    )]);
                }
                _ => {}
            }
        }
    }
    if shots.is_empty() {
        return Err(format!("no physical approach for {name}"));
    }
    Ok(shots)
}

fn exercise(
    game: &mut Game,
    name: &str,
    log: &Recorder,
    obs: &mut Observation,
    tick: &mut u32,
    rest: &[vpw_math::Mat4],
) -> Result<Value, String> {
    let prefix = format!("{}_", name.to_ascii_lowercase());
    let mut attempts = Vec::new();
    for shot in approaches(game, name)? {
        // Keep the full ledger, but only credit events in this shot's window.
        let prior = std::mem::take(&mut log.0.lock().unwrap().events);
        let initial = game.machine().switch_matrix();
        let mut switches = shoot(game, shot, obs, tick, rest)?;
        for _ in 0..240 {
            obs.tick(game, *tick, rest)?;
            *tick += 1;
            switches |= game.machine().switch_matrix();
        }
        let mut trace = log.0.lock().unwrap();
        let observed: Vec<_> = trace
            .events
            .iter()
            .filter(|h| h.starts_with(&prefix))
            .cloned()
            .collect();
        trace.events.extend(prior);
        let closed: Vec<_> = (1..=64)
            .filter(|n| switches & !initial & (1u64 << (n - 1)) != 0)
            .collect();
        attempts.push(json!({"entry":shot.1.to_array(),"velocity":shot.2.to_array(),"handlers":observed,"closed":closed}));
        if observed
            .iter()
            .any(|h| h.ends_with("_hit") || h.ends_with("_slingshot"))
        {
            break;
        }
    }
    Ok(json!(attempts))
}

#[derive(Default)]
struct Scenarios {
    circus_rotor: bool,
    directed: Vec<String>,
}

fn probe(
    path: &Path,
    scripts: PathBuf,
    mut dirs: RomDirs,
    seconds: u32,
    log: &Recorder,
    scenarios: &Scenarios,
    override_profile: Option<PhysicsProfile>,
) -> Result<Value, String> {
    eprintln!("parse");
    let mut parsed = vpw_table::ParsedTable::from_path(path).map_err(|e| e.to_string())?;
    dirs.embedded = parsed.embedded_rom.take();
    let dirs = Rc::new(dirs);
    let (vpx, mut scene, file_profile) = parsed.into_scene(override_profile);
    let script = &vpx.gamedata.code.string;
    let rom = vpw_table::rom::detect(script);
    let rom_file = rom.zip_file_name();
    let present = dirs.embedded.is_some()
        || matches!(&rom, RomRequirement::Required { game_name, .. }
        if dirs.files.contains_key(&game_name.to_ascii_lowercase()));
    for mesh in &scene.meshes {
        check_mesh(mesh)?;
    }
    eprintln!("load");
    let resources = || Resources::new(Rc::new(LibraryDir(scripts.clone()))).with_roms(dirs.clone());
    let mut game = Game::load(&vpx, &mut scene, resources()).map_err(|e| e.to_string())?;
    for part in game.parts() {
        check_mesh(&part.mesh)?;
    }
    let mut declared: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for stmt in vpw_vbscript::parser::parse(script)
        .map_err(|e| e.to_string())?
        .body
    {
        if let StmtKind::Proc(p) = stmt.kind
            && let Some((name, _)) = p.name.rsplit_once('_')
        {
            declared
                .entry(name.to_ascii_lowercase())
                .or_default()
                .insert(p.name.to_ascii_lowercase());
        }
    }
    eprintln!("init");
    if let Err(error) = game.start() {
        return Ok(
            json!({"status": "failed", "stage": "init", "error": error.to_string(),
            "title": vpx.info.table_name, "rom_file":rom_file, "rom_present":present,
            "rom_requests": *dirs.requests.borrow(), "machine_running":game.machine().is_running(),
            "source_items":vpx.gameitems.len()}),
        );
    }
    let rest: Vec<_> = (0..game.parts().len())
        .map(|i| game.part_transform(i))
        .collect();
    let mut obs = Observation::default();
    eprintln!("gameplay");
    let mut tick = 0;
    let mut checkpoints = BTreeMap::new();
    let play_ticks = seconds.checked_mul(1000).ok_or("duration overflow")?;
    let circus = scenarios.circus_rotor && game.machine().is_running();
    // A cold circus7 takes several seconds to reach attract mode.
    if circus {
        while !obs.display_lit && tick < 10000 {
            obs.tick(&mut game, tick, &rest)?;
            tick += 1;
        }
        if !obs.display_lit {
            return Err("Circus cold boot did not reach the display".into());
        }
    }
    // Observe the Start key before fallback ball creation or targeted shots.
    let mut before_start = 0u64;
    let mut start_edges = 0u64;
    let mut added_ball = false;
    let ready = tick;
    while tick - ready < play_ticks {
        let elapsed = tick - ready;
        match elapsed {
            2000 | 2060 => {
                game.key("Digit5", elapsed == 2000);
            }
            4000 | 4060 => {
                if elapsed == 4000 {
                    before_start = game.machine().switch_matrix();
                }
                game.key("Digit1", elapsed == 4000);
            }
            6000 => {
                if game.engine.borrow().balls.is_empty() {
                    added_ball = true;
                    game.new_ball();
                }
            }
            6100 | 6900 => {
                game.key("Space", elapsed == 6100);
            }
            _ => (),
        }
        if elapsed >= 7000 {
            let phase = elapsed % 1000;
            for (code, down, up) in [("KeyZ", 0, 200), ("KeyM", 350, 510), ("ArrowUp", 800, 830)] {
                if phase == down || phase == up {
                    game.key(code, phase == down);
                }
            }
        }
        obs.tick(&mut game, tick, &rest)?;
        if (4000..4060).contains(&elapsed) {
            start_edges |= game.machine().switch_matrix() & !before_start;
        }
        let phase = match elapsed {
            1999 => Some("before_coin"),
            3999 => Some("after_coin"),
            5999 => Some("after_start"),
            6999 => Some("after_plunge"),
            _ => None,
        };
        if let Some(phase) = phase {
            let engine = game.engine.borrow();
            checkpoints.insert(
                phase,
                json!({"balls":engine.balls.len(),
                "switches":format!("{:016x}", game.machine().switch_matrix()),
                "segments":game.machine().segments(), "output_changes":obs.output_changes}),
            );
        }
        tick += 1;
    }
    eprintln!("targeted shots");
    let gameplay_errors = log.0.lock().unwrap().errors.clone();
    let mut attempted = BTreeSet::new();
    let shots = targets(&game, &vpx);
    // Circus's STCheckHit indexes arrays populated by GameTimer's CoR.Update.
    if circus {
        obs.shot_preroll_ms = game
            .armed_timers()
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("GameTimer"))
            .ok_or("Circus GameTimer is not armed")?
            .1
            .ceil() as u32;
    }
    let rotor = if circus {
        Some(circus_rotor(&mut game, &shots, &mut obs, &mut tick, &rest)?)
    } else {
        None
    };
    for shot in shots {
        attempted.insert(shot.0);
        shoot(&mut game, shot, &mut obs, &mut tick, &rest)?;
    }
    // A single lateral shot often hits a lane guide first or times out
    // inside a long trigger. Try crossing from each remaining direction.
    // Keep separate evidence of which handlers required the second pass.
    let first_pass = log.0.lock().unwrap().events.clone();
    let triggers: Vec<_> = {
        let engine = game.engine.borrow();
        game.items()
            .iter()
            .filter_map(|item| {
                let trigger = item.trigger?;
                let bounds = engine.triggers()[trigger].bbox();
                Some((item.index, item.name.to_ascii_lowercase(), trigger, bounds))
            })
            .collect()
    };
    let mut extra_shots = 0;
    for (index, name, trigger, bounds) in triggers {
        let enter = format!("{name}_hit");
        let leave = format!("{name}_unhit");
        let extent = (bounds.max - bounds.min) * 0.5;
        for axis in [Vec3::Y, -Vec3::Y, -Vec3::X, Vec3::X] {
            {
                let trace = log.0.lock().unwrap();
                if trace.events.contains(&enter) && trace.events.contains(&leave) {
                    break;
                }
            }
            let half = extent.dot(axis).abs();
            let mut center = bounds.center();
            center.z = (bounds.min.z + 25.0).min(center.z);
            let entry = center - axis * (half + 5.0);
            let speed = ((2.0 * half + 20.0) / 3.0).clamp(24.0, 75.0);
            shoot_until_clear(
                &mut game,
                (index, entry, axis * speed),
                &mut obs,
                &mut tick,
                &rest,
                Some(trigger),
            )?;
            extra_shots += 1;
        }
    }
    let retry_handlers: Vec<_> = log
        .0
        .lock()
        .unwrap()
        .events
        .difference(&first_pass)
        .cloned()
        .collect();
    let mut directed = BTreeMap::new();
    if game.machine().is_running() && !scenarios.directed.is_empty() {
        // The sweep may leave a shared switch closed (LOTR 41 has four
        // entrances). Boot a clean board so each closure is a new edge.
        let mut fresh = Game::load(&vpx, &mut scene, resources()).map_err(|e| e.to_string())?;
        fresh.start().map_err(|e| e.to_string())?;
        let mut samples = Observation::default();
        let mut t = 0;
        while t < 6000 {
            match t {
                2000 | 2060 => {
                    fresh.key("Digit5", t == 2000);
                }
                4000 | 4060 => {
                    fresh.key("Digit1", t == 4000);
                }
                _ => {}
            }
            samples.tick(&mut fresh, t, &rest)?;
            t += 1;
        }
        if !fresh.machine().is_running()
            || fresh.machine().game_name() != game.machine().game_name()
        {
            return Err("directed shots require the same running ROM".into());
        }
        for name in &scenarios.directed {
            directed.insert(
                name,
                exercise(&mut fresh, name, log, &mut samples, &mut t, &rest)?,
            );
        }
    }
    let trace = log.0.lock().unwrap();
    let mut parts = Vec::new();
    let mut bound = BTreeSet::new();
    for item in game.items().iter() {
        bound.insert(item.index);
        let name = item.name.to_ascii_lowercase();
        let expected = declared.get(&name).cloned().unwrap_or_default();
        parts.push(json!({"name": item.name.as_ref(), "kind": vpx.gameitems[item.index].type_name(),
            "index": item.index, "shapes": item.shapes.len(), "shot_attempted": attempted.contains(&item.index),
            "observed": expected.intersection(&trace.events).collect::<Vec<_>>(),
            "unobserved": expected.difference(&trace.events).collect::<Vec<_>>(),
            "unmodelled": item.unmodelled()}));
    }
    let unbound: Vec<_> = vpx
        .gameitems
        .iter()
        .enumerate()
        .filter(|(i, _)| !bound.contains(i))
        .map(|(i, item)| json!({"index":i, "kind":item.type_name(), "name":item.name()}))
        .collect();
    let active_profile = game.engine.borrow().physics_profile();
    let board = game.machine();
    let requested = dirs.requests.borrow();
    let board_required = !matches!(rom, RomRequirement::NotNeeded) || !requested.is_empty();
    let loaded = board.game_name();
    let loaded_from_source = loaded
        .as_ref()
        .is_some_and(|name| requested.get(name).is_some_and(Option::is_some));
    let firmware_live = board.is_running() && loaded_from_source && obs.output_changes > 0;
    let status = if !trace.errors.is_empty()
        || (board.is_running() && !firmware_live)
        || (!board.is_running() && requested.values().any(Option::is_some))
    {
        "failed"
    } else if board_required && !board.is_running() {
        "incomplete"
    } else {
        "passed"
    };
    Ok(
        json!({"status": status, "title": vpx.info.table_name, "rom_file": rom_file,
        "rom_required": board_required, "rom_requests": *requested, "loaded_set": loaded, "firmware_live": firmware_live,
        "directed":directed, "circus_rotor": rotor, "gameplay_errors": gameplay_errors, "new_errors_during_shots": trace.errors.difference(&gameplay_errors).collect::<Vec<_>>(),
        "output_changes": obs.output_changes, "checkpoints": checkpoints,
        "rom_present": present, "machine_running": board.is_running(), "ticks": tick,
        "probe_release_items": obs.probe_releases, "trigger_retries":extra_shots, "retry_handlers":retry_handlers,
        "file_physics_profile": file_profile.label(),
        "physics_profile": active_profile.label(), "source_items": vpx.gameitems.len(), "static_meshes": scene.meshes.len(), "animated_meshes": rest.len(),
        "moved_meshes": obs.moving_parts.len(), "parts": parts, "unbound_items":unbound, "completed_part_handlers": trace.events,
        "audio_peak": obs.audio_peak, "sound_requests": obs.sound_requests, "max_balls": obs.max_balls,
        "start_switches": (1..=64).filter(|n| start_edges & (1u64 << (n - 1)) != 0).collect::<Vec<_>>(),
        "fallback_ball": added_ball,
        "switch_bits": format!("{:016x}", obs.switch_bits), "coil_bits": obs.coil_bits,
        "lamps_seen": obs.lamps, "display_lit": obs.display_lit,
        "errors": trace.errors, "warnings": trace.warnings, "messages": game.take_messages()}),
    )
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let path = PathBuf::from(args.next().expect("table path"));
    let scripts = PathBuf::from(args.next().expect("scripts directory"));
    let seconds = args
        .next()
        .expect("seconds")
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    let mut dirs = RomDirs::default();
    let mut seed = None;
    let mut scenarios = Scenarios::default();
    let mut profile = None;
    while let Some(dir) = args.next() {
        if dir == "--autoplay" {
            seed = Some(
                args.next()
                    .expect("seed")
                    .to_str()
                    .unwrap()
                    .parse()
                    .expect("integer seed"),
            );
            continue;
        }
        if dir == "--physics-profile" {
            profile = Some(match args.next().as_deref().and_then(|s| s.to_str()) {
                Some("10.8") => PhysicsProfile::V10_8,
                Some("10.9") => PhysicsProfile::V10_9,
                _ => panic!("expected --physics-profile 10.8 or 10.9"),
            });
            continue;
        }
        if dir == "--circus-rotor" {
            scenarios.circus_rotor = true;
            continue;
        }
        if dir == "--exercise" {
            scenarios
                .directed
                .push(args.next().expect("part name").into_string().unwrap());
            continue;
        }
        dirs.index(Path::new(&dir)).expect("ROM directory");
    }
    let recorder = Box::leak(Box::new(Recorder(Mutex::default())));
    log::set_logger(recorder).unwrap();
    log::set_max_level(log::LevelFilter::Trace);
    let result = if let Some(seed) = seed {
        autoplay::play(&path, scripts, dirs, seconds, recorder, seed, profile)
    } else {
        probe(&path, scripts, dirs, seconds, recorder, &scenarios, profile)
    }
    .unwrap_or_else(|e| json!({"status":"failed", "error": e}));
    println!("{result}");
    if !matches!(
        result["status"].as_str(),
        Some("passed" | "completed" | "unverified")
    ) {
        std::process::exit(1);
    }
}
