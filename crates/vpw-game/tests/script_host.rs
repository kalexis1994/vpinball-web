use std::rc::Rc;
use vpw_game::{Game, NoLibraries, Resources};

fn game(script: &str) -> Game {
    let mut table = vpin::vpx::VPX::default();
    table.gamedata.code = script.as_bytes().into();
    let mut scene = vpw_table::geometry::extract(&table);
    Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap()
}

#[test]
fn flex_scene_positions_use_script_arithmetic_and_timer_wraps_at_midnight() {
    struct LateClock;
    impl vpw_game::Clock for LateClock {
        fn now_millis(&self) -> f64 {
            0.0
        }
        fn seconds_after_midnight(&self) -> f64 {
            86_399.999
        }
    }
    let mut table = vpin::vpx::VPX::default();
    table.gamedata.code = r#"
        Dim dmd, scene, before, after
        Sub Table1_Init()
            before = Timer()
            Set dmd = CreateObject("FlexDMD.FlexDMD")
            dmd.Run = True
            Set scene = dmd.NewGroup("score")
            scene.AddActor dmd.NewFrame("combo")
            Dim i
            i = 3
            With scene.GetFrame("combo")
                .SetBounds 0,0,4,4
                .SetAlignedPosition ((i-1)*25)+14,32,7
            End With
            dmd.Stage.AddActor scene
        End Sub
        Sub Table1_KeyDown(key)
            after = Timer()
        End Sub
    "#
    .as_bytes()
    .into();
    let mut scene = vpw_table::geometry::extract(&table);
    let resources = Resources::new(Rc::new(NoLibraries)).with_clock(Rc::new(LateClock));
    let mut game = Game::load(&table, &mut scene, resources).unwrap();
    game.start().unwrap();
    game.step();
    game.step();
    game.key("KeyZ", true);
    let read = |name| game.script().get_global(name).unwrap().to_number().unwrap();
    assert!(read("before") > 86_399.);
    assert!((read("after") - 0.001).abs() < 0.00001);
    let image = game.flex_dmd().render(2).unwrap();
    assert_eq!(image[(62, 28)][0], 255);
    assert_eq!(image[(61, 28)][0], 0);
}

#[test]
fn table_sound_volume_round_trips_independently_of_output_faders() {
    let mut game = game(
        r#"
        Dim saved
        Sub Table1_Init()
            Table1.TableSoundVolume = 25
            saved = Table1.TableSoundVolume
        End Sub
    "#,
    );
    game.start().unwrap();
    assert_eq!(
        game.script().get_global("saved").unwrap().to_int().unwrap(),
        25
    );
    game.set_machine_volume(0.25);
    game.set_table_volume(0.09);
    let audio = game.audio();
    assert_eq!(audio.table_volume, 0.25);
    assert_eq!(audio.mixer.board_gain, 0.5);
    assert!((audio.mixer.voice_gain - 0.3).abs() < 1e-6);
}

#[test]
fn a_touch_drag_generates_only_one_pair_of_plunger_key_events() {
    let mut game = game(
        r#"
        Dim trace
        Sub Table1_KeyDown(ByVal key)
            If key = PlungerKey Then trace = trace & "D"
        End Sub
        Sub Table1_KeyUp(ByVal key)
            If key = PlungerKey Then trace = trace & "U"
        End Sub
    "#,
    );
    game.start().unwrap();
    game.let_go_of_plunger();
    game.hold_plunger(0.);
    game.hold_plunger(0.7);
    game.hold_plunger(1.);
    game.let_go_of_plunger();
    game.let_go_of_plunger();
    assert_eq!(
        game.script()
            .get_global("trace")
            .unwrap()
            .to_str()
            .unwrap()
            .as_ref(),
        "DU"
    );
}

#[test]
fn table_and_core_options_initialize_once_after_table_start() {
    let mut game = game(
        r#"
        Dim volumeDial, trace
        Sub Table1_Init()
            trace = "I"
        End Sub
        Sub Table1_OptionEvent(ByVal eventId)
            volumeDial = Table1.Option("Mech Volume", 0, 1, 0.01, 0.5, 1)
            trace = trace & "T" & eventId
        End Sub
        Sub vpmOptionEvent(ByVal eventId)
            trace = trace & "C" & eventId
        End Sub
    "#,
    );
    game.start().unwrap();
    game.start().unwrap();
    let script = game.script();
    assert_eq!(
        script
            .get_global("trace")
            .unwrap()
            .to_str()
            .unwrap()
            .as_ref(),
        "IT0C0"
    );
    assert_eq!(
        script
            .get_global("volumeDial")
            .unwrap()
            .to_number()
            .unwrap(),
        0.5
    );
}

#[test]
fn table_lighting_and_primitive_images_follow_the_script() {
    use vpin::vpx::gameitem::{GameItemEnum, primitive::Primitive};
    let mut table = vpin::vpx::VPX::default();
    table.gamedata.global_emission_scale = 0.2;
    table.gamedata.code = br#"Sub Table1_Init()
        Panel.Image = Panel.Image & Table1.NightDay
        Panel.Color = RGB(255, 128, 0)
        Panel.Opacity = 60
        Panel.BlendDisableLighting = 3
        StaticPanel.Image = Panel.Image
        Table1.NightDay = 0
        Table1.EnvironmentEmissionScale = 7
        Table1.Light0Emission = 255
        Table1.LightAmbient = 65280
        Table1.LightEmissionScale = 3
        Table1.LightHeight = 625
        Table1.LightRange = 2200
        Table1.BloomStrength = Table1.EnvironmentEmissionScale / 10
        Table1.NightDay = 40
    End Sub"#
        .as_slice()
        .into();
    let make_panel = || Primitive {
        name: "Panel".into(),
        image: "Gi".into(),
        light_map: Some("hiddenGI".into()),
        static_rendering: false,
        use_3d_mesh: true,
        num_vertices: Some(3),
        num_indices: Some(3),
        compressed_vertices_data: Some(miniz_oxide::deflate::compress_to_vec_zlib(&[0; 96], 1)),
        compressed_indices_data: Some(miniz_oxide::deflate::compress_to_vec_zlib(
            &[0, 0, 1, 0, 2, 0],
            1,
        )),
        ..Default::default()
    };
    table.gameitems.push(GameItemEnum::Primitive(make_panel()));
    let mut panel = make_panel();
    panel.name = "StaticPanel".into();
    panel.light_map = None;
    panel.static_rendering = true;
    panel.disable_lighting_below = Some(0.0);
    table.gameitems.push(GameItemEnum::Primitive(panel));
    table
        .gameitems
        .push(GameItemEnum::Light(vpin::vpx::gameitem::light::Light {
            name: "HiddenGi".into(),
            state: None,
            state_u32: 1,
            intensity: 8.0,
            visible: Some(false),
            fade_speed_down: 1.0,
            fade_speed_up: 1.0,
            fader: None,
            ..Default::default()
        }));
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    game.apply_visibility_changes(&mut scene);
    let panel = scene
        .meshes
        .iter()
        .find(|mesh| mesh.name == "StaticPanel")
        .unwrap();
    assert_eq!(panel.disable_lighting_below, 1.0);
    assert_eq!(panel.image, "Gi20");
    let lighting = game.lighting_settings().resolve();
    assert_eq!(lighting.ambient, [0.0, 0.4, 0.0]);
    assert_eq!(lighting.emission, [1.2, 0.0, 0.0]);
    assert_eq!(lighting.env_scale, 2.8);
    assert_eq!(lighting.lights[0].z, 625.0);
    assert_eq!(lighting.range, 2200.0);
    assert_eq!(lighting.bloom_strength, 0.7);
    let index = game
        .parts()
        .iter()
        .position(|part| part.mesh.name == "Panel")
        .unwrap();
    assert_eq!(game.part_image_override(index).as_deref(), Some("Gi20"));
    let appearance = game.part_appearance(index).unwrap();
    assert_eq!(appearance.lighting, 3.0);
    assert_eq!(appearance.tint, [1.0, 128.0 / 255.0, 0.0]);
    assert_eq!(appearance.opacity, 0.6);
    game.script_mut().load("HiddenGi.State = 0.25").unwrap();
    for _ in 0..10 {
        game.step();
    }
    game.new_frame();
    assert_eq!(game.part_appearance(index).unwrap().opacity, 0.15);
    game.script_mut()
        .load("HiddenGi.IntensityScale = 0")
        .unwrap();
    assert_eq!(game.part_appearance(index).unwrap().opacity, 0.0);
}

#[test]
fn renderer_indices_survive_unnamed_meshes_and_duplicate_names() {
    use vpin::vpx::gameitem::{GameItemEnum, primitive::Primitive};
    let mut table = vpin::vpx::VPX::default();
    for name in ["", "Bat", "", "Bat", "Lamp", ""] {
        table.gameitems.push(GameItemEnum::Primitive(Primitive {
            name: name.into(),
            ..Default::default()
        }));
    }
    let mut scene = vpw_table::geometry::extract(&table);
    let game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    let items = game.items();
    assert_eq!(items.len(), 3);
    assert_eq!(
        items.iter().map(|item| item.index).collect::<Vec<_>>(),
        [1, 3, 4]
    );
    for index in 0..=table.gameitems.len() {
        let expected = items.iter().find(|item| item.index == index);
        assert!(match (expected, items.by_index(index)) {
            (Some(old), Some(new)) => Rc::ptr_eq(old, new),
            (None, None) => true,
            _ => false,
        });
    }
    assert!(items.by_index(usize::MAX).is_none());
    assert_eq!(items.get("bat").unwrap().index, 3);
}

#[test]
fn primitive_placement_aliases_share_the_same_live_transform() {
    use vpin::vpx::gameitem::{GameItemEnum, primitive::Primitive};
    let mut table = vpin::vpx::VPX::default();
    table.gameitems.push(GameItemEnum::Primitive(Primitive {
        name: "Bat".into(),
        ..Default::default()
    }));
    let mut script = String::from("Sub Table1_Init()\n");
    for (index, property) in [
        "RotX", "RotY", "RotZ", "TransX", "TransY", "TransZ", "ObjRotX", "ObjRotY", "ObjRotZ",
    ]
    .iter()
    .enumerate()
    {
        script.push_str(&format!("Bat.RotAndTra{index} = {}\nBat.{property} = Bat.{property} + 10\nBat.{property} = Bat.RotAndTra{index} + 100\n",index+1));
    }
    script.push_str("End Sub\n");
    table.gamedata.code = script.as_bytes().into();
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    assert_eq!(
        game.items().get("Bat").unwrap().placement(),
        std::array::from_fn(|i| 111.0 + i as f32)
    );
}

#[test]
fn primitive_appearance_reads_authored_values_and_accepts_live_changes() {
    use vpin::vpx::gameitem::{GameItemEnum, primitive::Primitive};
    let mut table = vpin::vpx::VPX::default();
    table.gameitems.push(GameItemEnum::Primitive(Primitive {
        name: "Panel".into(),
        alpha: Some(65.0),
        disable_lighting_top: Some(0.25),
        ..Default::default()
    }));
    table.gamedata.code = b"Sub Table1_Init()\nPanel.Opacity = Panel.Opacity - 40\nPanel.BlendDisableLighting = Panel.BlendDisableLighting * 2\nEnd Sub\n".as_slice().into();
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    assert_eq!(
        game.items().get("Panel").unwrap().primitive_appearance(),
        (0.25, 0.5)
    );
}

#[test]
fn modern_primitive_can_be_enabled_by_the_table_after_load() {
    use vpin::vpx::gameitem::{GameItemEnum, primitive::Primitive};
    use vpw_math::Vec3;
    use vpw_physics::{PhysicsProfile, ball::Ball};

    let mut table = vpin::vpx::VPX::default();
    table.gamedata.right = 1000.0;
    table.gamedata.bottom = 2000.0;
    let mut post = Primitive {
        name: "LockPost".into(),
        is_toy: false,
        is_visible: false,
        is_collidable: false,
        use_3d_mesh: false,
        sides: 16,
        ..Default::default()
    };
    post.position.x = 500.0;
    post.position.y = 500.0;
    post.position.z = 25.0;
    post.size.x = 20.0;
    post.size.y = 20.0;
    post.size.z = 50.0;
    table.gameitems.push(GameItemEnum::Primitive(post));
    table.gamedata.code = b"Sub Table1_Init()\n If Not LockPost.Collidable Then LockPost.Collidable = True\nEnd Sub\n".as_slice().into();
    let mut scene = vpw_table::geometry::extract(&table);
    scene.physics.profile = PhysicsProfile::V10_9;
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    let shoot = |game: &Game| {
        let mut engine = game.engine.borrow_mut();
        let mut ball = Ball::new(Vec3::new(500.0, 450.0, 25.0), 25.0);
        ball.vel = Vec3::Y * 10.0;
        let index = engine.add_ball(ball);
        for _ in 0..10 {
            engine.simulate_cycle(1.0);
        }
        let y = engine.balls[index].pos.y;
        engine.remove_ball(index);
        y
    };
    assert!(shoot(&game) > 540.0);
    game.start().unwrap();
    assert!(shoot(&game) < 470.0);
}

#[test]
fn modern_motion_events_and_live_gate_properties_reach_vbscript() {
    use vpin::vpx::gameitem::{GameItemEnum, gate::Gate, spinner::Spinner};
    use vpw_physics::{PhysicsProfile, engine::Shape};
    let mut table = vpin::vpx::VPX::default();
    table.gameitems.push(GameItemEnum::Gate(Gate {
        name: "Door".into(),
        two_way: true,
        is_collidable: true,
        show_bracket: false,
        length: 100.0,
        height: 55.0,
        angle_min: 0.0,
        angle_max: 1.57,
        ..Default::default()
    }));
    table.gameitems.push(GameItemEnum::Spinner(Spinner {
        name: "Rotor".into(),
        angle_min: 0.0,
        angle_max: 0.0,
        damping: 1.0,
        length: 100.0,
        height: 50.0,
        ..Default::default()
    }));
    table.gamedata.code = r#"
        Dim spins, stops, disabled
        spins = 0
        stops = 0
        Sub Table1_Init()
            Door.TwoWay = False
            Door.Friction = 1.25
            Door.Open = True
            If Not Door.Collidable Then disabled = 1
            Rotor.Damping = 0.9
        End Sub
        Sub Rotor_Spin()
            spins = spins + 1
        End Sub
        Sub Door_EOS(speed)
            If speed > 0 Then stops = stops + 1
        End Sub
    "#
    .as_bytes()
    .into();
    let mut scene = vpw_table::geometry::extract(&table);
    scene.physics.profile = PhysicsProfile::V10_9;
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    for shape in game.engine.borrow_mut().shapes_mut() {
        match shape {
            Shape::Gate(gate) => {
                assert!(!gate.two_way && !gate.enabled && gate.open);
                assert_eq!(gate.seg.material.friction, 1.25);
            }
            Shape::Spinner(vane) => {
                assert!(vane.damping < 1.0);
                vane.angle = std::f32::consts::PI - 0.001;
                vane.angle_speed = 0.1;
            }
            _ => {}
        }
    }
    for _ in 0..110 {
        game.step();
    }
    for name in ["spins", "stops", "disabled"] {
        assert_eq!(
            game.script().get_global(name).unwrap().to_int().unwrap(),
            1,
            "{name}"
        );
    }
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
fn collection_events_use_member_indices_and_respect_individual_suppression() {
    use vpin::vpx::{
        collection::Collection,
        gameitem::{GameItemEnum, timer::Timer},
    };
    let mut table = vpin::vpx::VPX::default();
    for name in ["A", "B"] {
        let mut timer = Timer {
            name: name.into(),
            ..Timer::default()
        };
        timer.timer.interval = -2;
        timer.timer.is_enabled = true;
        table.gameitems.push(GameItemEnum::Timer(timer));
    }
    for (name, members, fire, stop) in [
        ("GroupOne", vec!["B", "A"], true, false),
        ("GroupTwo", vec!["A"], true, false),
        ("Silent", vec!["B"], false, true),
    ] {
        table.collections.push(Collection {
            name: name.into(),
            items: members.into_iter().map(String::from).collect(),
            fire_events: fire,
            stop_single_events: stop,
            group_elements: false,
        });
    }
    table.gamedata.code = br#"
        Dim trace
        Sub GroupOne_Timer(idx)
            trace = trace & idx & GroupOne(idx).Name
        End Sub
        Sub GroupTwo_Timer
            trace = trace & "T"
        End Sub
        Sub A_Timer
            trace = trace & "X"
        End Sub
        Sub B_Timer
            trace = trace & "unexpected"
        End Sub
        Sub Silent_Timer(idx)
            trace = trace & "unexpected"
        End Sub
    "#
    .as_slice()
    .into();
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    game.game_sync();
    assert_eq!(
        game.script().get_global("trace").unwrap().to_str().unwrap(),
        "1ATX0B".into()
    );
}

#[test]
fn timer_phase_changes_and_replaced_animation_handlers_apply_immediately() {
    use vpin::vpx::gameitem::{GameItemEnum, timer::Timer};
    let mut table = vpin::vpx::VPX::default();
    let mut timer = Timer {
        name: "Pulse".into(),
        ..Timer::default()
    };
    timer.timer.interval = -2;
    timer.timer.is_enabled = true;
    table.gameitems.push(GameItemEnum::Timer(timer));
    table.gamedata.code = br#"
        Dim trace
        Sub Pulse_Animate
            trace = trace & "A"
        End Sub
        Sub Pulse_Timer
            If Me.Interval = -2 Then
                trace = trace & "S"
                Me.Interval = -1
            Else
                trace = trace & "F"
                Me.Interval = -2
            End If
        End Sub
    "#
    .as_slice()
    .into();
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    game.game_sync();
    game.new_frame();
    game.script_mut()
        .load(r#"Sub Pulse_Animate: trace = trace & "B": End Sub"#)
        .unwrap();
    game.game_sync();
    game.new_frame();
    assert_eq!(
        game.script()
            .get_global("trace")
            .unwrap()
            .to_str()
            .unwrap()
            .as_ref(),
        "SAFSBF"
    );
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

#[test]
fn a_trough_can_hold_the_next_ball_before_the_previous_unhit() {
    use vpin::vpx::gameitem::{GameItemEnum, kicker::Kicker};
    let mut table = vpin::vpx::VPX::default();
    table.gameitems.push(GameItemEnum::Kicker(Kicker {
        name: "Cup".into(),
        ..Default::default()
    }));
    table.gamedata.code = br#"
        Dim a, b, first, both, after, last, departed, removed, missing
        Sub Cup_UnHit
            departed = ActiveBall.ID
        End Sub
    "#
    .as_slice()
    .into();
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    game.script_mut()
        .load(
            r#"
        Set a = Cup.CreateBall
        Cup.KickXYZ 90, 4, 0, 150, 0, 0
        first = Cup.BallCntOver
        last = (Cup.LastCapturedBall Is a) And (ActiveBall Is a)
        Set b = Cup.CreateBall
        both = Cup.BallCntOver
    "#,
        )
        .unwrap();
    let outgoing = game.engine.borrow().balls[0].id;
    game.step();
    game.script_mut()
        .load(
            r#"
        after = Cup.BallCntOver
        last = last And (Cup.LastCapturedBall Is b) And (ActiveBall Is b)
        removed = Cup.DestroyBall
        missing = Cup.DestroyBall
    "#,
        )
        .unwrap();
    for (key, expected) in [
        ("first", 1),
        ("both", 2),
        ("after", 1),
        ("removed", 1),
        ("missing", 0),
        ("departed", outgoing as i32),
    ] {
        assert_eq!(
            game.script().get_global(key).unwrap().to_int().unwrap(),
            expected,
            "{key}"
        );
    }
    assert!(game.script().get_global("last").unwrap().to_bool().unwrap());
    assert_eq!(
        game.script_mut()
            .load("Set b = Cup.LastCapturedBall")
            .unwrap_err()
            .number,
        91
    );
    assert_eq!(game.engine.borrow().balls.len(), 1);
    game.script_mut().load("Set b = Cup.CreateBall").unwrap();
    game.new_ball();
    game.script_mut().load("after = Cup.BallCntOver").unwrap();
    assert_eq!(
        game.script().get_global("after").unwrap().to_int().unwrap(),
        0
    );
}

#[test]
fn inline_legacy_id_does_not_abort_initialization_or_freeze_a_drop_through_ball() {
    use vpin::vpx::gameitem::{GameItemEnum, kicker::Kicker};
    let mut table = vpin::vpx::VPX::default();
    table.gameitems.push(GameItemEnum::Kicker(Kicker {
        name: "DrainC".into(),
        fall_through: true,
        ..Default::default()
    }));
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.script_mut()
        .load(
            r#"
        DrainC.CreateSizedBallWithMass(25, 1.3).ID = 5
        DrainC.CreateBall
    "#,
        )
        .unwrap();
    let engine = game.engine.borrow();
    assert_eq!(engine.balls.len(), 2);
    assert_ne!(engine.balls[0].id, 5);
    assert_ne!(engine.balls[0].id, engine.balls[1].id);
    for b in &engine.balls {
        assert!(!b.locked);
        assert_eq!(b.pos.z, -b.radius - 5.0);
        assert_eq!(b.vel.length_squared(), 0.0);
    }
}

#[test]
fn ball_handles_survive_compaction_but_never_retarget_a_destroyed_ball() {
    use vpin::vpx::gameitem::{GameItemEnum, kicker::Kicker};
    let mut table = vpin::vpx::VPX::default();
    for name in ["FirstCup", "SecondCup"] {
        table.gameitems.push(GameItemEnum::Kicker(Kicker {
            name: name.into(),
            ..Default::default()
        }));
    }
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.script_mut()
        .load(
            r#"
        Dim a, b, allBalls, same, kind, count, current
        Set a = FirstCup.CreateBall
        Set b = SecondCup.CreateBall
        allBalls = GetBalls
        Dim enumerated, ball
        enumerated = 0
        For Each ball In GetBalls
            If ball Is allBalls(enumerated) Then enumerated = enumerated + 1
        Next
        a.Visible = False
        a.BulbIntensityScale = 0.25
        a.PlayfieldReflectionScale = 0.5
        Dim visual
        visual = Not allBalls(0).Visible And b.Visible And (allBalls(0).BulbIntensityScale = 0.25) And (allBalls(0).PlayfieldReflectionScale = 0.5)
        count = FirstCup.BallCntOver
        same = (a Is allBalls(0)) And (a Is ActiveBall)
        Dim tags
        tags = IsEmpty(ActiveBall.UserValue) And IsEmpty(b.UserValue)
        a.UserValue = 2
        b.UserValue = "mirror"
        tags = tags And (ActiveBall.uservalue = 2) And (allBalls(1).UserValue = "mirror")
        kind = TypeName(ActiveBall)
        FirstCup.DestroyBall
        current = ActiveBall.ID
        tags = tags And (ActiveBall.UserValue = "mirror")
        b.VelX = 37
    "#,
        )
        .unwrap();
    assert!(
        game.script()
            .get_global("visual")
            .unwrap()
            .to_bool()
            .unwrap()
    );
    assert_eq!(
        game.script()
            .get_global("enumerated")
            .unwrap()
            .to_int()
            .unwrap(),
        2
    );
    assert!(game.script().get_global("same").unwrap().to_bool().unwrap());
    assert!(game.script().get_global("tags").unwrap().to_bool().unwrap());
    assert_eq!(
        game.script()
            .get_global("kind")
            .unwrap()
            .to_str()
            .unwrap()
            .as_ref(),
        "IBall"
    );
    let id = game.engine.borrow().balls[0].id;
    assert_eq!(
        game.script()
            .get_global("current")
            .unwrap()
            .to_int()
            .unwrap(),
        id as i32
    );
    assert_eq!(game.engine.borrow().balls[0].vel.x, 37.0);
    assert!(game.script_mut().load("a.VelX = 99").is_err());
    assert_eq!(game.engine.borrow().balls[0].vel.x, 37.0);
    game.script_mut().load("b.ID = b.ID").unwrap();
    assert!(game.script_mut().load("b.ID = 150").is_err());
}

#[test]
fn script_lamps_preserve_fractional_state_and_animate_only_on_output_changes() {
    use vpin::vpx::gameitem::{GameItemEnum, light::Light};
    let mut table = vpin::vpx::VPX::default();
    table.gameitems.push(GameItemEnum::Light(Light {
        name: "InsertLamp".into(),
        state: None,
        state_u32: 1,
        intensity: 8.0,
        visible: Some(false),
        fade_speed_down: 1.0,
        fade_speed_up: 1.0,
        fader: None,
        ..Default::default()
    }));
    table.gamedata.code = r#"
        Dim hits, ratio, initial, scaled
        hits = 0
        Sub InsertLamp_Animate
            hits = hits + 1
            ratio = InsertLamp.GetInPlayIntensity / InsertLamp.Intensity
        End Sub
    "#
    .as_bytes()
    .into();
    let mut scene = vpw_table::geometry::extract(&table);
    let mut game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    game.start().unwrap();
    game.script_mut()
        .load("initial = InsertLamp.GetInPlayIntensity : InsertLamp.State = 0.25")
        .unwrap();
    for _ in 0..10 {
        game.step();
    }
    game.new_frame();
    game.new_frame();
    assert_eq!(
        game.script().get_global("hits").unwrap().to_int().unwrap(),
        1
    );
    assert_eq!(
        game.script()
            .get_global("initial")
            .unwrap()
            .to_number()
            .unwrap(),
        8.0
    );
    assert_eq!(
        game.script()
            .get_global("ratio")
            .unwrap()
            .to_number()
            .unwrap(),
        0.25
    );
    game.script_mut().load("InsertLamp.IntensityScale = 0.5 : InsertLamp.Intensity = 16 : scaled = InsertLamp.GetInPlayIntensity").unwrap();
    assert_eq!(
        game.script()
            .get_global("scaled")
            .unwrap()
            .to_number()
            .unwrap(),
        2.0
    );
    let scale = |game: &Game| game.items().get("InsertLamp").unwrap().lightmap_scale();
    assert_eq!(scale(&game), Some(0.25));
    game.script_mut()
        .load("InsertLamp.IntensityScale = 0")
        .unwrap();
    assert_eq!(scale(&game), Some(0.0));
    game.script_mut().load("InsertLamp.Intensity = -5").unwrap();
    assert_eq!(scale(&game), Some(0.0));
    assert!(
        game.script_mut()
            .load("ratio = 1 / InsertLamp.Intensity")
            .is_err()
    );
}

#[test]
fn table_name_light_constants_and_analog_outputs_are_available_under_option_explicit() {
    let mut table = vpin::vpx::VPX::default();
    table.gamedata.name = "MyTable".into();
    table.gamedata.code = br#"
        Option Explicit
        Dim x, y, ok
        x = 8 : y = 7
        NudgeSensorStatus x, y
        ok = (mytable.Name = "MyTable") And (MyTable.Width = Table1.Width) And (x = 0) And (y = 0) And (LightstateON = 1) And (LightStateOff = 0) And (LightStateBlinking = 2)
    "#.as_slice().into();
    let mut scene = vpw_table::geometry::extract(&table);
    let game = Game::load(&table, &mut scene, Resources::new(Rc::new(NoLibraries))).unwrap();
    assert!(game.script().get_global("ok").unwrap().to_bool().unwrap());
}
