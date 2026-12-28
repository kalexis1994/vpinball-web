//! A published table, loaded and played.
//!
//! This is the test the whole crate exists for. Everything below it can be
//! right in isolation and still not add up to a game: the physics can simulate,
//! the interpreter can interpret, and the table still does nothing because a
//! name did not resolve or an event went to a handler that is spelled
//! differently.
//!
//! It needs a real `.vpx`, which is a hundred megabytes and is not in the
//! repository. Use a sibling checkout to test with upstream scripts.
//!
//! ```text
//! Set VPW_F14_TABLE to the F-14 Tomcat 1.0 VPX path and VPW_ROMS to
//! the directory containing f14_l1.zip. The debug asset paths still work.
//! # optional upstream scripts
//! git -C ../vpinball sparse-checkout add src/scripts
//! ```

use std::path::Path;

use vpw_game::{Game, LibraryDir, Resources, ScriptLibrary};

const TABLE: &str = "../../web/debug-assets/f14.vpx";
const ROMS: &str = "../../web/debug-assets/roms";

struct Loaded {
    game: Game,
    scene: vpw_table::geometry::Scene,
}

fn load() -> Option<Loaded> {
    let table = std::env::var_os("VPW_F14_TABLE");
    if table.is_none() && !Path::new(TABLE).is_file() {
        eprintln!("skipped: set VPW_F14_TABLE or provide {TABLE}");
        return None;
    }
    let bytes =
        std::fs::read(table.unwrap_or_else(|| TABLE.into())).expect("could not read the table");
    let vpx = vpin::vpx::from_bytes(&bytes).expect("could not parse the .vpx");
    let mut scene = vpw_table::geometry::extract(&vpx);

    let script_dir = vpw_vbscript::reference_scripts();
    let libraries: std::rc::Rc<dyn ScriptLibrary> = if Path::new(script_dir).is_dir() {
        std::rc::Rc::new(LibraryDir(Path::new(script_dir).into()))
    } else {
        eprintln!("note: {script_dir} is not there, so the table runs without core.vbs");
        std::rc::Rc::new(vpw_game::NoLibraries)
    };

    // The ROM, if it is there. Without it F-14 loads and plays, but its score
    // never moves: the rules are in the firmware, not the script.
    let mut resources = Resources::new(libraries);
    let rom_dir = std::env::var_os("VPW_ROMS").unwrap_or_else(|| ROMS.into());
    let roms = Path::new(&rom_dir);
    if roms.is_dir() {
        resources =
            resources.with_roms(std::rc::Rc::new(vpw_game::controller::RomDir(roms.into())));
    } else {
        eprintln!(
            "note: {} is not there, so the table runs without its ROM",
            roms.display()
        );
    }

    let game = match Game::load(&vpx, &mut scene, resources) {
        Ok(g) => g,
        Err(e) => panic!("the table failed to load: {e}"),
    };
    Some(Loaded { game, scene })
}

#[test]
fn a_real_table_loads_with_its_script() {
    let Some(l) = load() else { return };

    // The parts the script is going to reach for by name.
    let items = l.game.items();
    assert!(
        items.len() > 100,
        "a real table has hundreds of parts, not {}",
        items.len()
    );
    for wanted in ["LeftFlipper", "RightFlipper", "Drain", "Plunger"] {
        assert!(
            items.get(wanted).is_some(),
            "the table should have a part called {wanted}"
        );
    }
    // And names resolve without regard to case, because scripts do not care.
    assert!(items.get("leftflipper").is_some());
}

#[test]
fn the_script_starts_the_table_without_complaining() {
    let Some(mut l) = load() else { return };
    l.game.start().expect("Table1_Init should run");

    // Silence is the result worth asserting. A table's start-up is a gauntlet
    // of `On Error Resume Next` blocks that each end in a `MsgBox` when
    // something the host should have provided is missing — a version number, a
    // settings key, a library. Every one of those messages was a real gap in
    // the binding at some point, and the absence of all of them is what says
    // the table got through its own start-up the way it was written to.
    let messages = l.game.take_messages();
    assert!(
        messages.is_empty(),
        "the table complained on start-up: {messages:?}"
    );
}

#[test]
fn the_table_gets_a_controller() {
    // F-14 is a ROM table: its whole game lives in the ROM, and its script
    // talks to it through `Controller`. Until PinMAME is wired in there is a
    // stand-in behind that name, but the name has to resolve — a table whose
    // `Controller` is `Empty` stops at the first switch it tries to report.
    let Some(mut l) = load() else { return };
    l.game.start().ok();
    l.game
        .script()
        .load("Dim t : t = TypeName(Controller)")
        .expect("Controller should be an object by now");
    let t = l.game.script().get_global("t").unwrap();
    assert_eq!(&*t.to_str().unwrap(), "Controller");
}

#[test]
fn a_key_reaches_both_the_flipper_and_the_script() {
    let Some(mut l) = load() else { return };
    l.game.start().ok();

    let flipper = l
        .game
        .items()
        .get("LeftFlipper")
        .expect("F-14 has a left flipper");
    let shape = *flipper.shapes.first().expect("it has a collision shape");

    let angle = |g: &Game| match g.engine.borrow().shapes().get(shape) {
        Some(vpw_physics::engine::Shape::Flipper(f)) => f.angle_cur,
        _ => panic!("that shape is not a flipper"),
    };

    let at_rest = angle(&l.game);
    l.game.key("KeyZ", true);
    for _ in 0..60 {
        l.game.step();
    }
    let raised = angle(&l.game);
    assert!(
        (raised - at_rest).abs() > 0.05,
        "the flipper did not move: {at_rest} -> {raised}"
    );
}

#[test]
fn the_table_runs_for_a_while_without_falling_over() {
    // Ten seconds of table time with a ball in play, every event dispatched
    // into the script and every timer run. What this catches is not one bug in
    // particular: it is the class of bug where a handler panics, a borrow is
    // held across a call, or a timer schedules itself into an infinite loop.
    let Some(mut l) = load() else { return };
    l.game.start().ok();
    l.game.new_ball();

    for _ in 0..10_000 {
        l.game.step();
    }

    assert!(
        !l.game.engine.borrow().balls.is_empty(),
        "the ball should still be on the table"
    );
}

#[test]
fn the_moving_parts_come_out_of_the_baked_scene() {
    // If they do not, every one of them is drawn twice: once frozen at its
    // rest pose and once following the physics.
    let Some(l) = load() else { return };
    let names: Vec<&str> = l.scene.meshes.iter().map(|m| m.name.as_str()).collect();
    for part in l.game.parts() {
        assert!(
            !names.contains(&&*part.mesh.name),
            "{} is both animated and baked into the scene",
            part.mesh.name
        );
    }
    assert!(!l.game.parts().is_empty(), "a table has moving parts");
}

#[test]
fn a_script_can_drive_the_flippers_it_names() {
    // A table's key handler calls `RotateToEnd` by name, and that has to reach
    // the physics. This is the whole binding in one line of VBScript.
    let Some(l) = load() else { return };

    let flipper = l.game.items().get("LeftFlipper").unwrap();
    let shape = *flipper.shapes.first().unwrap();
    let solenoid = |g: &Game| match g.engine.borrow().shapes().get(shape) {
        Some(vpw_physics::engine::Shape::Flipper(f)) => f.solenoid,
        _ => panic!("not a flipper"),
    };

    assert!(!solenoid(&l.game));
    l.game
        .script()
        .load("LeftFlipper.RotateToEnd")
        .expect("the script should reach the flipper");
    assert!(solenoid(&l.game), "RotateToEnd did not reach the physics");

    l.game.script().load("LeftFlipper.RotateToStart").unwrap();
    assert!(!solenoid(&l.game));
}

#[test]
fn the_script_sees_the_flippers_angle_in_degrees() {
    // Visual Pinball reports angles in degrees and the physics keeps radians.
    // A table that compares `CurrentAngle` against a number gets nonsense if
    // the two are confused.
    let Some(l) = load() else { return };
    // `Dim` because the table's own script turned `Option Explicit` on, and
    // anything loaded afterwards is held to it.
    l.game
        .script()
        .load("Dim a : a = LeftFlipper.CurrentAngle")
        .unwrap();
    let a = l
        .game
        .script()
        .get_global("a")
        .unwrap()
        .to_number()
        .unwrap();
    assert!(
        a.abs() <= 180.0,
        "{a} does not look like an angle in degrees"
    );
}

/// The flipper you see on F-14 is not the flipper part.
///
/// The script hides the built-in bat (`LeftFlipper.visible = 0`) and shows a
/// primitive in its place, turning it from a timer with
/// `batleft.ObjRotZ = LeftFlipper.CurrentAngle + 1`. A port that bakes
/// primitives into the static scene draws a flipper that never moves, with the
/// hidden one poking out from under it — which is exactly how this was found.
#[test]
fn the_primitive_the_script_turns_is_drawn_where_the_script_puts_it() {
    let Some(mut l) = load() else { return };
    l.game.start().ok();

    let bat = l
        .game
        .parts()
        .iter()
        .position(|p| p.mesh.name.eq_ignore_ascii_case("batleft"));
    let Some(bat) = bat else {
        eprintln!("skipped: this table has no primitive flipper bats");
        return;
    };

    // The built-in flipper is hidden and the bat is shown. Both are moving
    // parts; the difference is which one the script wants drawn.
    for _ in 0..200 {
        l.game.step();
    }
    let flipper = l
        .game
        .parts()
        .iter()
        .position(|p| p.mesh.name.eq_ignore_ascii_case("LeftFlipper"))
        .expect("the table has a LeftFlipper");
    assert!(
        !l.game.part_visible(flipper),
        "the script hides the built-in flipper"
    );
    assert!(l.game.part_visible(bat), "and shows the primitive bat");

    let at_rest = l.game.part_transform(bat);

    l.game.key("KeyZ", true);
    for _ in 0..200 {
        l.game.step();
    }
    let raised = l.game.part_transform(bat);

    assert_ne!(
        at_rest, raised,
        "the bat should have turned with the flipper"
    );
    // And it turned rather than moved: the pivot stays put.
    assert_eq!(
        at_rest.w_axis, raised.w_axis,
        "a flipper turns about its pivot; it does not travel"
    );
}

#[test]
fn the_clock_a_script_reads_actually_runs() {
    // A name that resolves is remembered, so `LeftFlipper` costs one lookup for
    // the whole game. Right for a part, quietly fatal for a clock: `GameTime`
    // went through the same door and the first read froze it at zero for good.
    //
    // What that costs is not subtle. `core.vbs` schedules a delayed solenoid
    // with `If GameTime >= FlipAt(aIdx) + RomControlDelay` (line 2208), which
    // with a frozen zero is `0 >= 0 + delay` — never. And it refreshes the
    // playfield with `UpdateVisual = (GameTime - LastPinMameVisualSync > 10)`
    // (line 2411), which is `0 - 0 > 10` — never either.
    let Some(mut l) = load() else { return };
    l.game.start().ok();

    let read = |g: &mut Game, name: &str| -> f64 {
        g.script()
            .load(&format!("Dim probe : probe = {name}"))
            .unwrap_or_else(|e| panic!("{name} should be readable: {e}"));
        g.script().get_global("probe").unwrap().to_number().unwrap()
    };

    let before = read(&mut l.game, "GameTime");
    for _ in 0..2500 {
        l.game.step();
    }
    let after = read(&mut l.game, "GameTime");
    assert!(
        after - before >= 2000.0,
        "two and a half seconds in, GameTime went from {before} to {after}"
    );

    // And `PreciseGameTime` is the same clock in **seconds**: it is
    // `m_time_sec` (`ScriptGlobalTable.cpp:691`), and `core.vbs` treats
    // `GameTime / 1000.0` as its replacement (line 2401). Handing back
    // milliseconds is a thousandfold error in whatever reads it.
    let precise = read(&mut l.game, "PreciseGameTime");
    let millis = read(&mut l.game, "GameTime");
    assert!(
        (precise - millis / 1000.0).abs() < 0.05,
        "PreciseGameTime is in seconds: {precise} against {millis} ms"
    );
}

/// The shape every room-brightness routine is built on: save a material,
/// change it, put it back.
///
/// `GetMaterial` answers only through by-reference arguments, and for a long
/// time it answered nothing at all — so the `UpdateMaterial` that follows it
/// wrote sixteen zeros and the table went black instead of dim. The proof that
/// it works is that the numbers survive the round trip.
#[test]
fn a_script_can_save_a_material_and_put_it_back() {
    let Some(l) = load() else { return };
    let name = l
        .scene
        .materials
        .first()
        .map(|m| m.name.clone())
        .expect("a real table has materials");

    l.game
        .script()
        .load(&format!(
            "Const savedMaterialName = \"{name}\"
             Dim w, r, g, t, e, ea, o, b, gl, cc, im, oa, el, ef, f, sa
             GetMaterial savedMaterialName, w, r, g, t, e, ea, o, b, gl, cc, im, oa, el, ef, f, sa
             Dim before : before = b
             UpdateMaterial \"{name}\", w, r, g, t, e, ea, o, b, gl, cc, im, oa
             GetMaterial \"{name}\", w, r, g, t, e, ea, o, b, gl, cc, im, oa, el, ef, f, sa"
        ))
        .expect("the round trip should run");

    let n = |v: &str| {
        l.game
            .script()
            .get_global(v)
            .unwrap_or_else(|| panic!("'{v}' was never set"))
            .to_number()
            .unwrap()
    };

    // The colour came back as a number, and writing it back and reading it
    // again did not move it.
    assert_eq!(n("b"), n("before"), "the base colour did not survive");
    // A colour is an OLE long: three bytes, red lowest.
    assert!(
        (0.0..=16_777_215.0).contains(&n("b")),
        "{} is not a colour",
        n("b")
    );
    // And the rest are the numbers a material is made of, not sixteen zeros
    // — at least one of them has to be something.
    let any = ["w", "r", "g", "t", "e", "ea", "o", "el", "ef", "f", "sa"]
        .iter()
        .any(|v| n(v) != 0.0);
    assert!(any, "every value came back zero, which is the old bug");
}

/// A material the table does not have is a typo, and the original says so
/// rather than handing back a plausible nothing.
#[test]
fn asking_for_a_material_that_is_not_there_fails() {
    let Some(l) = load() else { return };
    let r = l.game.script().load(
        "Dim a
GetMaterial \"no such material\", a",
    );
    assert!(r.is_err(), "it should have refused");
}

/// The six numbers a modern table's flipper block reads and writes back.
///
/// Every one of them used to answer `Empty`, which is zero, and Circus divides
/// by one of them on every key release:
/// `Flipper.eostorque = EOST * EOSReturn / FReturn`.
#[test]
fn a_script_reads_the_numbers_a_flipper_is_tuned_by() {
    let Some(l) = load() else { return };
    let read = |expr: &str| {
        let name = expr.replace('.', "_");
        l.game
            .script()
            .load(&format!("Dim {name} : {name} = {expr}"))
            .unwrap_or_else(|e| panic!("{expr}: {e}"));
        l.game.script().get_global(&name).unwrap()
    };

    for m in ["Return", "RampUp", "EOSTorque", "EOSTorqueAngle", "Mass"] {
        let v = read(&format!("LeftFlipper.{m}"));
        let n = v
            .to_number()
            .unwrap_or_else(|_| panic!("{m} is not a number"));
        assert!(
            n > 0.0,
            "LeftFlipper.{m} came back {n}, which divides badly"
        );
    }

    // And what goes in comes back out, in the same units. The angle is the one
    // that matters: it is degrees to a script and radians inside.
    l.game
        .script()
        .load("LeftFlipper.EOSTorqueAngle = 6 : Dim back : back = LeftFlipper.EOSTorqueAngle")
        .unwrap();
    let back = l
        .game
        .script()
        .get_global("back")
        .unwrap()
        .to_number()
        .unwrap();
    assert!(
        (back - 6.0).abs() < 1e-3,
        "the angle came back as {back}, not 6"
    );
}

/// Where a part is, which a table uses to measure one part against another.
#[test]
fn a_script_can_ask_a_part_where_it_is() {
    let Some(l) = load() else { return };
    // Some named part that is not at the origin — a real table has many.
    let named: Vec<String> = l
        .game
        .items()
        .iter()
        .map(|p| p.name.to_string())
        .take(400)
        .collect();
    let mut placed = 0;
    for name in &named {
        // A name with a space or a bracket in it is not one a script can say.
        if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || name.is_empty() {
            continue;
        }
        let var = format!("__p_{name}");
        if l.game
            .script()
            .load(&format!("Dim {var} : {var} = {name}.X"))
            .is_err()
        {
            continue;
        }
        if l.game
            .script()
            .get_global(&var)
            .and_then(|v| v.to_number().ok())
            .unwrap_or(0.0)
            != 0.0
        {
            placed += 1;
        }
    }
    assert!(placed > 0, "not one part on the table knew where it was");
}
