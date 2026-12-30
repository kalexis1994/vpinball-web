//! Deterministic launcher photos, independent of a live game, GPU or saved POV.
mod cabinet;
mod fit;
mod lighting;
mod raster;

use image::{Rgb, RgbImage, RgbaImage};
use raster::View;
use std::collections::BTreeMap;
use vpw_math::Vec2;
use vpw_table::geometry::{Mesh, MeshKind, Scene};
use vpw_table::launcher::artwork::Surface;

pub fn render(scene: &Scene) -> Result<Vec<u8>, image::ImageError> {
    render_with_art(scene, None, None)
}

/// Both curated and automatic previews share the same framing.
pub fn render_with_art(
    scene: &Scene,
    backglass: Option<&RgbaImage>,
    side: Option<&RgbaImage>,
) -> Result<Vec<u8>, image::ImageError> {
    let field = scene.playfield;
    let width = field.size().x.max(1.);
    let length = (field.size().y / width).clamp(0.5, 5.);
    // Authored heads keep the reviewed glass in the panel map. Their
    // desktop backdrop can be a black mask for a live VR flasher.
    let backglass = backglass.or_else(|| scene.cabinet_panels.get(&Surface::Backglass));
    let glass = backglass
        .is_none()
        .then(|| {
            texture(scene, vpw_table::backglass::BACKGLASS_IMAGE)
                .or_else(|| texture(scene, &scene.backdrop_image))
                .or_else(|| texture(scene, &scene.playfield_image))
        })
        .flatten();
    let mut batches: BTreeMap<String, Vec<&Mesh>> = BTreeMap::new();
    for mesh in &scene.meshes {
        if !mesh.visible
            || mesh.scenery
            || mesh.kind == MeshKind::Backbox
            || mesh.additive.is_some()
        {
            continue;
        }
        if scene
            .material(&mesh.material)
            .is_some_and(|m| m.opacity_active && m.opacity < 0.45)
        {
            continue;
        }
        if fit::outside_cabinet(mesh, field.min, width, length) {
            continue;
        }
        batches
            .entry(mesh.image.to_ascii_lowercase())
            .or_default()
            .push(mesh);
    }
    let fit = fit::PlayfieldFit::measure(
        field.min,
        width,
        length,
        batches.values().flatten().copied(),
    );
    let mut corner = cabinet::photograph(
        fit.length(),
        backglass.or(glass.as_ref()),
        side,
        &scene.cabinet_panels,
    );
    let mut overhead = View::overhead(length);
    // Hold at most one decoded playfield texture, even for large VR packages.
    for (name, meshes) in batches {
        let image = texture(scene, &name);
        for mesh in meshes {
            let tint = if image.is_some() {
                [255; 3]
            } else {
                scene.material(&mesh.material).map_or([106, 116, 132], |m| {
                    m.base_color.map(|v| (v.sqrt() * 220. + 12.) as u8)
                })
            };
            let vertices: Vec<_> = mesh
                .vertices
                .iter()
                .map(|vertex| {
                    let point = fit.normalize(mesh.transform.transform_point3(vertex.pos.into()));
                    (
                        !fit.contains(point),
                        corner.project(fit.mount(point)),
                        overhead.project(point),
                        Vec2::from_array(vertex.uv),
                    )
                })
                .collect();
            for indices in mesh.indices.as_chunks::<3>().0 {
                if indices.iter().any(|&i| i as usize >= vertices.len()) {
                    continue;
                }
                let points = indices.map(|i| vertices[i as usize]);
                if points.iter().any(|v| v.0) {
                    continue;
                }
                let uv = points.map(|v| v.3);
                corner.triangle(points.map(|v| v.1), uv, tint, image.as_ref());
                overhead.triangle(points.map(|v| v.2), uv, tint, image.as_ref());
            }
        }
    }
    let cover = compose(&corner, &overhead, fit.length());
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 90).encode_image(&cover)?;
    Ok(bytes)
}

pub fn texture(scene: &Scene, name: &str) -> Option<RgbaImage> {
    if name.is_empty() {
        return None;
    }
    let source = scene.image(name)?;
    let (pixels, w, h) = vpw_table::backdrop::decoded(source)?;
    if w == 0 || h == 0 {
        return None;
    }
    RgbaImage::from_raw(w, h, pixels)
}

fn compose(corner: &View, overhead: &View, length: f32) -> RgbImage {
    // A soft enlargement of the playfield connects the two silhouettes.
    let wash = image::imageops::resize(
        &overhead.pixels,
        42,
        64,
        image::imageops::FilterType::Triangle,
    );
    let wash = image::imageops::blur(&wash, 1.8);
    let wash = image::imageops::resize(&wash, 960, 1520, image::imageops::FilterType::Triangle);
    let mut output = RgbImage::from_fn(960, 540, |x, y| {
        let u = x as f32 / 960.;
        let v = y as f32 / 540.;
        let gradient = (1. - (2. * u - 1.).abs()).powi(2);
        let glow = (1. - ((u - 0.28) * 2.5).powi(2) - ((v - 0.46) * 1.55).powi(2)).max(0.);
        let color = wash.get_pixel(x, y + 470);
        let base = [
            10. + glow * 9. + u * 15.,
            10. + glow * 33.,
            28. + glow * 48.,
        ];
        Rgb(std::array::from_fn(|i| {
            (base[i] + (0.13 + gradient * 0.54) * color[i] as f32) as u8
        }))
    });
    lighting::floor(&mut output, corner, Vec2::new(17., 15.), length);
    for (view, left, top, is_cabinet) in [(corner, 17, 15, true), (overhead, 537, 24, false)] {
        let curve = view.exposure();
        for y in 0..view.pixels.height() / 2 {
            for x in 0..view.pixels.width() / 2 {
                let dst = output.get_pixel_mut(x + left, y + top);
                let mut sum = [0_u16; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (sx, sy) = (2 * x + dx, 2 * y + dy);
                    let sample = if view.occupied(sx, sy) {
                        let rgb = view
                            .pixels
                            .get_pixel(sx, sy)
                            .0
                            .map(|value| curve[value as usize]);
                        if is_cabinet {
                            lighting::shade(view.world(sx, sy), length, rgb)
                        } else {
                            rgb
                        }
                    } else {
                        dst.0
                    };
                    for i in 0..3 {
                        sum[i] += u16::from(sample[i]);
                    }
                }
                *dst = Rgb(sum.map(|v| (v / 4) as u8));
            }
        }
    }
    output
}
