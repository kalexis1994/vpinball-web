//! Loads a table and evaluates snippets against its running script.
//!
//! For reading an error message backwards: a table says "division by zero" at
//! a line, and the question is always which of the names on that line is not
//! what the table thinks it is.
//!
//! ```text
//! cargo run -p vpw-game --example probe -- table.vpx "LeftFlipper.Return" "x.y"
//! ```

use std::path::Path;
use std::rc::Rc;

use vpw_game::{Game, LibraryDir, NoLibraries, Resources, ScriptLibrary};

const ROMS: &str = "web/debug-assets/roms";

fn main() {
    let mut args = std::env::args().skip(1);
    let table = args.next().expect("usage: probe <table.vpx> <expr>...");
    let bytes = std::fs::read(&table).expect("could not read the table");
    let vpx = vpin::vpx::from_bytes(&bytes).expect("could not parse the .vpx");
    let mut scene = vpw_table::geometry::extract(&vpx);

    let script_dir = vpw_vbscript::reference_scripts();
    let libraries: Rc<dyn ScriptLibrary> = if Path::new(script_dir).is_dir() {
        Rc::new(LibraryDir(Path::new(script_dir).into()))
    } else {
        Rc::new(NoLibraries)
    };
    let mut resources = Resources::new(libraries);
    if Path::new(ROMS).is_dir() {
        resources = resources.with_roms(Rc::new(vpw_game::controller::RomDir(ROMS.into())));
    }

    let count = |scene: &vpw_table::geometry::Scene| {
        let shown = scene.meshes.iter().filter(|m| m.visible).count();
        let tris: usize = scene
            .meshes
            .iter()
            .filter(|m| m.visible)
            .map(|m| m.indices.len() / 3)
            .sum();
        (scene.meshes.len(), shown, tris)
    };
    let before = count(&scene);

    let mut game = Game::load(&vpx, &mut scene, resources).expect("the table should load");
    let after = count(&scene);
    for m in &scene.meshes {
        println!(
            "   static: {:<28} {:>7} tris  visible={}  material={:?} image={:?}",
            m.name,
            m.indices.len() / 3,
            m.visible,
            m.material,
            m.image
        );
    }
    {
        use std::collections::BTreeMap;
        let mut by: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
        for pt in game.parts() {
            let k = if pt.mesh.name.starts_with("LM_") {
                "LM_*".to_string()
            } else if pt.mesh.name.starts_with("BM_") {
                format!("BM: {}", pt.mesh.name)
            } else {
                "other".to_string()
            };
            let e = by.entry(k).or_default();
            e.0 += 1;
            e.1 += pt.mesh.indices.len() / 3;
            if pt.mesh.visible {
                e.2 += 1;
            }
        }
        for (k, (n, t, v)) in &by {
            println!("   part {k:<28} {n:>4} meshes {t:>8} tris, {v} visible");
        }
        // Do the materials and textures these meshes name actually exist?
        let mut missing_mat: BTreeMap<String, usize> = BTreeMap::new();
        let mut missing_img: BTreeMap<String, usize> = BTreeMap::new();
        let mut check = |m: &vpw_table::geometry::Mesh| {
            if !m.material.is_empty() && scene.material(&m.material).is_none() {
                *missing_mat.entry(m.material.clone()).or_default() += 1;
            }
            if !m.image.is_empty() && scene.image(&m.image).is_none() {
                *missing_img.entry(m.image.clone()).or_default() += 1;
            }
        };
        for pt in game.parts() {
            check(&pt.mesh);
        }
        for m in &scene.meshes {
            check(m);
        }
        println!("   materials named but not in the table: {missing_mat:?}");
        println!("   images named but not in the table:    {missing_img:?}");
        // What one lightmap looks like, since there is no code that knows what
        // one is.
        if let Some(lm) = game.parts().iter().find(|p| p.mesh.name.starts_with("LM_")) {
            println!(
                "   a lightmap: {} material={:?} image={:?}",
                lm.mesh.name, lm.mesh.material, lm.mesh.image
            );
        }
        println!("   images in the table:");
        for i in &scene.images {
            if i.name.to_lowercase().contains("nestmap") {
                println!(
                    "     {} {}x{} alpha={}",
                    i.name, i.width, i.height, i.has_alpha
                );
            }
        }
    }
    let shown_parts = game.parts().iter().filter(|p| p.mesh.visible).count();
    let part_tris: usize = game
        .parts()
        .iter()
        .filter(|p| p.mesh.visible)
        .map(|p| p.mesh.indices.len() / 3)
        .sum();
    println!(
        "   parts: {shown_parts} visible of {}, {part_tris} triangles",
        game.parts().len()
    );
    println!(
        "-- scene: {} meshes ({} visible, {} triangles) -> {} meshes ({} visible, {} triangles), {} moving parts --",
        before.0,
        before.1,
        before.2,
        after.0,
        after.1,
        after.2,
        game.parts().len()
    );
    match game.start() {
        Ok(()) => println!("-- the script started --"),
        Err(e) => println!("-- the script failed to start: {e} --"),
    }

    println!(
        "-- {} sounds in the table --",
        vpw_table::sound::extract(&vpx).len()
    );

    for (i, expr) in args.enumerate() {
        // A statement rather than a value: anything with a space in it that is
        // not an expression — `PlaySound "x"` — is run as it stands.
        // A leading `!` forces the line to be run as a statement, for the ones
        // that would otherwise read as a comparison: `!x.p(1) = 2`.
        if let Some(stmt) = expr.strip_prefix('!') {
            match game.script().load(stmt) {
                Ok(()) => println!("{stmt} -- ran"),
                Err(e) => println!("{stmt} -> {e}"),
            }
            continue;
        }
        if expr.contains(' ') && !expr.contains('=') {
            match game.script().load(&expr) {
                Ok(()) => println!("{expr} -- ran"),
                Err(e) => println!("{expr} -> {e}"),
            }
            continue;
        }
        let name = format!("__probe{i}");
        let src = format!("Dim {name} : {name} = {expr}");
        match game.script().load(&src) {
            Ok(()) => {
                let v = game.script().get_global(&name);
                println!("{expr} = {v:?}");
            }
            Err(e) => println!("{expr} -> {e}"),
        }
    }

    // What comes out of the mixer over the next second of table time, with
    // whatever the expressions above set going.
    // How long to let it run before asking again. A table's own timers are on
    // the clock — Circus turns its general illumination on two and a half
    // seconds after the script starts — so a second is not always enough.
    let seconds: u32 = std::env::var("PROBE_SECONDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let mut peak = 0.0f32;
    let mut recent = 0.0f32;
    let mut energy = 0.0f64;
    let mut counted = 0.0f64;
    let mut out = vec![0.0f32; 1024];
    for i in 0..60 * seconds {
        // A frame is a run of physics steps and then `new_frame`, which is
        // what fires the `-1` timers — the ones a table runs its lamp fades
        // on. Stepping without it is a table whose lamps never move.
        for _ in 0..17 {
            game.step();
        }
        game.new_frame();
        game.render_audio(&mut out);
        let frame_peak = out.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        peak = peak.max(frame_peak);
        // The last second on its own: a machine that made one noise at
        // power-on and has been silent since looks exactly like a machine
        // that is playing, if all you look at is the peak.
        if i >= 60 * seconds - 60 {
            recent = recent.max(frame_peak);
            energy += out.iter().map(|v| f64::from(v * v)).sum::<f64>();
            counted += out.len() as f64;
        }
    }
    let rms = (energy / counted.max(1.0)).sqrt();
    println!("-- last second: peak {recent:.4}, rms {rms:.5} --");
    println!("-- mixer peak over {seconds}s: {peak:.4} --");
    let (card, made) = game.machine().sound_stats();
    println!(
        "-- sound board: {} , {made} samples made, rom running: {} --",
        if card { "there" } else { "missing" },
        game.machine().is_running()
    );

    // PROBE_PLAY=1 plays the table: let the board finish booting, put a coin
    // in, press start, pull the plunger, and listen.
    //
    // This is the test the bench harness cannot do. A System 80 says nothing
    // in attract; its sounds belong to game events, and a game event is a ball
    // hitting something. Closing switches by hand at a machine with no ball in
    // it is not the same thing and never was.
    if std::env::var("PROBE_PLAY").is_ok() {
        let frames = |game: &mut Game, n: u32| {
            for _ in 0..n {
                for _ in 0..17 {
                    game.step();
                }
                game.new_frame();
            }
        };
        let press = |game: &mut Game, key: &str| {
            game.key(key, true);
            game.key(key, false);
        };

        // The board is not awake at two seconds and is by fifteen.
        frames(&mut game, 60 * 25);
        let say = |game: &Game, when: &str| {
            let (top, bottom) = game.machine().displays();
            println!(
                "-- {when}: rom {} , game on {} , display [{}] [{}] --",
                game.machine().is_running(),
                game.machine().flippers_enabled(),
                top.trim_end(),
                bottom.trim_end()
            );
        };
        say(&game, "after 25s");
        // A ball where the machine can find it. Without one a System 80 will
        // not start a game however many coins it is given — the table's own
        // trough switch is closed by a ball resting in it, and there is no
        // ball until the game serves one, which is the circle this breaks.
        let _ = game.script().load("Controller.Switch(67) = 1");
        frames(&mut game, 60);
        press(&mut game, "Digit5");
        frames(&mut game, 120);
        // Does a switch written through the controller come back?
        let _ = game
            .script()
            .load("Dim __sw : __sw = Controller.Switch(67)");
        println!(
            "-- the trough switch reads back as {:?} --",
            game.script().get_global("__sw")
        );
        say(&game, "after the coin");
        // And again straight at the machine, going round the script. If this
        // starts a game and the key did not, the break is between the two.
        if game.machine().flippers_enabled() {
            // already on
        } else {
            // Coin 37 and start 47, which is what `sys80.vbs` calls them and
            // what the bench harness uses.
            for _ in 0..3 {
                let _ = game.script().load("Controller.Switch(37) = 1");
                frames(&mut game, 12);
                let _ = game.script().load("Controller.Switch(37) = 0");
                frames(&mut game, 24);
            }
            say(&game, "after three coins");
            let _ = game.script().load("Controller.Switch(47) = 1");
            frames(&mut game, 18);
            let _ = game.script().load("Controller.Switch(47) = 0");
            frames(&mut game, 120);
            say(&game, "after start");
        }
        press(&mut game, "Digit1");
        frames(&mut game, 180);
        say(&game, "after start");
        // A ball to play with, and the plunger to send it up.
        game.new_ball();
        frames(&mut game, 60);
        press(&mut game, "Space");

        let mut heard: Vec<u8> = Vec::new();
        let mut loud = 0.0f32;
        let mut out = vec![0.0f32; 1024];
        for _ in 0..60 * 30 {
            for _ in 0..17 {
                game.step();
            }
            game.new_frame();
            game.render_audio(&mut out);
            loud = loud.max(out.iter().fold(0.0f32, |a, b| a.max(b.abs())));
            let c = game.machine().sound_latch();
            if c != 0 && !heard.contains(&c) {
                heard.push(c);
            }
        }
        println!("-- played 30s: commands heard {heard:02x?}, loudest {loud:.4} --");
        let (_, made) = game.machine().sound_stats();
        println!("-- the card made {made} samples --");
    }

    // The same questions again, now that the table has been running: a lamp
    // that fades up takes a second or two to get there.
    for (i, expr) in std::env::args().skip(2).enumerate() {
        if expr.starts_with('!') || (expr.contains(' ') && !expr.contains('=')) {
            continue;
        }
        let name = format!("__after{i}");
        if game
            .script()
            .load(&format!("Dim {name} : {name} = {expr}"))
            .is_ok()
        {
            println!(
                "after {seconds}s: {expr} = {:?}",
                game.script().get_global(&name)
            );
        }
    }
}
