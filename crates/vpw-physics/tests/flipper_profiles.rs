//! Profile cases from VPX test-physics-profile, test-physics-defects and
//! test-flipper-zero-stop. Exercise the same engine binding as a loaded table.
use vpw_math::Vec3;
use vpw_physics::{
    PhysicsProfile::{self, V10_8, V10_9},
    ball::Ball,
    collision::CollisionEvent,
    constants::PHYS_FACTOR,
    engine::{Engine, Shape},
    flipper::{Flipper, FlipperParams},
};

fn mover(profile: PhysicsProfile, base: f32, tip: f32, length: f32) -> Flipper {
    let f = Flipper::new(FlipperParams {
        base_radius: base,
        end_radius: tip,
        flipper_radius: length,
        ..Default::default()
    });
    Engine::with_profile(vec![Shape::Flipper(f)], Vec3::ZERO, profile)
        .flipper(0)
        .unwrap()
        .clone()
}

fn near(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 1e-5 * expected.abs().max(1.0),
        "{actual} vs {expected}"
    );
}

#[test]
fn inertia_tracks_the_hull_and_round_trips_script_mass() {
    // Reference values from numerical area integration of x² + y² over the hull.
    for (r, t, l, shape) in [
        (21.5, 13.0, 130.0, 5055.117),
        (30.0, 15.0, 80.0, 1938.5),
        (20.0, 20.0, 130.0, 6542.608),
        (30.0, 10.0, 20.0, 450.0),
    ] {
        for p in [V10_8, V10_9] {
            let mut f = mover(p, r, t, l);
            let unit = if p == V10_9 { shape } else { l * l / 3.0 };
            near(f.inertia, unit);
            f.set_mass(2.75);
            near(f.mass(), 2.75);
            near(f.inertia, unit * 2.75);
        }
    }
}

#[test]
fn kick_and_recoil_use_the_same_moment() {
    for (p, i) in [(V10_8, 6400.0 / 3.0), (V10_9, 1938.5)] {
        let mut f = mover(p, 30.0, 15.0, 80.0);
        f.material.elasticity = 0.8;
        f.material.elasticity_falloff = 0.0;
        f.material.friction = 0.0;
        let s = 15.0_f32 / 80.0;
        let n = Vec3::new((1.0 - s * s).sqrt(), -s, 0.0);
        let arm = 40.0 * n.x;
        let mut ball = Ball::new(
            n * 55.0 + Vec3::new(n.y, -n.x, 0.0) * arm + Vec3::Z * 25.0,
            25.0,
        );
        ball.physics_profile = p;
        f.angle_speed = 0.005;
        f.angular_momentum = f.angle_speed * f.inertia;
        f.collide(
            &mut ball,
            &CollisionEvent {
                hit_normal: n,
                ..Default::default()
            },
        );
        let impulse = 1.8 * arm * 0.005 / (1.0 + arm * arm / i);
        near(ball.vel.dot(n), impulse);
        near(f.angle_speed, 0.005 - impulse * arm / i);
    }
}

fn on_face(p: PhysicsProfile) -> (Flipper, Ball, CollisionEvent) {
    let mut f = mover(p, 20.0, 20.0, 130.0);
    f.update_velocities();
    assert!(f.in_contact);
    let mut b = Ball::new(Vec3::new(45.0, -60.0, 25.0), 25.0);
    b.physics_profile = p;
    let c = f.hit_test(&b, PHYS_FACTOR).unwrap();
    assert!(c.is_contact);
    (f, b, c)
}

#[test]
fn swinging_face_acceleration_includes_the_rotating_gap_in_109() {
    for p in [V10_8, V10_9] {
        let (mut f, mut b, c) = on_face(p);
        f.in_contact = false;
        f.material.friction = 0.0;
        f.angle_speed = 0.1;
        f.angular_momentum = f.angle_speed * f.inertia;
        b.vel.x = 6.0; // same normal speed as the face at a lever arm of 60
        f.contact(&mut b, &c, PHYS_FACTOR, Vec3::ZERO);
        let gap = if p == V10_9 {
            0.2 + 25.0 * 0.1 * 0.1
        } else {
            0.2
        };
        let impulse = gap * PHYS_FACTOR / (1.0 + 3600.0 / f.inertia);
        near(b.vel.x, 6.0 + impulse);
        near(f.angle_speed, 0.1 - 60.0 * impulse / f.inertia);
    }
}

#[test]
fn static_friction_uses_the_profile_sign_of_the_arm_response() {
    for p in [V10_8, V10_9] {
        let (mut f, mut b, c) = on_face(p);
        f.in_contact = false;
        f.material.friction = 1.0;
        f.contact(&mut b, &c, PHYS_FACTOR, Vec3::new(-1.0, 0.2, 0.0));
        let sign = if p == V10_9 { 1.0 } else { -1.0 };
        near(
            b.vel.y,
            -0.2 * PHYS_FACTOR / (3.5 + sign * 400.0 / f.inertia),
        );
    }
}

#[test]
fn spinning_ball_retains_support_on_a_modern_flipper() {
    for p in [V10_8, V10_9] {
        let (mut f, mut b, c) = on_face(p);
        b.angular_momentum = Vec3::Z * b.inertia();
        f.material.friction = 0.0;
        f.contact(&mut b, &c, PHYS_FACTOR, -Vec3::X);
        near(b.vel.x, if p == V10_9 { PHYS_FACTOR } else { 0.0 });
        near(f.angle_speed, 0.0);
    }
}

#[test]
fn a_stop_holds_until_the_opposing_torque_exceeds_the_coil() {
    for load in [0.5, 5.0] {
        let (mut f, mut b, mut c) = on_face(V10_9);
        // Left face pushes away from the lower stop. After one tick the
        // coil supplies 73.33 torque, between the two test loads (30, 300).
        b.pos.x = -45.0;
        c.hit_normal = -Vec3::X;
        f.contact(&mut b, &c, PHYS_FACTOR, load * Vec3::X);
        if load < 1.0 {
            near(b.vel.x, -load * PHYS_FACTOR);
            assert_eq!(f.angle_speed, 0.0);
        } else {
            assert!(f.angle_speed > 0.0);
            assert!(b.vel.x > -load * PHYS_FACTOR && b.vel.x < 0.0);
        }
    }
}

#[test]
fn sliding_friction_removes_slip_at_a_held_stop_within_the_impulse_limit() {
    for mu in [0.0, 0.05, 1.0] {
        let (mut f, mut b, c) = on_face(V10_9);
        f.material.friction = mu;
        b.vel.y = 0.07;
        f.contact(&mut b, &c, PHYS_FACTOR, -Vec3::X);
        near(b.vel.y, 0.07 - (mu * PHYS_FACTOR).min(0.07 / 3.5));
        near(f.angle_speed, 0.0);
    }
}

#[test]
fn zero_angle_stop_lands_exactly_and_rebounds_in_both_directions() {
    for sign in [1.0, -1.0] {
        let mut f = Flipper::new(FlipperParams {
            angle_end: sign,
            ..Default::default()
        });
        f.angle_cur = sign * f32::from_bits(0x3c5626b9);
        let speed = sign * f32::from_bits(0xbeca374d);
        f.angle_speed = speed;
        f.angular_momentum = speed * f.inertia;
        let t = f.stop_time().unwrap();
        f.update_displacements(t);
        assert_eq!(f.angle_cur, 0.0);
        near(f.angle_speed, -0.3 * speed);
        assert!(f.stop_time().unwrap() > t);
    }
}

#[test]
fn cycle_uses_the_remaining_time_after_rebound() {
    let mut f = Flipper::new(FlipperParams::default());
    f.angle_cur = 0.01;
    f.angle_speed = -0.2;
    f.angular_momentum = f.angle_speed * f.inertia;
    let mut engine = Engine::new(vec![Shape::Flipper(f)], Vec3::ZERO);
    engine.simulate_cycle(0.1);
    let f = engine.flipper(0).unwrap();
    near(f.angle_speed, 0.06);
    near(f.angle_cur, 0.003);
}
