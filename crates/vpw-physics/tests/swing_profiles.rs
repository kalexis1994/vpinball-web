//! VPX 10.9 moving plate and switch regressions.
use std::f32::consts::{FRAC_PI_2, PI};
use vpw_math::{Vec2, Vec3};
use vpw_physics::{
    PhysicsProfile,
    ball::Ball,
    collision::Material,
    engine::{Engine, Event, Shape},
    parts::{Gate, GateStyle, PivotAxis, Spinner},
};

fn axis() -> PivotAxis {
    PivotAxis {
        center: Vec2::ZERO,
        length: 100.0,
        rotation_deg: 0.0,
        height: 50.0,
        z_low: 0.0,
        angle_min: 0.0,
        angle_max: FRAC_PI_2,
        damping: 0.985,
    }
}

fn gate(two_way: bool) -> Gate {
    let mut gate = Gate::new(axis(), 0.25, two_way);
    gate.configure_leaf(GateStyle::Wire, None, Material::default());
    gate
}

fn ball(y: f32, speed: f32) -> Ball {
    let mut ball = Ball::new(Vec3::new(0.0, y, 25.0), 10.0);
    ball.vel.y = speed;
    ball
}

fn engine(part: Shape) -> Engine {
    let mut engine = Engine::with_profile(vec![part], Vec3::ZERO, PhysicsProfile::V10_9);
    engine.report_hits(0, true);
    engine
}

#[test]
fn gate_stop_follows_real_radius_mount_height_and_live_direction() {
    let mut gate = gate(false);
    let mut incoming = ball(-18.0, 12.0);
    incoming.pos.x = 33.9;
    incoming.pos.z = 4.3;
    assert!(gate.hit_test(&incoming, 1.0).is_some());
    incoming.pos.x = 34.1;
    assert!(gate.hit_test(&incoming, 1.0).is_none());
    incoming.pos.x = 0.0;
    incoming.pos.z = 4.0;
    assert!(gate.hit_test(&incoming, 1.0).is_none());
    incoming.pos.z = 25.0;
    gate.two_way = true;
    assert!(gate.hit_test(&incoming, 1.0).is_none());
    gate.two_way = false;
    gate.angle = 0.3;
    assert!(gate.hit_test(&incoming, 1.0).is_none());
    gate.angle = 0.0;
    gate.set_open(true);
    assert!(gate.hit_test(&incoming, 1.0).is_none());
    gate.set_open(false);
    assert!(gate.hit_test(&incoming, 1.0).is_some());
    gate.set_collidable(false);
    assert!(gate.hit_test(&incoming, 1.0).is_none());
}

#[test]
fn resting_stop_uses_the_tilted_tip_and_independent_leaf_depth() {
    let mut pivot = axis();
    pivot.rotation_deg = 90.0;
    pivot.angle_min = PI / 6.0;
    pivot.z_low = 5.0;
    let mut gate = Gate::new(pivot, 0.25, false);
    gate.configure_leaf(GateStyle::LongPlate, Some(20.0), Material::default());
    assert!((gate.seg.length - 32.2).abs() < 0.001);
    assert!((gate.seg.v1.x - 10.0).abs() < 0.001);
    assert!((gate.seg.z_low - (54.5 - 20.0 * (PI / 6.0).cos())).abs() < 0.001);
}

#[test]
fn fixed_leaf_reflects_a_fast_ball_without_reporting_a_crossing() {
    let mut gate = gate(true);
    gate.angle_max = 0.0;
    let incoming = ball(40.0, -50.0);
    let collision = gate.hit_test(&incoming, 1.0).unwrap();
    assert!((collision.hit_time - 0.588).abs() < 0.001);
    assert!(collision.hit_normal.y > 0.999);
    let mut engine = engine(Shape::Gate(gate));
    engine.add_ball(incoming);
    engine.simulate_cycle(1.0);
    assert!(engine.balls[0].vel.y > 0.0);
    assert!(engine.take_events().next().is_none());
}

#[test]
fn clamped_leaf_reports_penetration_only_when_not_separating() {
    let mut gate = gate(true);
    gate.angle_max = 0.0;
    let incoming = ball(9.0, -1.0);
    let collision = gate.hit_test(&incoming, 0.1).unwrap();
    assert_eq!(collision.hit_time, 0.0);
    assert!((collision.hit_distance + 1.6).abs() < 0.001);
    assert!(gate.hit_test(&ball(9.0, 1.0), 0.1).is_none());
}

#[test]
fn moving_leaf_follows_contact_before_switch_and_leaves_the_ball_free() {
    let mut engine = engine(Shape::Gate(gate(false)));
    engine.add_ball(ball(12.0, -4.0));
    engine.simulate_cycle(1.0);
    let Shape::Gate(leaf) = &engine.shapes()[0] else {
        unreachable!()
    };
    assert!(leaf.angle > 0.0 && leaf.angle_speed > 0.0);
    assert!(engine.take_events().next().is_none());
    for _ in 0..4 {
        engine.simulate_cycle(1.0);
    }
    assert_eq!(engine.balls[0].vel.y, -4.0);
    assert_eq!(
        engine
            .take_events()
            .filter(|e| matches!(e, Event::Hit { ball: 0, .. }))
            .count(),
        1
    );
}

#[test]
fn crossing_history_tracks_ball_identity_and_ignores_kicker_captures() {
    let mut engine = engine(Shape::Gate(gate(true)));
    engine.add_ball(ball(-5.0, 0.0));
    engine.add_ball(ball(5.0, 0.0));
    engine.simulate_cycle(0.1);
    engine.remove_ball(0);
    engine.balls[0].pos.y = -5.0;
    engine.simulate_cycle(0.1);
    assert!(matches!(
        engine.take_events().next(),
        Some(Event::Hit { ball: 0, .. })
    ));
    engine.balls[0].locked = true;
    engine.simulate_cycle(0.1);
    engine.balls[0].locked = false;
    engine.balls[0].pos.y = 5.0;
    engine.simulate_cycle(0.1);
    assert!(engine.take_events().next().is_none());
}

#[test]
fn spinner_axis_uses_the_plate_window_and_radius_without_blocking() {
    let mut spinner = Spinner::new(
        PivotAxis {
            angle_max: 0.0,
            ..axis()
        },
        0.4,
    );
    spinner.set_profile(PhysicsProfile::V10_9);
    let mut incoming = ball(-15.0, 12.0);
    incoming.pos.x = 59.9;
    incoming.pos.z = 90.8;
    assert!(spinner.hit_test(&incoming, 1.0).is_some());
    incoming.pos.z = 91.0;
    assert!(spinner.hit_test(&incoming, 1.0).is_none());
    incoming.pos.z = 25.0;
    incoming.pos.x = 60.1;
    assert!(spinner.hit_test(&incoming, 1.0).is_none());
    incoming.pos.x = 0.0;
    let mut engine = engine(Shape::Spinner(spinner));
    engine.add_ball(incoming);
    engine.simulate_cycle(1.0);
    assert_eq!(engine.balls[0].vel.y, 12.0);
    let Shape::Spinner(vane) = &engine.shapes()[0] else {
        unreachable!()
    };
    assert!(vane.angle_speed.abs() > 0.1);
    assert!(engine.take_events().next().is_none());
}

#[test]
fn free_spinner_pulses_once_per_inverted_crossing_in_either_direction() {
    for direction in [-1.0, 1.0] {
        let mut spinner = Spinner::new(
            PivotAxis {
                angle_max: 0.0,
                ..axis()
            },
            0.4,
        );
        spinner.angle = PI - 0.1 * direction;
        spinner.angle_speed = direction;
        let mut engine = engine(Shape::Spinner(spinner));
        for _ in 0..32 {
            engine.simulate_cycle(0.25);
        }
        assert_eq!(
            engine.take_events().collect::<Vec<_>>(),
            [Event::Spin { shape: 0 }; 2]
        );
    }
}

#[test]
fn limited_spinner_rebounds_and_reports_preimpact_speed_in_degrees() {
    let mut spinner = Spinner::new(axis(), 0.4);
    spinner.angle_speed = 1.0;
    spinner.angle = FRAC_PI_2 - 0.01;
    let mut engine = engine(Shape::Spinner(spinner));
    engine.simulate_cycle(0.1);
    assert_eq!(
        engine.take_events().collect::<Vec<_>>(),
        [Event::Limit {
            shape: 0,
            end: true,
            speed: 1.0f32.to_degrees()
        }]
    );
    let Shape::Spinner(vane) = &engine.shapes()[0] else {
        unreachable!()
    };
    assert!((vane.angle_speed + 0.405).abs() < 0.0001);
}

#[test]
fn released_stationary_gate_returns_under_gravity() {
    let mut gate = gate(false);
    gate.angle = 0.6;
    gate.update_velocities();
    assert!(gate.angle_speed < 0.0);
}
