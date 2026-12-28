//! Exercise the actual ramp in isolation so that a different launch
//! trajectory cannot hide a jam in the mesh.
use vpin::vpx::gameitem::GameItemEnum;
use vpw_math::Vec3;
use vpw_physics::{
    PhysicsProfile,
    ball::Ball,
    engine::{Engine, Shape},
};
use vpw_table::physics::build_for_profile;

#[test]
fn nested_cabinet_primitives_do_not_collide_with_playfield_balls() {
    use std::io::{Cursor, Read, Write};
    use vpin::vpx::{
        VPX,
        gameitem::{
            partgroup::{PartGroup, SpaceReference},
            primitive::Primitive,
        },
    };
    let mut table = VPX::default();
    for (name, space_reference) in [
        ("Cab", SpaceReference::Cabinet),
        ("Inner", SpaceReference::Inherit),
        ("Detail", SpaceReference::Inherit),
    ] {
        table.add_game_item(GameItemEnum::PartGroup(PartGroup {
            name: name.into(),
            space_reference,
            ..Default::default()
        }));
    }
    for name in ["Detail", "Field"] {
        table.add_game_item(GameItemEnum::Primitive(Primitive {
            name: format!("{name}Post"),
            part_group_name: Some(name.into()),
            is_collidable: true,
            is_toy: false,
            use_3d_mesh: false,
            sides: 8,
            ..Default::default()
        }));
    }
    // vpin does not write the parent field on a PartGroup yet.
    let bytes = vpin::vpx::to_bytes(&table).unwrap();
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).unwrap();
    for (index, parent) in [(1, "Cab"), (2, "Inner")] {
        let path = format!("GameStg/GameItem{index}");
        let mut data = Vec::new();
        file.open_stream(&path)
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        let mut stream = file.create_stream(&path).unwrap();
        stream.write_all(&data[..4]).unwrap();
        let size = parent.len() as u32;
        stream.write_all(&(size + 8).to_le_bytes()).unwrap();
        stream.write_all(b"GRUP").unwrap();
        stream.write_all(&size.to_le_bytes()).unwrap();
        stream.write_all(parent.as_bytes()).unwrap();
        stream.write_all(&data[4..]).unwrap();
    }
    let table = vpw_table::parse_for_play(&file.into_inner().into_inner()).unwrap();
    let collision = build_for_profile(&table, PhysicsProfile::V10_9);
    assert_eq!(collision.shapes_of(3).count(), 0);
    assert!(collision.shapes_of(4).count() > 0);
}

#[test]
fn earthshaker_ramp_passes_a_standard_ball_without_disabling_its_rim() {
    let Some(path) = std::env::var_os("VPW_EARTHSHAKER_TABLE") else {
        return;
    };
    let bytes = std::fs::read(path).unwrap();
    let mut table = vpin::vpx::from_bytes(&bytes).unwrap();
    table.gameitems.retain(|item|matches!(item,GameItemEnum::Primitive(p) if p.name.eq_ignore_ascii_case("PcentralRamp001")));
    assert_eq!(table.gameitems.len(), 1);
    for profile in [PhysicsProfile::V10_8, PhysicsProfile::V10_9] {
        let collision = build_for_profile(&table, profile);
        let shapes: Vec<_> = collision
            .shapes
            .into_iter()
            .zip(collision.owners)
            .filter_map(|(shape, owner)| (owner == Some(0)).then_some(shape))
            .collect();
        let blocked = |radius| {
            let mut ball = Ball::new(Vec3::new(234.53855, 238.3717, 150.0), radius);
            ball.physics_profile = profile;
            ball.vel = -Vec3::Z * 55.0;
            shapes.iter().any(|shape| {
                matches!(shape, Shape::Line3D(_)) && shape.hit_test(&ball, 1.0).is_some()
            })
        };
        assert!(blocked(26.0), "{profile:?} oversized ball");
        assert_eq!(
            blocked(25.0),
            profile == PhysicsProfile::V10_8,
            "{profile:?}"
        );
        if profile == PhysicsProfile::V10_9 {
            let mut engine = Engine::with_profile(shapes, -Vec3::Z * 1.8, profile);
            // Resting position observed during the seed 1 stall.
            engine.add_ball(Ball::new(Vec3::new(234.568, 238.449, 121.45), 25.0));
            for _ in 0..180 {
                engine.step();
            }
            assert!(engine.balls[0].pos.z < 95.0, "{:?}", engine.balls[0].pos);
        }
    }
}
