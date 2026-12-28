//! Primitives as collision, on a real table.
//!
//! A primitive is an arbitrary mesh, and on any table built in the last decade
//! it is how nearly everything solid is made — the plastics, the metal guides,
//! the toys, the habitrails. F-14 is old enough that its playfield is mostly
//! walls and ramps, which is why this was the last of the collision gaps rather
//! than the first, but it still has thirty-odd primitives that stop a ball.
//!
//! The interesting half is what is *not* built. Three flags on a primitive mean
//! three different things, and only one of them is about drawing:
//!
//! - `is_visible` is drawing, and says nothing about collision. A hidden
//!   primitive still stops the ball, in the original as here.
//! - `is_collidable` is the switch a script throws.
//! - `is_toy` is the author saying the part is scenery, and it wins over
//!   `is_collidable` (`primitive.cpp:187`).
//!
//! On F-14 that last flag does most of the work: a hundred and thirteen of a
//! hundred and forty-six primitives are toys.

use vpin::vpx::{
    VPX,
    gameitem::{GameItemEnum, primitive::Primitive},
};
use vpw_math::Vec3;
use vpw_physics::{
    ball::Ball,
    engine::{Engine, Shape},
};

fn post(x: f32) -> Primitive {
    let mut p = Primitive::default();
    p.position.x = x;
    p.position.y = 500.0;
    p.position.z = 25.0;
    p.size.x = 20.0;
    p.size.y = 20.0;
    p.size.z = 50.0;
    p.sides = 30;
    p.rot_and_tra[2] = 6.0;
    p.use_3d_mesh = false;
    p.is_visible = false;
    p.is_collidable = true;
    p.is_toy = false;
    p.overwrite_physics = Some(true);
    p.elasticity = 0.25;
    p
}

#[test]
fn invisible_posts_keep_the_captive_ball_out_of_the_trough() {
    // Two 20-unit posts 60 units apart leave less than a ball's diameter.
    // Check the whole path including the seams between the side triangles.
    let mut table = VPX::default();
    table.gamedata.right = 1000.0;
    table.gamedata.bottom = 2000.0;
    for x in [470.0, 530.0] {
        table.gameitems.push(GameItemEnum::Primitive(post(x)));
    }
    let collision = vpw_table::physics::build_with_owners(&table);
    for id in 0..2 {
        let faces = collision
            .shapes_of(id)
            .filter(|&i| matches!(collision.shapes[i], Shape::Triangle(_)))
            .count();
        assert_eq!(faces, 120);
    }
    let mut engine = Engine::new(collision.shapes, Vec3::ZERO);
    let mut ball = Ball::new(Vec3::new(500.0, 350.0, 25.0), 25.0);
    ball.vel = Vec3::Y * 5.0;
    engine.add_ball(ball);
    let mut furthest = 0.0_f32;
    for _ in 0..600 {
        engine.step();
        furthest = furthest.max(engine.balls[0].pos.y);
    }
    assert!((475.0..490.0).contains(&furthest), "reached {furthest}");
}

#[test]
fn builtins_respect_side_limits_winding_and_collision_flags() {
    let mut table = VPX::default();
    let mut minimum = post(100.0);
    minimum.sides = 0;
    let mut maximum = post(200.0);
    maximum.sides = u32::MAX;
    maximum.draw_textures_inside = true;
    let mut toy = post(300.0);
    toy.is_toy = true;
    let mut disabled = post(400.0);
    disabled.is_collidable = false;
    let mut missing_mesh = post(500.0);
    missing_mesh.use_3d_mesh = true;
    for prism in [minimum, maximum, toy, disabled, missing_mesh] {
        table.gameitems.push(GameItemEnum::Primitive(prism));
    }
    let collision = vpw_table::physics::build_with_owners(&table);
    for (id, expected) in [12, 800, 0, 0, 0].into_iter().enumerate() {
        let faces = collision
            .shapes_of(id)
            .filter(|&i| matches!(collision.shapes[i], Shape::Triangle(_)))
            .count();
        assert_eq!(faces, expected, "primitive {id}");
        if expected == 0 {
            assert_eq!(collision.shapes_of(id).count(), 0);
        }
    }
}

#[test]
fn an_explicit_playfield_replaces_only_the_ground_plane() {
    let mut table = VPX::default();
    let mut mesh = Primitive::default();
    mesh.name = "PlayField_Mesh".into();
    table.gameitems.push(GameItemEnum::Primitive(mesh));
    let collision = vpw_table::physics::build_with_owners(&table);
    assert_eq!(collision.owners.len(), collision.shapes.len());
    assert!(
        !collision
            .shapes
            .iter()
            .any(|s| matches!(s, Shape::Plane(p) if p.normal.z > 0.0))
    );
    assert!(
        collision
            .shapes
            .iter()
            .any(|s| matches!(s, Shape::Plane(p) if p.normal.z < 0.0))
    );
}

#[test]
fn an_implicit_playfield_uses_table_physics_even_with_a_named_visual_material() {
    use vpin::vpx::material::Material;

    let mut table = VPX::default();
    let mut visual = Material::default();
    visual.name = "Artwork".into();
    visual.friction = 0.0;
    table.gamedata.playfield_material = visual.name.clone();
    table.gamedata.materials = Some(vec![visual]);
    table.gamedata.friction = 0.23;
    table.gamedata.elasticity = 0.4;
    table.gamedata.elastic_falloff = 0.12;
    table.gamedata.scatter = 3.0;
    let shapes = vpw_table::physics::build(&table);
    let Shape::Plane(floor) = &shapes[0] else {
        panic!("missing ground plane")
    };
    assert_eq!(floor.material.friction, 0.23);
    assert_eq!(floor.material.elasticity, 0.4);
    assert_eq!(floor.material.elasticity_falloff, 0.12);
    assert_eq!(floor.material.scatter, 3.0_f32.to_radians());
}

/// The table, or nothing if it is not here.
///
/// It is not in the repository — a real one is over a hundred megabytes, and it
/// is somebody else's work — so every test that needs it says so and steps
/// aside. Panicking instead turns "you have not put a table in
/// `web/debug-assets/`" into a red build on every machine but one, which is
/// what it did until a CI runner tried it.
fn table_bytes() -> Option<Vec<u8>> {
    if let Some(path) = std::env::var_os("VPW_F14_TABLE") {
        return Some(std::fs::read(path).expect("Cannot read VPW_F14_TABLE"));
    }
    const PATH: &str = "../../web/debug-assets/f14.vpx";
    match std::fs::read(PATH) {
        Ok(bytes) => Some(bytes),
        Err(_) => {
            eprintln!("skipped: {PATH} is not there");
            None
        }
    }
}

fn table() -> Option<vpin::vpx::VPX> {
    let bytes = table_bytes()?;
    Some(vpin::vpx::from_bytes(&bytes).expect("a readable .vpx"))
}

/// How many shapes each game item produced, by index.
fn shapes_per_item(vpx: &vpin::vpx::VPX) -> Vec<usize> {
    let collision = vpw_table::physics::build_with_owners(vpx);
    let mut counts = vec![0usize; vpx.gameitems.len()];
    for owner in collision.owners.iter().flatten() {
        counts[*owner] += 1;
    }
    counts
}

/// The primitives that should collide do, and the ones that should not, do not.
///
/// One test rather than three, because the three answers are only meaningful
/// against each other: "some primitives produced shapes" is satisfied by a
/// build that collides with all of them, and "the toys produced none" by one
/// that collides with nothing.
#[test]
fn only_the_solid_primitives_become_shapes() {
    let Some(vpx) = table() else { return };
    let counts = shapes_per_item(&vpx);

    let (mut solid, mut toys, mut inert) = (0, 0, 0);
    for (i, item) in vpx.gameitems.iter().enumerate() {
        let GameItemEnum::Primitive(p) = item else {
            continue;
        };
        // Only imported primitives require a vertex stream in the file.
        if p.use_3d_mesh && p.read_mesh().ok().flatten().is_none() {
            continue;
        }
        if p.is_toy {
            assert_eq!(counts[i], 0, "{} is a toy and produced shapes", p.name);
            toys += 1;
        } else if !p.is_collidable {
            assert_eq!(
                counts[i], 0,
                "{} is not collidable and produced shapes",
                p.name
            );
            inert += 1;
        } else {
            assert!(
                counts[i] > 0,
                "{} should collide and produced nothing",
                p.name
            );
            solid += 1;
        }
    }

    assert!(solid > 20, "only {solid} primitives collide on F-14");
    assert!(toys > 50, "only {toys} toys, which is not this table");
    assert!(
        inert > 0,
        "no primitive is switched off, which is suspicious"
    );
}

/// A primitive's mesh becomes the same three kinds of shape a target's does.
///
/// Triangles alone leave seams: three faces meeting at a corner have a gap a
/// ball fits through, and the edges and the corners seal it.
#[test]
fn a_primitive_gets_triangles_edges_and_corners() {
    let Some(vpx) = table() else { return };
    let collision = vpw_table::physics::build_with_owners(&vpx);

    // The largest collidable primitive on the table, so the counts are big
    // enough to mean something.
    let biggest = vpx
        .gameitems
        .iter()
        .enumerate()
        .filter_map(|(i, item)| match item {
            GameItemEnum::Primitive(p) if p.is_collidable && !p.is_toy => {
                Some((i, p.read_mesh().ok().flatten()?.indices.len()))
            }
            _ => None,
        })
        .max_by_key(|&(_, n)| n)
        .expect("F-14 has collidable primitives");

    let (mut tris, mut edges, mut points) = (0, 0, 0);
    for (i, shape) in collision.shapes.iter().enumerate() {
        if collision.owners.get(i).copied().flatten() != Some(biggest.0) {
            continue;
        }
        match shape {
            Shape::Triangle(_) => tris += 1,
            Shape::Line3D(_) => edges += 1,
            Shape::Point(_) => points += 1,
            other => panic!("a primitive produced a {other:?}"),
        }
    }

    // One triangle per face, less the slivers. `HitTriangle` throws away a
    // face whose un-normalised normal is shorter than a tenth, because below
    // that the original does not trust its own arithmetic — and a real mesh has
    // some: this one loses about a tenth of its faces that way, and the
    // original loses the same ones.
    let faces = biggest.1;
    assert!(
        tris <= faces && tris > faces * 3 / 4,
        "{tris} triangles from {faces} faces: too many gone to be slivers"
    );
    assert!(edges > 0 && points > 0, "the seams are not sealed");
    assert!(
        edges < tris * 3,
        "{edges} edges for {tris} triangles means none are shared"
    );
}

/// Every triangle a primitive produces points somewhere.
///
/// `HitTriangle` refuses a sliver rather than producing one that answers hit
/// tests wrongly, so a mesh full of slivers would be a piece of scenery with
/// holes in it. This is the check that a real table's meshes survive the test.
#[test]
fn a_primitives_triangles_all_have_a_direction() {
    let Some(vpx) = table() else { return };
    let collision = vpw_table::physics::build_with_owners(&vpx);
    let mut checked = 0;
    for shape in &collision.shapes {
        if let Shape::Triangle(t) = shape {
            let length = t.normal.length();
            assert!(
                (length - 1.0).abs() < 1e-3,
                "a triangle's normal should be a unit vector and one is {length}"
            );
            checked += 1;
        }
    }
    assert!(
        checked > 5000,
        "only {checked} triangles on the whole table"
    );
}
