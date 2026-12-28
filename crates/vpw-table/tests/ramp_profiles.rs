//! Regressions from VPX test-physics-profile (issue 222) and test-physics-engine.
use vpin::vpx::{
    VPX,
    gameitem::{
        GameItemEnum,
        dragpoint::DragPoint,
        ramp::{Ramp, RampType},
    },
};
use vpw_math::{Vec2, Vec3};
use vpw_physics::{
    PhysicsProfile::{self, V10_8, V10_9},
    ball::Ball,
    collision::Material,
    constants::GRAVITYCONST,
    engine::{Engine, Shape},
    shapes::{HitLine3D, HitLineZ, HitTriangle},
};
use vpw_table::physics::build_for_profile;

fn table(top: f32, bottom: f32) -> VPX {
    let mut t = VPX::default();
    t.gamedata.left = 0.0;
    t.gamedata.right = 1000.0;
    t.gamedata.top = 0.0;
    t.gamedata.bottom = 2000.0;
    t.gamedata.glass_top_height = top;
    t.gamedata.glass_bottom_height = Some(bottom);
    t
}

fn point(x: f32, y: f32) -> DragPoint {
    DragPoint {
        x,
        y,
        ..Default::default()
    }
}
fn ramp() -> Ramp {
    Ramp {
        name: "TestRamp".into(),
        ramp_type: RampType::Flat,
        height_bottom: 0.0,
        height_top: 105.0,
        width_bottom: 115.0,
        width_top: 65.0,
        left_wall_height: 60.0,
        right_wall_height: 60.0,
        is_collidable: true,
        overwrite_physics: Some(true),
        elasticity: 0.3,
        friction: 0.3,
        scatter: 0.0,
        drag_points: vec![point(500.0, 1400.0), point(500.0, 600.0)],
        ..Default::default()
    }
}

fn with_ramp(r: Ramp) -> VPX {
    let mut v = table(280.0, 280.0);
    v.gameitems.push(GameItemEnum::Ramp(r));
    v
}

fn engine(v: &VPX, p: PhysicsProfile, pos: Vec3, vel: Vec3) -> Engine {
    let mut e = Engine::with_profile(build_for_profile(v, p).shapes, -Vec3::Z * GRAVITYCONST, p);
    let mut ball = Ball::new(pos, 25.0);
    ball.vel = vel;
    e.add_ball(ball);
    e
}

#[test]
fn ramp_colliders_resolve_local_named_and_missing_materials() {
    use vpin::vpx::material::Material as TableMaterial;

    for (overwrite, name, expected) in [
        (Some(false), None, (0.0, 0.0, 0.0)),
        (Some(false), Some(""), (0.0, 0.0, 0.0)),
        (Some(false), Some("missing"), (0.0, 0.0, 0.0)),
        (Some(false), Some("sTeEl"), (0.45, 0.08, 5.0)),
        (Some(true), Some("Steel"), (0.3, 0.3, 2.0)),
        (None, Some("Steel"), (0.3, 0.3, 2.0)),
    ] {
        let mut part = ramp();
        part.material = "Steel".into();
        part.overwrite_physics = overwrite;
        part.physics_material = name.map(String::from);
        part.scatter = 2.0;
        let mut table = with_ramp(part);
        table.gamedata.friction = 0.2;
        let mut steel = TableMaterial::default();
        steel.name = "Steel".into();
        steel.elasticity = 0.45;
        steel.elasticity_falloff = 0.1;
        steel.friction = 0.08;
        steel.scatter_angle = 5.0;
        table.gamedata.materials = Some(vec![steel]);

        for profile in [V10_8, V10_9] {
            let collision = build_for_profile(&table, profile);
            assert!(collision.shapes_of(0).next().is_some());
            for i in collision.shapes_of(0) {
                let m = collision.shapes[i].material();
                assert_eq!(
                    (m.elasticity, m.friction, m.scatter, m.elasticity_falloff),
                    (expected.0, expected.1, f32::to_radians(expected.2), 0.0),
                    "{profile:?} overwrite={overwrite:?} material={name:?} shape={i}"
                );
            }
        }
    }
}

#[test]
fn launch_clears_a_long_incline_above_a_high_friction_playfield() {
    // Isolate the energy loss observed in Apollo 13 with an empty MAPH.
    let mut lane = ramp();
    lane.height_bottom = 60.0;
    lane.height_top = 155.0;
    lane.width_bottom = 52.0;
    lane.width_top = 52.0;
    lane.drag_points = vec![point(500.0, 1750.0), point(500.0, 80.0)];
    lane.overwrite_physics = Some(false);
    lane.physics_material = Some(String::new());
    let mut table = with_ramp(lane);
    table.gamedata.friction = 0.2;
    for profile in [V10_8, V10_9] {
        let collision = build_for_profile(&table, profile);
        let gravity = Engine::gravity_from_slope(6.0, 1.762985);
        let mut engine = Engine::with_profile(collision.shapes, gravity, profile);
        let mut ball = Ball::new(Vec3::new(500.0, 1740.0, 85.7), 25.0);
        ball.vel.y = -35.0;
        engine.add_ball(ball);
        for _ in 0..1600 {
            engine.step();
            if engine.balls[0].pos.y <= 80.0 {
                break;
            }
        }
        let ball = &engine.balls[0];
        assert!(
            ball.pos.y <= 80.0 && ball.pos.z > 175.0 && ball.vel.y < 0.0,
            "{profile:?} position={:?} velocity={:?}",
            ball.pos,
            ball.vel
        );
    }
}

#[test]
fn vpx_222_on_and_under_the_same_raised_section() {
    let v = with_ramp(ramp());
    for p in [V10_8, V10_9] {
        for on_ramp in [false, true] {
            let height = if on_ramp { 94.5 } else { 0.0 };
            let mut e = engine(
                &v,
                p,
                Vec3::new(520.0, 680.0, height + 25.0),
                Vec3::X * 300.0,
            );
            let crossed = (0..2000).any(|_| {
                e.step();
                let pos = e.balls[0].pos;
                assert!(pos.is_finite());
                let t = ((1400.0 - pos.y) / 800.0).clamp(0.0, 1.0);
                pos.x > 500.0 + 0.5 * (115.0 - 50.0 * t) && (!on_ramp || pos.z > 60.0)
            });
            // VPX explicitly retains the swapped height windows on 10.8.
            assert_eq!(crossed, on_ramp == (p == V10_8), "{p:?} on_ramp={on_ramp}");
        }
    }
}

#[test]
fn sloped_cabinet_closes_both_sides_at_either_high_end() {
    for p in [V10_8, V10_9] {
        for (top, bottom, y) in [(210.0, 100.0, 200.0), (100.0, 210.0, 1800.0)] {
            let v = table(top, bottom);
            for sign in [-1.0, 1.0] {
                let mut e = engine(&v, p, Vec3::new(500.0, y, 160.0), Vec3::X * (sign * 400.0));
                assert!((0..20).any(|_| {
                    e.step();
                    let b = &e.balls[0];
                    assert!((0.0..=1000.0).contains(&b.pos.x));
                    b.vel.x * sign < 0.0
                }));
            }
        }
    }
}

#[test]
fn cover_plane_meets_the_two_measured_glass_heights() {
    for (top, bottom) in [(210.0, 100.0), (100.0, 210.0), (180.0, 180.0)] {
        let c = build_for_profile(&table(top, bottom), V10_9);
        let Shape::Plane(glass) = &c.shapes[1] else {
            panic!()
        };
        assert!(glass.normal.z < 0.0);
        for pt in [Vec3::new(0.0, 0.0, top), Vec3::new(1000.0, 2000.0, bottom)] {
            assert!((glass.normal.dot(pt) - glass.d).abs() < 1e-4);
        }
        assert_eq!(c.shapes.len(), if top == bottom { 6 } else { 8 });
        assert!(c.owners.iter().all(Option::is_none));
    }
}

#[test]
fn modern_panels_follow_both_edges_uphill_and_downhill() {
    for down in [false, true] {
        let mut r = ramp();
        if down {
            std::mem::swap(&mut r.height_top, &mut r.height_bottom);
        }
        let c = build_for_profile(&with_ramp(r), V10_9);
        let walls: Vec<_> = c
            .shapes_of(0)
            .filter_map(|i| match &c.shapes[i] {
                Shape::Triangle(tri) if tri.normal.z.abs() < 1e-6 => Some(tri),
                _ => None,
            })
            .collect();
        assert_eq!(walls.len(), 8);
        for t in [0.05, 0.25, 0.5, 0.75, 0.95] {
            let y = 1400.0 - 800.0 * t;
            let z = if down { 105.0 * (1.0 - t) } else { 105.0 * t };
            for sign in [-1.0, 1.0] {
                let edge = 500.0 + sign * (57.5 - 25.0 * t);
                for direction in [-1.0, 1.0] {
                    for (dz, hit) in [
                        (-5.0, false),
                        (5.0, true),
                        (30.0, true),
                        (55.0, true),
                        (65.0, false),
                    ] {
                        let mut ball =
                            Ball::new(Vec3::new(edge - direction * 10.0, y, z + dz), 2.0);
                        ball.vel.x = direction * 100.0;
                        assert_eq!(
                            walls.iter().any(|w| w.hit_test(&ball, 0.2).is_some()),
                            hit,
                            "down={down} t={t} side={sign} direction={direction} z={dz}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn ramp_floor_blocks_from_above_and_below() {
    let mut r = ramp();
    r.height_bottom = 100.0;
    r.height_top = 100.0;
    let v = with_ramp(r);
    for p in [V10_8, V10_9] {
        for sign in [-1.0, 1.0] {
            let mut e = engine(
                &v,
                p,
                Vec3::new(500.0, 1000.0, 100.0 - sign * 40.0),
                Vec3::Z * (sign * 100.0),
            );
            e.simulate_cycle(0.25);
            assert!(e.balls[0].vel.z * sign < 0.0, "{p:?} direction={sign}");
        }
    }
}

#[test]
fn edge_overlap_and_thin_triangle_cutoff_depend_on_profile() {
    let mat = Material::default();
    let z = HitLineZ {
        xy: Vec2::ZERO,
        z_low: 0.0,
        z_high: 100.0,
        material: mat,
    };
    let edge = HitLine3D::new(Vec3::ZERO, Vec3::Y * 100.0, mat).unwrap();
    for p in [V10_8, V10_9] {
        let mut b = Ball::new(Vec3::new(24.0, 0.0, 50.0), 25.0);
        b.physics_profile = p;
        b.vel.x = -40.0;
        let expected = if p == V10_9 { Some(0.0) } else { None };
        assert_eq!(z.hit_test(&b, 0.1).map(|c| c.hit_time), expected);
        b.pos = Vec3::new(24.0, 50.0, 0.0);
        assert_eq!(edge.hit_test(&b, 0.1).map(|c| c.hit_time), expected);
        for thickness in [0.001, 0.05, 0.051] {
            let verts = [
                Vec3::ZERO,
                Vec3::X * 1000.0,
                Vec3::new(400.0, thickness, 0.0),
            ];
            assert_eq!(
                HitTriangle::for_profile(verts, mat, p).is_some(),
                p == V10_8 || thickness > 0.05
            );
        }
    }
}

#[test]
fn wire_panels_preserve_asymmetric_heights_and_owner() {
    for (kind, left, right) in [
        (RampType::ThreeWireLeft, 62.0, 18.5),
        (RampType::ThreeWireRight, 18.5, 62.0),
        (RampType::TwoWire, 31.0, 31.0),
        (RampType::FourWire, 62.0, 62.0),
    ] {
        let mut r = ramp();
        r.height_bottom = 80.0;
        r.height_top = 80.0;
        r.ramp_type = kind;
        r.wire_distance_x = 40.0;
        r.elasticity = 0.65;
        let c = build_for_profile(&with_ramp(r), V10_9);
        let mut heights = [0.0_f32; 2];
        for i in c.shapes_of(0) {
            assert_eq!(c.shapes[i].material().elasticity, 0.65);
            if let Shape::Triangle(tri) = &c.shapes[i]
                && tri.normal.z.abs() < 1e-6
            {
                let side = usize::from(tri.verts[0].x > 500.0);
                heights[side] = heights[side].max(tri.bbox().max.z - 80.0);
            }
        }
        assert_eq!(heights, [left, right]);
    }
}

#[test]
fn exposed_edges_and_bends_are_sealed_but_flat_panel_seams_are_not() {
    for bend in [false, true] {
        let mut r = ramp();
        r.width_top = 100.0;
        r.width_bottom = 100.0;
        r.drag_points
            .insert(1, point(if bend { 580.0 } else { 500.0 }, 1000.0));
        for point in &mut r.drag_points {
            point.smooth = false;
        }
        let c = build_for_profile(&with_ramp(r), V10_9);
        let poles = c
            .shapes_of(0)
            .filter(|&i| match &c.shapes[i] {
                Shape::Line3D(line) => {
                    let (a, b) = line.endpoints();
                    a.truncate().distance(b.truncate()) < 0.01 && (a.z - b.z).abs() > 59.9
                }
                _ => false,
            })
            .count();
        assert_eq!(poles, if bend { 6 } else { 4 });
    }
}

#[test]
fn absent_and_disabled_walls_leave_the_lane_open() {
    for enabled in [true, false] {
        let mut r = ramp();
        r.left_wall_height = 0.0;
        r.right_wall_height = 0.0;
        r.is_collidable = enabled;
        let c = build_for_profile(&with_ramp(r), V10_9);
        assert_eq!(c.shapes_of(0).count(), if enabled { 8 } else { 0 });
        assert!(
            c.shapes_of(0)
                .all(|i| !matches!(&c.shapes[i],Shape::Triangle(tri) if tri.normal.z==0.0))
        );
    }
}
