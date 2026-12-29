//! Render a launcher photo, optionally with a manually reviewed texture map.
use image::{RgbaImage, imageops};
use serde_json::Value;
use std::path::Path;
use vpw_render::preview;
use vpw_table::{ParsedTable, geometry::Scene};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn artwork(scene: &Scene, role: &Value, directory: &Path) -> Result<Option<RgbaImage>> {
    if role.is_null() {
        return Ok(None);
    }
    let mut image = if role["source"] == "directb2s" {
        image::open(directory.join("backglass.png"))?.to_rgba8()
    } else {
        let name = role["name"].as_str().ok_or("missing artwork name")?;
        preview::texture(scene, name).ok_or_else(|| format!("missing artwork: {name}"))?
    };
    if let Some(crop) = role.get("cropPercent") {
        let [x, y, w, h]: [u32; 4] = serde_json::from_value(crop.clone())?;
        if x >= 100 || y >= 100 || w > 100 - x || h > 100 - y || w == 0 || h == 0 {
            return Err("invalid artwork crop".into());
        }
        let (width, height) = image.dimensions();
        image = imageops::crop_imm(
            &image,
            x * width / 100,
            y * height / 100,
            w * width / 100,
            h * height / 100,
        )
        .to_image();
    }
    let turned = match role["clockwise"].as_u64().unwrap_or(0) {
        0 => image,
        90 => imageops::rotate90(&image),
        180 => imageops::rotate180(&image),
        270 => imageops::rotate270(&image),
        _ => return Err("expected a quarter turn".into()),
    };
    if turned.width() == 0 || turned.height() == 0 {
        return Err("empty artwork".into());
    }
    Ok(Some(turned))
}

fn load(path: &Path) -> Result<Scene> {
    Ok(ParsedTable::from_path(path)?.into_scene(None).1)
}

fn main() -> Result<()> {
    let mut paths = std::env::args_os().skip(1);
    let directory = paths
        .next()
        .ok_or("usage: launcher_preview OUTPUT_DIR TABLE...")?;
    for path in paths {
        let path = Path::new(&path);
        let output = Path::new(&directory).join(path.file_stem().ok_or("missing file stem")?);
        std::fs::create_dir_all(&output)?;
        let profile = output.join("launcher.json");
        let data: Value = if profile.exists() {
            serde_json::from_slice(&std::fs::read(profile)?)?
        } else {
            Value::Null
        };
        let textures = &data["textures"];
        // Optional donor artwork is baked into the photo only. The player
        // never follows paths from an imported package.
        let donor = data["preview"]["localDonor"]
            .as_str()
            .map(|name| {
                if Path::new(name).file_name().and_then(|f| f.to_str()) != Some(name) {
                    return Err("expected a local file name".into());
                }
                load(&path.with_file_name(name))
            })
            .transpose()?;
        let scene = load(path)?;
        let art = donor.as_ref().unwrap_or(&scene);
        let glass = artwork(art, &textures["backglass"], &output)?;
        let side = artwork(art, &textures["cabinetSide"], &output)?;
        let jpeg = preview::render_with_art(&scene, glass.as_ref(), side.as_ref())?;
        std::fs::write(output.join("launcher.jpg"), jpeg)?;
        println!("{}", path.display());
    }
    Ok(())
}
