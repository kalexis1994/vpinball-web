//! Rigid surface timing from VPX LineSeg, Hit3DPoly and HitPlane.

use vpw_math::{Vec2, Vec3};
use vpw_physics::{
    PhysicsProfile::{self, V10_8, V10_9},
    ball::Ball,
    collision::Material,
    constants::{C_CONTACTVEL, PHYS_FACTOR, PHYS_TOUCH},
    engine::{Engine, Shape},
    shapes::{HitPlane, HitPoly, LineSeg},
};

const RADIUS: f32 = 25.0;

fn ball(profile: PhysicsProfile) -> Ball {
    let mut ball = Ball::new(Vec3::new(RADIUS, 0.0, RADIUS), RADIUS);
    ball.physics_profile = profile;
    ball
}

fn wall() -> LineSeg {
    LineSeg::new(
        Vec2::new(0.0, 50.0),
        Vec2::new(0.0, -50.0),
        0.0,
        100.0,
        Material::default(),
    )
}

fn platform(height: f32) -> HitPoly {
    HitPoly::new(
        vec![
            Vec3::new(0.0, -50.0, height),
            Vec3::new(0.0, 50.0, height),
            Vec3::new(50.0, 50.0, height),
            Vec3::new(50.0, -50.0, height),
        ],
        Material::default(),
    )
    .unwrap()
}

fn floor(height: f32) -> HitPlane {
    HitPlane {
        normal: Vec3::Z,
        d: height,
        material: Material::default(),
    }
}

#[test]
fn shallow_slow_approach_produces_immediate_support_only_in_10_9() {
    for profile in [V10_8, V10_9] {
        let mut ball = ball(profile);
        ball.pos.x += 0.03125;
        ball.pos.z += 0.03125;
        ball.vel = Vec3::new(-C_CONTACTVEL, 1.0, -C_CONTACTVEL);
        for hit in [
            wall().hit_test(&ball, PHYS_FACTOR),
            platform(0.0).hit_test(&ball, PHYS_FACTOR),
        ] {
            if profile == V10_8 {
                assert!(hit.is_none());
            } else {
                let hit = hit.unwrap();
                assert!(hit.is_contact);
                assert_eq!(hit.hit_time, 0.0);
                assert_eq!(hit.hit_org_normal_velocity, -C_CONTACTVEL);
            }
        }
    }
}

#[test]
fn fast_polygon_hit_uses_the_time_and_position_at_impact() {
    let mut ball = ball(V10_9);
    ball.pos.z += 0.03125;
    ball.vel.z = -0.5;
    let face = platform(0.0);
    assert!(face.hit_test(&ball, 0.05).is_none());
    let hit = face.hit_test(&ball, PHYS_FACTOR).unwrap();
    assert!(!hit.is_contact);
    assert_eq!(hit.hit_time, 0.0625);
    ball.pos.x = 49.99;
    ball.vel.x = 1.0;
    assert!(face.hit_test(&ball, PHYS_FACTOR).is_none());

    // A segment still resolves a fast hit inside the band immediately.
    ball.pos.x = RADIUS + 0.03125;
    ball.vel.x = -0.5;
    let hit = wall().hit_test(&ball, PHYS_FACTOR).unwrap();
    assert_eq!(hit.hit_time, 0.0);
    assert!(!hit.is_contact);
}

#[test]
fn contact_band_includes_both_plane_limits_but_excludes_the_lower_polygon_limit() {
    let ball = ball(V10_9);
    // Offset the surface instead of the ball to preserve exact f32 limits.
    for height in [-PHYS_TOUCH, PHYS_TOUCH, 2.0 * PHYS_TOUCH] {
        let plane = floor(height).hit_test(&ball, PHYS_FACTOR).unwrap();
        let poly = platform(height).hit_test(&ball, PHYS_FACTOR).unwrap();
        assert_eq!(plane.is_contact, height <= PHYS_TOUCH);
        assert_eq!(poly.is_contact, height < PHYS_TOUCH);
        assert_eq!(plane.hit_time, 0.0);
        assert_eq!(poly.hit_time, 0.0);
    }
}

#[test]
fn adjacent_platforms_assign_the_shared_edge_to_one_face() {
    let mut ball = ball(V10_9);
    let lower = platform(0.0);
    let mut upper = lower.clone();
    for vertex in &mut upper.verts {
        vertex.y += 100.0;
    }
    for y in [49.99, 50.0, 50.01] {
        ball.pos.y = y;
        assert_eq!(lower.hit_test(&ball, PHYS_FACTOR).is_some(), y <= 50.0);
        assert_eq!(upper.hit_test(&ball, PHYS_FACTOR).is_some(), y > 50.0);
    }
}

#[test]
fn embedded_ball_clears_the_plane_after_one_step_even_beyond_the_wall_displacement_cap() {
    for normal in [Vec3::Z, -Vec3::Z, Vec3::X] {
        for speed in [0.0, -0.05, -2.0] {
            let plane = HitPlane {
                normal,
                ..floor(10.0)
            };
            let mut engine = Engine::with_profile(vec![Shape::Plane(plane)], Vec3::ZERO, V10_9);
            let mut ball = Ball::new(normal * (10.0 + RADIUS - 12.0), RADIUS);
            ball.vel = normal * speed;
            engine.add_ball(ball);
            engine.step();
            let gap = normal.dot(engine.balls[0].pos) - RADIUS - 10.0;
            assert!((0.0..=0.21).contains(&gap), "gap {gap} at speed {speed}");
        }
    }
}
