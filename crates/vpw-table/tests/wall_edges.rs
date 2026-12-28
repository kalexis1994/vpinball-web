//! A wall face and its horizontal edges must not trap a ball in the gap
//! between two walls at different elevations.
use vpin::vpx::{
    VPX,
    gameitem::{GameItemEnum, dragpoint::DragPoint, wall::Wall},
};
use vpw_math::Vec3;
use vpw_physics::{
    PhysicsProfile::{self, V10_8, V10_9},
    ball::Ball,
    engine::{Engine, Shape},
};
use vpw_table::physics::build_for_profile;

fn wall(
    points: [(f32, f32); 4],
    bottom: f32,
    top: f32,
    elasticity: f32,
    friction: f32,
) -> GameItemEnum {
    GameItemEnum::Wall(Wall {
        height_bottom: bottom,
        height_top: top,
        elasticity,
        elasticity_falloff: Some(if bottom == 0.0 { 0.13 } else { 0.0 }),
        friction,
        scatter: 0.0,
        overwrite_physics: Some(true),
        is_collidable: true,
        drag_points: points
            .into_iter()
            .map(|(x, y)| DragPoint {
                x,
                y,
                smooth: false,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    })
}

fn table() -> VPX {
    let mut table = VPX::default();
    table.gamedata.right = 1000.0;
    table.gamedata.bottom = 2000.0;
    table.gamedata.glass_top_height = 400.0;
    table.gamedata.glass_bottom_height = Some(400.0);
    // Local segments of Wall030 and Wall735 in Apollo 13. The edges
    // are about 49 units apart horizontally but 10 apart vertically.
    table.gameitems.push(wall(
        [
            (710.8245, 1597.7103),
            (711.55444, 1446.5177),
            (701.0, 1446.5177),
            (700.0, 1597.7103),
        ],
        0.0,
        50.0,
        0.85,
        0.9,
    ));
    table.gameitems.push(wall(
        [
            (760.3786, 1462.8013),
            (760.38275, 1503.2701),
            (780.0, 1503.2701),
            (780.0, 1462.8013),
        ],
        60.0,
        125.0,
        0.1,
        0.0,
    ));
    table
}

fn replay(profile: PhysicsProfile) -> Engine {
    let shapes = build_for_profile(&table(), profile).shapes;
    let mut engine =
        Engine::with_profile(shapes, Engine::gravity_from_slope(6.0, 1.762985), profile);
    let mut ball = Ball::new(Vec3::new(735.48566, 1484.1409, 62.302696), 25.0);
    ball.vel = Vec3::new(-0.31855, -0.000066, -2.57278);
    engine.add_ball(ball);
    engine
}

#[test]
fn ball_can_descend_between_staggered_wall_edges() {
    for profile in [V10_8, V10_9] {
        let mut engine = replay(profile);
        for _ in 0..50 {
            engine.step();
        }
        let ball = &engine.balls[0];
        assert!(
            (25.0..50.0).contains(&ball.pos.z),
            "{profile:?}: {:?}",
            ball.pos
        );
        assert!(
            ball.pos.x > 735.0 && ball.pos.x < 760.0,
            "{profile:?}: {:?}",
            ball.pos
        );
        for _ in 0..200 {
            engine.step();
        }
        assert!((24.0..27.0).contains(&engine.balls[0].pos.z));
    }
}

#[test]
fn face_uses_height_at_impact_and_keeps_the_uncovered_base() {
    let collision = build_for_profile(&table(), V10_9);
    let face = collision
        .shapes_of(0)
        .find_map(|index| match &collision.shapes[index] {
            Shape::Line(line) if line.normal.x > 0.99 => Some(line),
            _ => None,
        })
        .unwrap();
    let mut ball = Ball::new(Vec3::new(740.0, 1484.0, 49.0), 25.0);
    ball.physics_profile = V10_9;
    ball.vel = Vec3::new(-10.0, 0.0, 10.0);
    assert!(face.hit_test(&ball, 1.0).is_none());
    ball.pos.z = 51.0;
    ball.vel.z = -10.0;
    assert!(face.hit_test(&ball, 1.0).is_some());
    ball.pos.z = -1.0;
    ball.vel.z = 0.0;
    assert!(face.hit_test(&ball, 1.0).is_some());
    // A standalone segment has no rim to take over the collision.
    let bare = vpw_physics::shapes::LineSeg::new(face.v1, face.v2, 0.0, 50.0, face.material);
    ball.pos.z = 60.0;
    assert!(bare.hit_test(&ball, 1.0).is_some());
}

#[test]
fn outside_the_face_only_the_rim_can_supply_a_modern_hit() {
    for profile in [V10_8, V10_9] {
        let collision = build_for_profile(&table(), profile);
        for (item, x, z, dx, expected_z) in
            [(0, 740.0, 60.0, -1.0, 0.4), (1, 732.0, 50.0, 1.0, -0.4)]
        {
            let mut ball = Ball::new(Vec3::new(x, 1484.0, z), 25.0);
            ball.physics_profile = profile;
            ball.vel.x = dx * 10.0;
            let hits: Vec<_> = collision
                .shapes_of(item)
                .filter_map(|i| {
                    let shape = &collision.shapes[i];
                    shape.hit_test(&ball, 1.0).map(|hit| (shape, hit))
                })
                .collect();
            assert_eq!(
                hits.iter().any(|(s, _)| matches!(s, Shape::Line(_))),
                profile == V10_8
            );
            let (_, rim) = hits
                .iter()
                .find(|(s, _)| matches!(s, Shape::Line3D(_)))
                .unwrap();
            assert!((rim.hit_normal.z - expected_z).abs() < 0.001);
        }
    }
}
