//! Inventory local cabinet texture candidates without modifying the source table.
//! Usage: review_cabinet_art SOURCE_PATHS.json NEW_DIRECTORY [EXTRA_TEXTURE ...]
use image::{RgbaImage, imageops};
use serde_json::json;
use std::{fs, path::PathBuf};
use vpw_table::{ParsedTable, backdrop, geometry::Mesh};

fn cabinet_label(name: &str) -> bool {
    let key = name.to_ascii_lowercase().replace(['_', '-', ' '], "");
    [
        "cab",
        "backbox",
        "backglass",
        "speaker",
        "translit",
        "vrbg",
        "b2s",
        "backpanel",
        "sideart",
        "backboard",
        "backdrop",
        "vrbox",
    ]
    .iter()
    .any(|hint| key.contains(hint))
}

fn uv_bounds(mesh: &Mesh) -> [f32; 4] {
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for vertex in &mesh.vertices {
        for axis in 0..2 {
            min[axis] = min[axis].min(vertex.uv[axis]);
            max[axis] = max[axis].max(vertex.uv[axis]);
        }
    }
    [min[0], min[1], max[0], max[1]]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let paths: Vec<PathBuf> =
        serde_json::from_slice(&fs::read(args.next().ok_or("Missing input list")?)?)?;
    let directory = PathBuf::from(args.next().ok_or("Missing output directory")?);
    let extra_textures: Vec<_> = args.filter_map(|arg| arg.into_string().ok()).collect();
    fs::create_dir(&directory)?;
    for path in paths {
        let bytes = fs::read(path)?;
        let digest = vpw_package::table_digest(&bytes);
        let parsed = ParsedTable::from_bytes(&bytes)?;
        drop(bytes);
        let (table, scene, _) = parsed.into_player_scene();
        drop(table);
        let output = directory.join(&digest);
        fs::create_dir(&output)?;
        let mut candidates = Vec::new();
        for (index, image) in scene.images.iter().enumerate() {
            if image.width.min(image.height) < 96 || image.name.starts_with("vpw:") {
                continue;
            }
            let mut bindings = Vec::new();
            for mesh in scene
                .meshes
                .iter()
                .filter(|m| m.image.eq_ignore_ascii_case(&image.name) && !m.vertices.is_empty())
            {
                if cabinet_label(&mesh.name) {
                    bindings.push(json!({"mesh": mesh.name, "uvBounds": uv_bounds(mesh)}));
                }
            }
            for flasher in &scene.flashers {
                if cabinet_label(&flasher.name)
                    && flasher.state.image_a.eq_ignore_ascii_case(&image.name)
                {
                    bindings.push(json!({"flasher": flasher.name}));
                }
            }
            if bindings.is_empty()
                && !cabinet_label(&image.name)
                && !image.name.eq_ignore_ascii_case(&scene.backdrop_image)
                && !image.name.eq_ignore_ascii_case(&scene.playfield_image)
                && !image.name.to_ascii_lowercase().contains("logo")
                && !image.name.to_ascii_lowercase().contains("backwall")
                && !extra_textures
                    .iter()
                    .any(|s| image.name.eq_ignore_ascii_case(s))
            {
                continue;
            }
            let Some((rgba, width, height)) = backdrop::decoded(image) else {
                continue;
            };
            let picture = RgbaImage::from_raw(width, height, rgba).ok_or("Invalid texture size")?;
            let scale = (512. / width.max(height) as f32).min(1.);
            let thumbnail = imageops::thumbnail(
                &picture,
                ((width as f32 * scale) as u32).max(1),
                ((height as f32 * scale) as u32).max(1),
            );
            thumbnail.save(output.join(format!("{index}.png")))?;
            candidates.push(json!({"index":index, "name":image.name, "width":width, "height":height, "bindings":bindings}));
        }
        let report = json!({"sha256":digest, "generatedHead":scene.built_head, "backdrop":scene.backdrop_image, "candidates":candidates});
        fs::write(
            output.join("review.json"),
            serde_json::to_vec_pretty(&report)?,
        )?;
        println!("{digest} {}", candidates.len());
    }
    Ok(())
}
