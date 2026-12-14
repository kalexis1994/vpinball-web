use std::rc::Rc;
use vpw_game::{Game, NoLibraries, Resources};

fn game(script: &str) -> Game {
    let mut table = vpin::vpx::VPX::default();
    table.gamedata.code = script.as_bytes().into();
    let mut scene = vpw_table::geometry::extract(&table);
    Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap()
}

#[test]
fn rearming_a_timer_does_not_replay_the_previous_batch() {
    use vpin::vpx::gameitem::{GameItemEnum, timer::Timer};

    let mut table = vpin::vpx::VPX::default();
    for (name, interval) in [("Pulse", 1), ("FrameTick", -1), ("SyncTick", -2)] {
        let mut timer = Timer {
            name: name.into(),
            ..Timer::default()
        };
        timer.timer.interval = interval;
        timer.timer.is_enabled = true;
        table.gameitems.push(GameItemEnum::Timer(timer));
    }
    table.gamedata.code = br#"
        Dim trace
        Sub Pulse_Timer
            trace = trace & "P"
            Me.Enabled = False
            Me.Interval = 2
            Me.Enabled = True
        End Sub
        Sub FrameTick_Timer
            trace = trace & "F"
        End Sub
        Sub SyncTick_Timer
            trace = trace & "S"
        End Sub
    "#
    .as_slice()
    .into();
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    for _ in 0..5 {
        game.step();
        game.game_sync();
        game.new_frame();
    }
    let trace = game.script().get_global("trace").unwrap().to_str().unwrap();
    // First due on tick 2. Rearmed there, scheduled on tick 3 and due on tick 5.
    assert_eq!(trace.as_ref(), concat!("SF", "PSF", "SF", "SF", "PSF"));
}

#[test]
fn debug_print_does_not_interrupt_the_rest_of_a_handler() {
    let mut game = game(
        "Option Explicit\nDim fired\nSub Table1_KeyDown(k)\n DEBUG.Print Null\n fired = k\nEnd Sub",
    );
    game.key("KeyZ", true);
    assert_eq!(
        game.script()
            .get_global("fired")
            .unwrap()
            .to_number()
            .unwrap(),
        42.0
    );
}

#[test]
fn legacy_nudge_uses_script_angle_and_force_once_per_press() {
    let mut game = game("Sub Table1_KeyDown(k)\n Nudge 90, 1.5\nEnd Sub");
    let mut expected = vpw_physics::nudge::Nudge::default();
    expected.impulse(90.0, 1.5);
    game.key("ArrowUp", true);
    game.key("ArrowUp", true);
    let mut engine = game.engine.borrow_mut();
    assert_eq!(engine.nudge.pending_impulses(), 1);
    for _ in 0..25 {
        assert_eq!(engine.nudge.step(), expected.step());
    }
}

#[test]
fn a_table_without_a_script_nudge_still_gets_the_cabinet_default() {
    let mut game = game("Sub Table1_KeyDown(k)\nEnd Sub");
    game.key("ArrowUp", true);
    game.key("ArrowUp", false);
    game.key("ArrowLeft", true);
    assert_eq!(game.engine.borrow().nudge.pending_impulses(), 2);
}
