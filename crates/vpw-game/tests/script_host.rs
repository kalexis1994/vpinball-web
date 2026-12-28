use std::rc::Rc;
use vpw_game::{Game, NoLibraries, Resources};

fn game(script: &str) -> Game {
    let mut table = vpin::vpx::VPX::default();
    table.gamedata.code = script.as_bytes().into();
    let mut scene = vpw_table::geometry::extract(&table);
    Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap()
}

#[test]
fn kicker_handlers_generated_during_init_receive_physical_hits() {
    use vpin::vpx::gameitem::{GameItemEnum, kicker::Kicker};
    use vpw_math::Vec3;
    use vpw_physics::ball::Ball;
    let mut table = vpin::vpx::VPX::default();
    let mut saucer = Kicker {
        name: "Saucer".into(),
        radius: 35.0,
        is_enabled: true,
        legacy_mode: true,
        hit_height: Some(40.0),
        ..Default::default()
    };
    saucer.center.x = 300.0;
    saucer.center.y = 400.0;
    table.gameitems.push(GameItemEnum::Kicker(saucer));
    for source in ["Table1", "Saucer"] {
        let script = format!(
            r#"
            Dim captures : captures = 0
            Sub {source}_Init
                ExecuteGlobal "Sub Saucer_Hit : captures = captures + 1 : End Sub"
            End Sub
        "#
        );
        table.gamedata.code = script.as_bytes().into();
        let mut scene = vpw_table::geometry::extract(&table);
        let mut game =
            Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
        assert!(!game.script().has_proc("Saucer_Hit"));
        game.start().unwrap();
        assert!(game.script().has_proc("Saucer_Hit"));
        let mut ball = Ball::new(Vec3::new(300.0, 370.0, 25.0), 25.0);
        ball.vel = Vec3::Y * 20.0;
        game.engine.borrow_mut().add_ball(ball);
        for _ in 0..30 {
            game.step();
        }
        assert!(game.engine.borrow().balls[0].locked);
        assert_eq!(
            game.script()
                .get_global("captures")
                .unwrap()
                .to_int()
                .unwrap(),
            1
        );
    }
}

#[test]
fn flipper_script_mass_uses_the_selected_inertia_model() {
    use vpin::vpx::gameitem::{GameItemEnum, flipper::Flipper};
    use vpw_physics::PhysicsProfile::{V10_8, V10_9};
    let mut table = vpin::vpx::VPX::default();
    table.gameitems.push(GameItemEnum::Flipper(Flipper {
        name: "LeftFlipper".into(),
        base_radius: 30.0,
        end_radius: 15.0,
        flipper_radius_max: 80.0,
        mass: 1.25,
        is_enabled: true,
        ..Default::default()
    }));
    for (profile, unit) in [(V10_8, 6400.0 / 3.0), (V10_9, 1938.5)] {
        let mut scene = vpw_table::geometry::extract(&table);
        scene.physics.profile = profile;
        let mut game =
            Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
        game.script_mut()
            .load(
                "Dim result : LeftFlipper.Mass = LeftFlipper.Mass * 2 : result = LeftFlipper.Mass",
            )
            .unwrap();
        let value = game
            .script()
            .get_global("result")
            .unwrap()
            .to_number()
            .unwrap();
        assert!((value - 2.5).abs() < 1e-5);
        let engine = game.engine.borrow();
        let i = engine.flipper_indices().next().unwrap();
        assert!((engine.flipper(i).unwrap().inertia - 2.5 * unit).abs() < 0.01);
    }
}

#[test]
fn a_script_created_ball_inherits_the_table_profile_and_its_requested_mass() {
    use vpin::vpx::gameitem::{GameItemEnum, kicker::Kicker};
    use vpw_physics::PhysicsProfile;
    let mut table = vpin::vpx::VPX::default();
    table.gameitems.push(GameItemEnum::Kicker(Kicker {
        name: "Saucer".into(),
        ..Kicker::default()
    }));
    for profile in [PhysicsProfile::V10_8, PhysicsProfile::V10_9] {
        let mut scene = vpw_table::geometry::extract(&table);
        scene.physics.profile = profile;
        let mut game =
            Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
        game.script_mut()
            .load("Dim orb : Set orb = Saucer.CreateSizedBallWithMass(18, 4)")
            .unwrap();
        let engine = game.engine.borrow();
        assert_eq!(engine.physics_profile(), profile);
        let ball = &engine.balls[0];
        assert_eq!(ball.physics_profile, profile);
        assert_eq!(ball.mass, 4.0);
        assert_eq!(ball.radius, 18.0);
    }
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
