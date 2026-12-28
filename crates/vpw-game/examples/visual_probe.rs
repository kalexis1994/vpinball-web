//! Inspect the active table after script initialization. Output one JSON record per file.
//! cargo run -p vpw-game --example visual_probe -- web/src/scripts <table.vpw> ...
mod support;

use serde_json::{Value, json};
use std::path::Path;
use std::rc::Rc;
use vpw_game::{Game, LibraryDir, Resources};
use vpw_math::Vec3;
use vpw_render::camera::{Camera, View};
use vpw_table::geometry::{MeshKind, Scene};

fn framing(scene: &Scene, view: View, aspect: f32) -> Value {
    let field = scene.playfield;
    let head = vpw_table::backbox::Backbox::for_scene(scene);
    let camera = Camera::for_game(
        view,
        (field.min, field.max),
        aspect,
        &scene.occupied(),
        if view == View::Cabinet {
            scene.cabinet
        } else {
            scene.view
        },
        (view != View::Front || scene.backdrop_image.is_empty()).then_some(head),
    );
    let projection = camera.view_projection(aspect);
    let mut min = Vec3::splat(f32::INFINITY);
    let mut max = Vec3::splat(f32::NEG_INFINITY);
    for x in [field.min.x, field.max.x] {
        for y in [field.min.y, field.max.y] {
            let corner = projection.project_point3(Vec3::new(x, y, 0.0));
            min = min.min(corner);
            max = max.max(corner);
        }
    }
    json!({
        "width": (max.x-min.x)*0.5, "height": (max.y-min.y)*0.5,
        "center": [(max.x+min.x)*0.25, (max.y+min.y)*0.25],
        "contained": min.x >= -1.001 && max.x <= 1.001 && min.y >= -1.001 && max.y <= 1.001 && min.z >= 0.0 && max.z <= 1.0,
        "elevation": camera.inclination
    })
}

fn inspect(path: &str, scripts: &str) -> Value {
    let (vpx, mut scene, roms) = support::read_table(path, None);
    let resources = Resources::new(Rc::new(LibraryDir(scripts.into()))).with_roms(roms);
    let mut game = Game::load(&vpx, &mut scene, resources).expect("load table script");
    game.start().expect("initialize table");
    game.apply_visibility_changes(&mut scene);
    for _ in 0..10 {
        for _ in 0..16 {
            game.step();
        }
        game.game_sync();
        game.new_frame();
    }

    let mut overlays = Vec::new();
    let mut faded = 0;
    let mut lit = 0;
    let mut linked = 0;
    let mut active = 0;
    let mut tinted = 0;
    for (index, part) in game.parts().iter().enumerate() {
        let vpw_table::animation::Animation::Primitive { lamp_index, .. } = part.anim else {
            continue;
        };
        let appearance = game.part_appearance(index).expect("primitive host");
        assert!(appearance.opacity.is_finite() && appearance.lighting.is_finite());
        tinted += usize::from(appearance.tint != [1.0; 3]);
        if lamp_index.is_some() {
            linked += 1;
            active += usize::from(game.part_visible(index) && appearance.opacity > 0.0);
        }
    }
    let size = scene.playfield.max - scene.playfield.min;
    for (index, item) in vpx.gameitems.iter().enumerate() {
        let vpin::vpx::gameitem::GameItemEnum::Primitive(p) = item else {
            continue;
        };
        let Some(live) = game.items().by_index(index) else {
            continue;
        };
        let (opacity, lighting) = live.primitive_appearance();
        faded += usize::from(live.visible() && opacity != 1.0);
        lit +=
            usize::from(live.visible() && lighting != vpw_table::geometry::primitive_lighting(p));
        let mesh = scene
            .meshes
            .iter()
            .chain(game.parts().iter().map(|p| &p.mesh))
            .find(|mesh| mesh.name == p.name);
        let Some(mesh) = mesh else { continue };
        if p.name.eq_ignore_ascii_case("playfield_mesh") {
            assert!(matches!(mesh.kind, MeshKind::Playfield));
            assert_eq!(mesh.image, scene.playfield_image);
            assert_eq!(mesh.material, scene.playfield_material);
        }
        let Some(bounds) = mesh.bounds() else {
            continue;
        };
        let extent = bounds.max - bounds.min;
        if extent.x < size.x * 0.6 || extent.y < size.y * 0.6 {
            continue;
        }
        let material = scene.material(&mesh.material);
        overlays.push(json!({
            "name":p.name, "image":mesh.image, "material":mesh.material, "opacity":opacity,
            "material_alpha":material.map(|m|m.alpha()), "alpha_active":material.map(|m|m.opacity_active),
            "visible":live.visible(), "initial_visible":p.is_visible, "static":p.static_rendering, "lighting":lighting,
            "z":[bounds.min.z,bounds.max.z], "additive":p.add_blend.unwrap_or(false)
        }));
    }
    let surfaces: Vec<_> = scene
        .meshes
        .iter()
        .filter_map(|mesh| {
            let bounds = mesh.bounds()?;
            let extent = bounds.max - bounds.min;
            (extent.x > size.x * 0.6 && extent.y > size.y * 0.6 && bounds.min.z.abs() < 100.0).then(
                || {
                    json!({
                        "name":mesh.name, "image":mesh.image, "visible":mesh.visible,
                        "z":[bounds.min.z,bounds.max.z]
                    })
                },
            )
        })
        .collect();
    let flashers: Vec<_> = scene
        .flashers
        .iter()
        .filter_map(|flasher| {
            let mut min = f32::INFINITY;
            let mut max = f32::NEG_INFINITY;
            for vertex in &flasher.vertices {
                min = min.min(vertex.pos[1]);
                max = max.max(vertex.pos[1]);
            }
            (max - min > size.y * 0.6).then(|| {
                let state = game
                    .items()
                    .get(&flasher.name)
                    .map(|item| item.flasher_state())
                    .unwrap_or_else(|| flasher.state.clone());
                json!({
                    "name":flasher.name, "image_a":state.image_a,
                    "image_b":state.image_b, "height":state.height,
                    "visible":state.visible, "color":state.shader_color(),
                    "filter":format!("{:?}", state.filter), "blend":format!("{:?}",state.blend_mode),
                    "modulate":state.modulate_vs_add, "initial_alpha":flasher.state.alpha
                })
            })
        })
        .collect();
    let lighting = game.lighting_settings().resolve();
    let hdr_images: Vec<_> = scene
        .images
        .iter()
        .filter(|image| {
            image
                .encoded
                .as_deref()
                .is_some_and(vpw_table::geometry::floating_point)
        })
        .map(|image| &image.name)
        .collect();
    let swaps: Vec<_> = game
        .parts()
        .iter()
        .enumerate()
        .filter_map(|(index, part)| {
            let name = game.part_image_override(index)?;
            (!name.eq_ignore_ascii_case(&part.mesh.image)).then(|| {
                json!({
                    "part": part.mesh.name, "image": &*name,
                    "found": name.is_empty() || scene.image(&name).is_some()
                })
            })
        })
        .collect();
    json!({
        "file": Path::new(path).file_name().unwrap().to_string_lossy(),
        "tone_mapper": format!("{:?}", lighting.tone_mapper), "exposure": lighting.exposure,
        "global": lighting.global, "bloom": lighting.bloom_strength, "swaps": swaps,
        "hdr_images":hdr_images, "environment":scene.env_image,
        "ao_scale": scene.effects.ao_scale,
        "shadow_lights": scene.effects.shadow_lights.len(),
        "shadow_maps": scene.effects.surfaces.values().filter(|s|s.shadow_light[3] > 0.0).count(),
        "excluded_from_probe": scene.effects.surfaces.values().filter(|s|!s.reflected).count(),
        "probe_receivers": scene.effects.surfaces.values().filter(|s|s.strength > 0.0).count(),
        "linked_maps":linked, "active_maps":active, "tinted_parts":tinted,
        "file_version":vpx.version.u32(),
        "backglass":scene.image(vpw_table::backglass::BACKGLASS_IMAGE).map(|art| [art.width, art.height]),
        "display_center":scene.meshes.iter().find(|m| m.image == vpw_table::backbox::DISPLAY_IMAGE)
            .and_then(|m| m.bounds()).map(|b| b.center().to_array()),
        "large_flashers":flashers,
        "playfield_image":scene.playfield_image, "surfaces":surfaces,
        "front":framing(&scene,View::Front,480.0/850.0),
        "desktop":framing(&scene,View::Front,960.0/540.0),
        "cabinet":framing(&scene,View::Cabinet,480.0/850.0),
        "overhead":framing(&scene,View::Overhead,480.0/850.0),
        "faded_primitives":faded,"script_lighting":lit,"large_primitives":overlays
    })
}

fn main() {
    let mut args = std::env::args().skip(1);
    let scripts = args
        .next()
        .expect("usage: visual_probe <scripts> <table> ...");
    for path in args {
        println!("{}", inspect(&path, &scripts));
    }
}
