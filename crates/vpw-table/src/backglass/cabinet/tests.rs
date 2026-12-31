use super::*;
use vpin::vpx::VPX;
use vpin::vpx::collection::Collection;
use vpin::vpx::gameitem::{dragpoint::DragPoint, flasher::Flasher as Source};

const FIELD: Bounds = Bounds {
    min: Vec3::ZERO,
    max: Vec3::new(1000., 2000., 0.),
};

fn panel(name: &str, width: f32, height: f32, dmd: bool) -> Flasher {
    let source = Source {
        name: name.into(),
        image_a: name.into(),
        is_dmd: Some(dmd),
        is_visible: false,
        rot_x: -90.,
        height,
        drag_points: [(-1., -200.), (-1., -40.), (1., -40.), (1., -200.)]
            .map(|(side, y)| DragPoint {
                x: 500. + side * width * 0.5,
                y,
                ..Default::default()
            })
            .into(),
        ..Default::default()
    };
    crate::flasher::build(&source, FIELD).unwrap()
}

fn shell(split: f32, top: f32) -> Mesh {
    let mut mesh = Backbox::for_playfield(FIELD).mesh();
    mesh.vertices.clear();
    mesh.indices.clear();
    for (bottom, upper) in [(300., split), (split, top)] {
        let band = Backbox {
            center: Vec3::new(500., 15., (bottom + upper) * 0.5),
            width: 1200.,
            height: upper - bottom,
            lean: 0.08,
        }
        .mesh();
        let base = mesh.vertices.len() as u32;
        mesh.vertices.extend(band.vertices);
        mesh.indices.extend(band.indices.iter().map(|i| base + i));
    }
    // The cabinet continues down to the front of the table.
    let mut rail = mesh.vertices[0];
    rail.pos = [0., 1900., 0.];
    mesh.vertices.push(rail);
    mesh
}

#[test]
fn setup_card_in_front_of_generated_glass_is_not_a_playfield_effect() {
    let glass = Backbox::for_playfield(FIELD).bounds();
    let mut card = panel("Instructions", 1080., 925., false);
    card.state.visible = true;
    card.state.rot = [92., 180., 180.];
    card.state.y = 69.;
    assert!(covers_generated_glass(&card, FIELD, glass));
    assert!(card.state.visible);

    // Keep the same card when it stands over the table or crosses the
    // bottom of the glass, even if its centre is still above that edge.
    card.state.y = 450.;
    assert!(!covers_generated_glass(&card, FIELD, glass));
    card.state.y = 69.;
    card.state.height = glass.min.z + 30.;
    assert!(!covers_generated_glass(&card, FIELD, glass));
    card.state.height = 925.;
    card.state.rot = [0.; 3];
    assert!(!covers_generated_glass(&card, FIELD, glass));
}

#[test]
fn generated_glass_preserves_scores_and_lighting_overlays() {
    let glass = Backbox::for_playfield(FIELD).bounds();
    for mut layer in [
        panel("Score", 1000., 900., true),
        panel("Insert", 240., 900., false),
    ] {
        layer.state.y = 70.;
        assert!(!covers_generated_glass(&layer, FIELD, glass));
    }
    let mut light = panel("Glow", 1000., 900., false);
    light.state.y = 70.;
    light.state.blend_mode = BlendMode::Add;
    assert!(!covers_generated_glass(&light, FIELD, glass));
    light.state.blend_mode = BlendMode::Painted;
    light.light_map = Some("Lamp".into());
    assert!(!covers_generated_glass(&light, FIELD, glass));
}

#[test]
fn recessed_glass_clears_the_lip_without_moving_its_lower_edge() {
    let mut mesh = shell(700., 1500.);
    let mut glass = face(&mesh, FIELD, 1100.).unwrap();
    let bottom = glass.corners()[0];
    let top = glass.corners()[2];
    let mut trim = mesh.vertices[0];
    trim.pos = (top + Vec3::Y * 80.).into();
    mesh.vertices.push(trim);
    clear_top_trim(&mesh, &mut glass);
    assert!(glass.corners()[0].distance(bottom) < 0.001);
    assert!(top.z - glass.corners()[2].z > 79.);
}

#[test]
fn hidden_vr_layers_fit_the_matching_desktop_shell_without_turning_on_the_room() {
    let mut table = VPX::default();
    table.collections.push(Collection {
        name: "VRBackglass".into(),
        items: vec!["Bright".into(), "Dark".into()],
        fire_events: false,
        stop_single_events: false,
        group_elements: false,
    });
    let layers = [
        panel("Score", 600., 500., true),
        panel("Bright", 1200., 1100., false),
        panel("Dark", 1200., 1100., false),
    ];
    let image = |name: &str, color: u8| Image {
        name: name.into(),
        width: 60,
        height: 40,
        rgba: Some(vec![color; 60 * 40 * 4]),
        encoded: None,
        has_alpha: false,
        alpha_test: -1.,
        redrawn: false,
    };
    let images = [image("Bright", 215), image("Dark", 0)];
    let shells = [shell(900., 2100.), shell(700., 1500.)];
    let result = fit(FIELD, &shells, &layers, &images, &table).unwrap();
    assert_eq!(result.art.rgba[0], 215);
    assert!(result.art.windows.is_empty());
    assert!((result.glass.center.z - 1100.).abs() < 1.);
    assert!((result.glass.width / result.glass.height - 1.5).abs() < 0.001);
    assert!((result.display.center.z - 500.).abs() < 1.);
    assert_eq!(result.display.width, 600.);
    assert_eq!(result.display.height, 150.);
    for face in [result.glass, result.display] {
        assert!(face.center.y > 15.);
        assert!((face.lean - 0.08).abs() < 0.001);
    }
    assert!(layers.iter().all(|f| !f.state.visible));
    assert!(fit(FIELD, &shells, &layers[1..], &images, &table).is_none());
    assert!(fit(FIELD, &[shell(1200., 1800.)], &layers, &images, &table).is_none());
}
