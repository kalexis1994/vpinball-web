use super::*;
use vpw_math::Mat4;
use vpw_table::geometry::Vertex;

fn field() -> Bounds {
    Bounds {
        min: Vec3::new(20., 10., 0.),
        max: Vec3::new(1020., 2110., 0.),
    }
}

fn primitive(min: [f32; 3], max: [f32; 3]) -> Mesh {
    Mesh {
        name: "fixture".into(),
        vertices: [min, max]
            .map(|pos| Vertex {
                pos,
                normal: [0., 0., 1.],
                uv: [0.; 2],
            })
            .to_vec(),
        indices: vec![],
        transform: Mat4::IDENTITY,
        image: String::new(),
        material: String::new(),
        visible: true,
        scenery: false,
        clamp: false,
        kind: MeshKind::Primitive,
        additive: None,
        depth_bias: 0.,
        disable_lighting: 0.,
        disable_lighting_below: 0.,
    }
}

#[test]
fn a_complete_cabinet_replaces_the_shell_only_where_visible() {
    let mut shell = primitive([-10., -30., -580.], [1050., 2140., 120.]);
    assert!(Fit::measure(field(), [&shell].into_iter()).is_none());
    shell.scenery = true;
    let fit = Fit::measure(field(), [&shell].into_iter()).unwrap();
    let cabinet = GameCabinet::build(fit, None, None);
    let batch = cabinet.append(&mut vec![], &mut vec![], 0);
    assert!(batch.visible_in(true, false));
    assert!(!batch.visible_in(true, true));
    assert!(!batch.reflected);
    shell.visible = false;
    assert!(
        !Fit::measure(field(), [&shell].into_iter())
            .unwrap()
            .room_has_body
    );
}

#[test]
fn interior_blades_keep_the_rails_and_exterior_parts_replace_individual_pieces() {
    let blades = primitive([21., 0., -50.], [1019., 2110., 220.]);
    let rail = primitive([1015., 5., 0.], [1060., 2100., 100.]);
    let bar = primitive([-20., 2090., 0.], [1060., 2150., 55.]);
    let fit = Fit::measure(field(), [&blades, &rail, &bar].into_iter()).unwrap();
    assert!(fit.trim.left_rail);
    assert!(!fit.trim.right_rail);
    assert!(!fit.trim.lock_bar);
}

#[test]
fn machine_view_keeps_the_entire_cabinet_inside_portrait_and_landscape_frames() {
    let head = Backbox::for_playfield(field());
    let fit = Fit::measure(field(), std::iter::empty()).unwrap();
    let cabinet = GameCabinet::build(fit, Some(head), None);
    assert!(cabinet.colors.len() <= 256);
    assert!(cabinet.indices.len() / 3 < 1500);
    let topper = primitive([-90., -520., 1400.], [1130., 70., 1720.]);
    let legs = primitive([0., 0., -1950.], [1030., 2150., -210.]);
    let floor = primitive([-3200., -2600., -2000.], [4200., 8500., -1900.]);
    let corners = authored_corners(field(), [&topper, &legs, &floor].into_iter());
    assert_eq!(corners.len(), 16);
    for aspect in [0.45, 0.6, 1., 16. / 9.] {
        let vp = crate::camera::Camera::for_machine(field(), head, aspect, &corners)
            .view_projection(aspect);
        for p in cabinet
            .vertices
            .iter()
            .map(|v| Vec3::from_array(v.pos))
            .chain(head.corners())
            .chain(corners.iter().copied())
        {
            let clip = vp * p.extend(1.);
            assert!(
                clip.x.abs() < clip.w && clip.y.abs() < clip.w && (0.0..=clip.w).contains(&clip.z),
                "{aspect} {clip:?}"
            );
        }
    }
}
