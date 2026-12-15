use vpw_math::Vec3;
use vpw_physics::{
    PhysicsProfile::{self, V10_8, V10_9},
    ball::{Ball, collide_balls, hit_test_balls},
    collision::{CollisionEvent, Material},
    constants::{GRAVITYCONST, PHYS_FACTOR},
    engine::Engine,
};

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} vs {expected}");
}

fn pair(profile: PhysicsProfile, speed: f32) -> (Ball, Ball) {
    let mut a = Ball::new(Vec3::ZERO, 25.0);
    a.physics_profile = profile;
    a.vel.x = speed;
    let mut b = Ball::new(Vec3::X * 50.0, 25.0);
    b.physics_profile = profile;
    (a, b)
}

#[test]
fn head_on_restitution_and_resting_cutoff() {
    for (profile, speed, expected) in [
        (V10_8, 1.0, 0.9),
        (V10_9, 1.0, 0.95),
        (V10_8, 0.2, 0.1),
        (V10_9, 0.2, 0.1),
        (V10_8, 0.25, 0.125),
        (V10_9, 0.25, 0.125),
    ] {
        let (mut a, mut b) = pair(profile, speed);
        let c = hit_test_balls(&a, &b, PHYS_FACTOR).unwrap();
        collide_balls(&mut a, &mut b, &c);
        near(a.vel.x, speed - expected);
        near(b.vel.x, expected);
    }
}

#[test]
fn only_modern_tables_raise_the_resting_cutoff_with_gravity() {
    for (profile, expected) in [(V10_8, 0.36), (V10_9, 0.2)] {
        let mut engine = Engine::with_profile(vec![], -Vec3::Z * 4.0, profile);
        let (a, b) = pair(V10_8, 0.4);
        engine.add_ball(a);
        engine.add_ball(b);
        engine.simulate_cycle(PHYS_FACTOR);
        near(engine.balls[1].vel.x, expected);
    }
}

#[test]
fn oblique_normal_uses_both_positions_at_the_time_of_impact() {
    let (a, mut b) = pair(V10_8, 10.0);
    b.pos = Vec3::new(60.0, 30.0, 0.0);
    let c = hit_test_balls(&a, &b, 3.0).unwrap();
    near(c.hit_time, 2.0);
    near(c.hit_normal.x, 0.8);
    near(c.hit_normal.y, 0.6);
}

#[test]
fn modern_pair_exchanges_spin_and_separates_by_inverse_mass() {
    for profile in [V10_8, V10_9] {
        let (mut a, mut b) = pair(profile, 10.0);
        a.mass = 4.0;
        b.pos.x -= 1.0;
        a.vel.y = 10.0;
        let c = hit_test_balls(&a, &b, PHYS_FACTOR).unwrap();
        collide_balls(&mut a, &mut b, &c);
        near(4.0 * a.vel.y + b.vel.y, 40.0);
        if profile == V10_9 {
            near(-4.0 * a.pos.x, b.pos.x - 49.0);
            near(b.vel.y, 1.52);
            assert!(a.angular_momentum.z < 0.0 && b.angular_momentum.z < 0.0);
        } else {
            near(-a.pos.x, b.pos.x - 49.0);
            near(b.vel.y, 0.0);
            near(a.angular_momentum.length(), 0.0);
        }
    }
}

#[test]
fn resting_pair_drains_overlap_without_a_bounce_or_moving_a_locked_ball() {
    for profile in [V10_8, V10_9] {
        let mut engine = Engine::with_profile(vec![], Vec3::ZERO, profile);
        let (mut a, mut b) = pair(profile, 0.0);
        a.locked = true;
        b.pos.x -= 0.15;
        let c = hit_test_balls(&a, &b, PHYS_FACTOR).unwrap();
        assert!(c.is_contact);
        engine.add_ball(a);
        engine.add_ball(b);
        for _ in 0..100 {
            engine.step();
        }
        near(engine.balls[1].pos.x, 50.0);
        near(engine.balls[1].vel.length(), 0.0);
        assert_eq!(engine.balls[0].pos, Vec3::ZERO);
    }
}

#[test]
fn resting_heavy_ball_and_sliding_friction_follow_the_table() {
    let gravity = -Vec3::Z * GRAVITYCONST;
    let contact = CollisionEvent {
        hit_normal: Vec3::Z,
        ..Default::default()
    };
    for profile in [V10_8, V10_9] {
        let (mut ball, _) = pair(profile, 0.0);
        ball.mass = 4.0;
        let factor = if profile == V10_8 { 4.0 } else { 1.0 };
        near(
            ball.surface_acceleration(Vec3::ZERO, gravity).z,
            gravity.z / factor,
        );
        ball.handle_static_contact(&contact, 0.0, PHYS_FACTOR, gravity);
        near(ball.vel.z, -gravity.z * PHYS_FACTOR * factor);
        ball.vel = Vec3::X;
        ball.apply_friction(Vec3::Z, PHYS_FACTOR, 10.0, gravity);
        near(
            ball.vel.x,
            if profile == V10_9 {
                1.0 - 1.0 / 3.5
            } else {
                1.0
            },
        );
    }
}

#[test]
fn elastic_wall_uses_the_post_restitution_friction_limit_only_in_109() {
    let material = Material {
        elasticity: 1.0,
        friction: 0.1,
        ..Default::default()
    };
    for (profile, speed) in [(V10_8, 9.9), (V10_9, 9.8)] {
        let (mut ball, _) = pair(profile, 10.0);
        ball.vel.z = -1.0;
        ball.collide_3d_wall(Vec3::Z, &material, &CollisionEvent::default(), 0.0);
        near(ball.vel.x, speed);
        near(ball.vel.z, 1.0);
    }
}
