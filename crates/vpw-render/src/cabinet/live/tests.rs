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
fn exterior_uv_corners_read_the_correct_panel_from_both_sides() {
    let mut prints = Panels::default();
    let surfaces = [
        Surface::CabinetLeft,
        Surface::CabinetRight,
        Surface::CabinetFront,
        Surface::BackboxLeft,
        Surface::BackboxRight,
        Surface::SpeakerPanel,
    ];
    for (i, surface) in surfaces.into_iter().enumerate() {
        let (w, h) = surface.dimensions().unwrap();
        prints.insert(
            surface,
            image::RgbaImage::from_fn(w, h, |x, y| {
                image::Rgba([i as u8, (x == 0) as u8, (y == 0) as u8, 255])
            }),
        );
    }
    let fit = Fit::measure(field(), std::iter::empty()).unwrap();
    let cabinet = GameCabinet::build(fit, Some(Backbox::for_playfield(field())), Some(&prints));
    let atlas = cabinet.palette(&prints);
    let pixels = atlas.rgba.unwrap();
    for (i, surface) in surfaces.into_iter().enumerate() {
        let uv = panels::uv(surface);
        let quad = cabinet
            .vertices
            .windows(4)
            .find(|v| v[0].uv == uv[0])
            .unwrap();
        for (j, corner) in quad.iter().enumerate() {
            let [x, y] = corner.uv.map(|n| (n * 1024.) as usize);
            let offset = 4 * (1024 * y + x);
            assert_eq!(
                &pixels[offset..offset + 3],
                &[i as u8, (j == 0 || j == 3) as u8, (j < 2) as u8]
            );
        }
        let horizontal = Vec3::from_array(quad[1].pos) - Vec3::from_array(quad[0].pos);
        let normal = Vec3::from_array(quad[0].normal);
        assert!(horizontal.dot(normal.cross(Vec3::Z)) > 0.);
    }
}

#[test]
fn a_complete_cabinet_replaces_the_shell_only_where_visible() {
    let mut shell = primitive([-10., -30., -580.], [1050., 2140., 120.]);
    assert!(Fit::measure(field(), [&shell].into_iter()).is_none());
    shell.scenery = true;
    let fit = Fit::measure(field(), [&shell].into_iter()).unwrap();
    let cabinet = GameCabinet::build(fit, None, None);
    let batch = cabinet.append(&mut vec![], &mut vec![], 0).next().unwrap();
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
fn front_view_keeps_the_playfield_axis_vertical_and_the_apron_level() {
    let table = field();
    let head = Backbox::for_playfield(table);
    for aspect in [0.45, 1., 16. / 9.] {
        let camera = crate::camera::Camera::for_machine(table, head, aspect, &[]);
        let projection = camera.view_projection(aspect);
        let rear = projection.project_point3(table.min);
        let left = projection.project_point3(Vec3::new(table.min.x, table.max.y, 0.));
        let right = projection.project_point3(table.max);
        let rear_right = projection.project_point3(Vec3::new(table.max.x, table.min.y, 0.));
        assert!((rear.x + rear_right.x - left.x - right.x).abs() < 1e-5);
        assert!(right.x - left.x > rear_right.x - rear.x);
        assert!((left.y - right.y).abs() < 1e-5);
        assert!(rear.y > left.y && left.x < right.x);
        assert!(camera.eye().z > camera.target.z && camera.eye().y > camera.target.y);
    }
}

#[test]
fn close_perspective_draws_the_speaker_panel_without_fitting_the_entire_glass() {
    use crate::camera::{Camera, View};
    let table = field();
    let view = View::Perspective;
    assert!(view.draws_backbox());
    assert!(!View::Overhead.draws_backbox());
    let aspect = 1080. / 730.;
    let project = |ratio| {
        let head = Backbox::for_playfield(table).with_aspect(ratio);
        Camera::for_game(
            view,
            (table.min, table.max),
            aspect,
            &[],
            Default::default(),
            Some(head),
        )
        .view_projection(aspect)
    };
    let vp = project(0.65);
    assert_eq!(vp, project(1.6));
    let speaker = table.min + Vec3::new(0.5, 0., 0.335) * table.size().x;
    let top = vp.project_point3(speaker);
    assert!(top.y > vp.project_point3(table.min).y && top.y < 1.);
    assert!(vp.project_point3(table.max).x <= 0.64);
    assert!(vp.project_point3(speaker + Vec3::Z * table.size().x).y > 1.);
}

#[test]
fn machine_view_fits_the_glass_and_playfield_without_zooming_out_for_legs() {
    let head = Backbox::for_playfield(field());
    let fit = Fit::measure(field(), std::iter::empty()).unwrap();
    let cabinet = GameCabinet::build(fit, Some(head), None);
    assert!(cabinet.colors.len() <= 256);
    assert!(cabinet.indices.len() / 3 < 1500);
    let count = cabinet.indices.len() as u32;
    let batches: Vec<_> = cabinet.append(&mut vec![], &mut vec![], 0).collect();
    assert_eq!(batches.len(), 2);
    assert!(batches[0].visible_in(false, false));
    assert!(!batches[1].visible_in(false, false));
    assert_eq!(batches[1].index_count, batches[0].first_index);
    assert_eq!(batches[0].first_index + batches[0].index_count, count);
    let topper = primitive([-90., -520., 1400.], [1130., 70., 1720.]);
    let legs = primitive([0., 0., -1950.], [1030., 2150., -210.]);
    let floor = primitive([-3200., -2600., -2000.], [4200., 8500., -1900.]);
    let corners = authored_corners(field(), [&topper, &legs, &floor].into_iter());
    assert_eq!(corners.len(), 8);
    for aspect in [0.45, 0.6, 1., 16. / 9.] {
        let vp = crate::camera::Camera::for_machine(field(), head, aspect, &corners)
            .view_projection(aspect);
        let field = field();
        assert!(vp.project_point3(Vec3::new(520., field.max.y, -1950.)).y < -1.);
        for p in corners_of(field.min, field.max)
            .into_iter()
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
