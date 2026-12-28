//! Analytic contact points exercise the rotating tip independently of a table.
use vpw_math::Vec2;
use vpw_physics::ball::Ball;
use vpw_physics::flipper::{Flipper, FlipperParams};

fn rotating_flipper(direction: f32, stop: f32) -> Flipper {
    let mut flipper = Flipper::new(FlipperParams {
        angle_end: direction * stop,
        base_radius: 10.0,
        end_radius: 10.0,
        flipper_radius: 100.0,
        ..Default::default()
    });
    flipper.angle_speed = direction;
    flipper
}

fn ball_at_tip(angle: f32) -> (Ball, Vec2) {
    let radial = Vec2::new(angle.sin(), -angle.cos());
    // Outside the flat face, 45 degrees around the end cap.
    let normal = (radial + angle.signum() * radial.perp()).normalize();
    let center = 100.0 * radial + 20.0 * normal;
    (Ball::new(center.extend(10.0), 10.0), normal)
}

#[test]
fn tip_tracks_the_arc_and_uses_the_normal_at_impact_on_both_sides() {
    for direction in [-1.0, 1.0] {
        let flipper = rotating_flipper(direction, 1.0);
        let (ball, normal) = ball_at_tip(direction * 0.3);
        assert!(flipper.hit_test(&ball, 0.25).is_none());
        let hit = flipper
            .hit_test(&ball, 0.4)
            .expect("tip should sweep into the ball");
        assert!((hit.hit_time - 0.3).abs() < 0.001, "{hit:?}");
        assert!(hit.hit_normal.truncate().distance(normal) < 0.001);
        assert!(hit.hit_distance.abs() <= vpw_physics::constants::C_PRECISION);
    }
}

#[test]
fn motion_past_the_mechanical_stop_cannot_hit_a_ball() {
    let flipper = rotating_flipper(1.0, 0.12);
    let (ball, _) = ball_at_tip(0.3);
    assert!(flipper.hit_test(&ball, 0.4).is_none());
}

#[test]
fn a_receding_ball_does_not_repeat_a_tip_hit() {
    let mut flipper = rotating_flipper(1.0, 1.0);
    flipper.angle_speed = 0.0;
    let mut ball = Ball::new((flipper.tip_center() - Vec2::Y * 19.99).extend(10.0), 10.0);
    ball.vel.y = -2.0;
    assert!(flipper.hit_test(&ball, 0.1).is_none());
    ball.vel.y = 2.0;
    assert_eq!(flipper.hit_test(&ball, 0.1).unwrap().hit_time, 0.0);
}
